// SPDX-License-Identifier: GPL-3.0-or-later

//! Mbox Reader: a fast, read-only desktop viewer for .mbox mail archives.

mod error;
mod index;
mod mbox;
mod query;
mod render;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

use error::{Error, Result};
use index::{ListRequest, ListResult, MailboxInfo, Summary};
use render::MessageView;

struct Opened {
    source: PathBuf,
    db: Connection,
}

#[derive(Default)]
struct AppState {
    opened: Mutex<Option<Opened>>,
    indexing: Mutex<Option<Arc<AtomicBool>>>,
    /// Files handed to the app by the OS (double-click / "Open With") before the UI was ready.
    pending_open: Mutex<Vec<String>>,
}

fn with_db<T>(state: &State<AppState>, f: impl FnOnce(&Opened) -> Result<T>) -> Result<T> {
    let guard = state.opened.lock().map_err(|_| Error::msg("internal lock poisoned"))?;
    let opened = guard.as_ref().ok_or_else(|| Error::msg("No mailbox is open."))?;
    f(opened)
}

fn raw_message(state: &State<AppState>, id: i64) -> Result<(Vec<u8>, Vec<String>)> {
    let (path, off, len, labels) = with_db(state, |o| {
        let (p, off, len) = index::locate(&o.db, id)?;
        Ok((p, off, len, index::labels_of(&o.db, id)?))
    })?;
    Ok((render::read_raw(&path, off, len)?, labels))
}

fn cache_dir(app: &AppHandle) -> Result<PathBuf> {
    let dir = app.path().app_cache_dir().map_err(|e| Error::msg(e.to_string()))?.join("indexes");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Open a mailbox (file, Apple Mail bundle or folder). Re-uses a cached index when the
/// files are unchanged, otherwise indexes them, emitting `index-progress` events.
#[tauri::command]
async fn open_source(app: AppHandle, state: State<'_, AppState>, path: String, rebuild: Option<bool>) -> Result<MailboxInfo> {
    let source = PathBuf::from(&path);
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(prev) = state.indexing.lock().unwrap().replace(cancel.clone()) {
        prev.store(true, Ordering::Relaxed);
    }
    let cache = cache_dir(&app)?;
    let app2 = app.clone();
    let src2 = source.clone();
    let cancel2 = cancel.clone();
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<(Connection, MailboxInfo)> {
        let files = index::discover(&src2)?;
        let db_path = index::index_path(&cache, &src2);
        let reuse = if rebuild.unwrap_or(false) { None } else { index::open_existing(&db_path, &files) };
        if reuse.is_none() {
            index::build(&db_path, &files, &cancel2, |p| {
                let _ = app2.emit("index-progress", p);
            })?;
        }
        drop(reuse);
        let db = index::open_readonly(&db_path)?;
        let info = index::info(&db, &src2)?;
        Ok((db, info))
    })
    .await
    .map_err(|e| Error::msg(e.to_string()))?;

    {
        let mut ix = state.indexing.lock().unwrap();
        if ix.as_ref().is_some_and(|c| Arc::ptr_eq(c, &cancel)) {
            *ix = None;
        }
    }
    let (db, info) = result?;
    if cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    *state.opened.lock().unwrap() = Some(Opened { source, db });
    Ok(info)
}

#[tauri::command]
fn cancel_indexing(state: State<AppState>) {
    if let Some(c) = state.indexing.lock().unwrap().take() {
        c.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
fn close_source(state: State<AppState>) {
    *state.opened.lock().unwrap() = None;
}

#[tauri::command]
fn mailbox_info(state: State<AppState>) -> Result<MailboxInfo> {
    with_db(&state, |o| index::info(&o.db, &o.source))
}

#[tauri::command]
fn list_messages(state: State<AppState>, req: ListRequest) -> Result<ListResult> {
    with_db(&state, |o| index::list(&o.db, &req))
}

#[tauri::command]
fn get_thread(state: State<AppState>, id: i64) -> Result<Vec<Summary>> {
    with_db(&state, |o| index::thread(&o.db, id))
}

#[tauri::command]
fn get_message(state: State<AppState>, id: i64) -> Result<MessageView> {
    let (raw, labels) = raw_message(&state, id)?;
    render::view(id, &raw, labels)
}

/// The raw message source (headers + body), for "View source".
#[tauri::command]
fn get_source(state: State<AppState>, id: i64) -> Result<String> {
    let (raw, _) = raw_message(&state, id)?;
    const MAX: usize = 4 * 1024 * 1024;
    let mut s = String::from_utf8_lossy(&raw[..raw.len().min(MAX)]).into_owned();
    if raw.len() > MAX {
        s.push_str("\n\n[… truncated — save the message as .eml to see all of it]");
    }
    Ok(s)
}

#[tauri::command]
fn save_attachment(state: State<AppState>, id: i64, index: usize, path: String) -> Result<()> {
    let (raw, _) = raw_message(&state, id)?;
    let (_, bytes) = render::attachment(&raw, index)?;
    std::fs::write(path, bytes)?;
    Ok(())
}

/// Write the attachment to a temporary folder and open it with the default app.
#[tauri::command]
fn open_attachment(app: AppHandle, state: State<AppState>, id: i64, index: usize) -> Result<()> {
    let (raw, _) = raw_message(&state, id)?;
    let (name, bytes) = render::attachment(&raw, index)?;
    let dir = std::env::temp_dir().join("mbox-reader").join(format!("{id}-{index}"));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(render::safe_file_name(&name));
    std::fs::write(&path, bytes)?;
    app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| Error::msg(e.to_string()))
}

#[tauri::command]
fn save_message(state: State<AppState>, id: i64, path: String) -> Result<()> {
    let (raw, _) = raw_message(&state, id)?;
    std::fs::write(path, raw)?;
    Ok(())
}

#[tauri::command]
fn attachment_file_name(state: State<AppState>, id: i64, index: usize) -> Result<String> {
    let (raw, _) = raw_message(&state, id)?;
    let (name, _) = render::attachment(&raw, index)?;
    Ok(render::safe_file_name(&name))
}

/// Open a link from an email in the default browser / mail app.
#[tauri::command]
fn open_url(app: AppHandle, url: String) -> Result<()> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")) {
        return Err(Error::msg("Only web and mailto links can be opened."));
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| Error::msg(e.to_string()))
}

#[tauri::command]
fn reveal_path(app: AppHandle, path: String) -> Result<()> {
    app.opener().reveal_item_in_dir(Path::new(&path)).map_err(|e| Error::msg(e.to_string()))
}

#[tauri::command]
fn take_pending_open(state: State<AppState>) -> Vec<String> {
    std::mem::take(&mut *state.pending_open.lock().unwrap())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .setup(|app| {
            // Linux / Windows file associations (and `mbox-reader file.mbox`) pass the path as an argument.
            let args: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with('-') && Path::new(a).exists()).collect();
            app.state::<AppState>().pending_open.lock().unwrap().extend(args);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open_source,
            cancel_indexing,
            close_source,
            mailbox_info,
            list_messages,
            get_thread,
            get_message,
            get_source,
            save_attachment,
            open_attachment,
            save_message,
            attachment_file_name,
            open_url,
            reveal_path,
            take_pending_open,
        ])
        .build(tauri::generate_context!())
        .expect("error while building the app");

    app.run(|_handle, _event| {
        // macOS: files double-clicked in Finder or dropped on the Dock icon.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = &_event {
            let paths: Vec<String> = urls.iter().filter_map(|u| u.to_file_path().ok()).map(|p| p.to_string_lossy().to_string()).collect();
            if !paths.is_empty() {
                _handle.state::<AppState>().pending_open.lock().unwrap().extend(paths.clone());
                let _ = _handle.emit("open-paths", paths);
            }
        }
    });
}
