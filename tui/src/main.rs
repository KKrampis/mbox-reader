// SPDX-License-Identifier: GPL-3.0-or-later

//! mbox-tui: a terminal reader for .mbox mail archives.
//!
//! Shares its mbox parser, index, search syntax and HTML sanitizer with the Mbox Reader
//! desktop app (the modules are compiled in from ../src-tauri/src), and even its
//! cached index files, so a mailbox opened in one opens instantly in the other.

#![allow(dead_code)]

#[path = "../../src-tauri/src/error.rs"]
mod error;
#[path = "../../src-tauri/src/index.rs"]
mod index;
#[path = "../../src-tauri/src/mbox.rs"]
mod mbox;
#[path = "../../src-tauri/src/query.rs"]
mod query;
#[path = "../../src-tauri/src/render.rs"]
mod render;

mod app;
mod body;
mod ui;

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind};
use crossterm::execute;

const USAGE: &str = "\
mbox-tui — read and search .mbox mail archives in the terminal

USAGE:
    mbox-tui [OPTIONS] <PATH>

PATH is an .mbox file (e.g. Gmail Takeout), an Apple Mail .mbox export folder,
or a folder of mailboxes (e.g. Thunderbird's Mail folder).

OPTIONS:
    --rebuild      re-index even if a cached index exists
    --no-mouse     don't capture the mouse (lets the terminal select text)
    -h, --help     show this help
    -V, --version  show the version

Inside the app press ? for keys. The index is cached (shared with the Mbox Reader
desktop app), so the next open is instant.";

/// The desktop app's cache folder, so both share indexes.
fn cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("io.github.kkrampis.mboxreader").join("indexes")
}

fn human(b: u64) -> String {
    let mb = b as f64 / 1_048_576.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.0} MB")
    }
}

fn open(path: &PathBuf, rebuild: bool) -> error::Result<(rusqlite::Connection, index::MailboxInfo)> {
    let files = index::discover(path)?;
    let db_path = index::index_path(&cache_dir(), path);
    let reuse = if rebuild { None } else { index::open_existing(&db_path, &files) };
    if reuse.is_none() {
        let started = std::time::Instant::now();
        let mut err = std::io::stderr();
        index::build(&db_path, &files, &AtomicBool::new(false), |p| {
            let pct = if p.bytes_total > 0 { p.bytes_done * 100 / p.bytes_total } else { 0 };
            let _ = write!(err, "\r\x1b[2KIndexing {}: {pct:>3}%  {} messages  {} / {}", p.file_name, p.messages, human(p.bytes_done), human(p.bytes_total));
            let _ = err.flush();
        })?;
        eprintln!("\r\x1b[2KIndexed in {:.1}s — cached for next time.", started.elapsed().as_secs_f32());
    }
    drop(reuse);
    let db = index::open_readonly(&db_path)?;
    let info = index::info(&db, path)?;
    Ok((db, info))
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut path: Option<PathBuf> = None;
    let mut rebuild = false;
    let mut mouse = true;
    for a in args.by_ref() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            "-V" | "--version" => {
                println!("mbox-tui {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--rebuild" => rebuild = true,
            "--no-mouse" => mouse = false,
            s if s.starts_with('-') => {
                eprintln!("Unknown option {s}\n\n{USAGE}");
                std::process::exit(2);
            }
            s => path = Some(PathBuf::from(s)),
        }
    }
    let Some(path) = path else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    if !std::io::stdout().is_terminal() {
        eprintln!("mbox-tui needs an interactive terminal.");
        std::process::exit(2);
    }
    let (db, info) = match open(&path, rebuild) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("mbox-tui: {e}");
            std::process::exit(1);
        }
    };

    let mut terminal = ratatui::init();
    if mouse {
        let _ = execute!(std::io::stdout(), EnableMouseCapture);
    }
    let mut app = app::App::new(db, info);
    let result = (|| -> std::io::Result<()> {
        while !app.quit {
            terminal.draw(|f| ui::draw(f, &mut app))?;
            if event::poll(Duration::from_millis(500))? {
                match event::read()? {
                    Event::Key(k) if k.kind != KeyEventKind::Release => app.on_key(k),
                    Event::Mouse(m) => app.on_mouse(m),
                    _ => {}
                }
            }
            // Hand the terminal to an external program (w3m), then take it back.
            if let Some((cmd, name)) = app.external.take() {
                if mouse {
                    let _ = execute!(std::io::stdout(), DisableMouseCapture);
                }
                ratatui::restore();
                let status = std::process::Command::new(&cmd[0]).args(&cmd[1..]).status();
                terminal = ratatui::init();
                if mouse {
                    let _ = execute!(std::io::stdout(), EnableMouseCapture);
                }
                terminal.clear()?;
                app.status = match status {
                    Ok(_) => format!("Back from {name}"),
                    Err(e) => format!("Could not run {name}: {e}"),
                };
            }
        }
        Ok(())
    })();
    if mouse {
        let _ = execute!(std::io::stdout(), DisableMouseCapture);
    }
    ratatui::restore();
    if let Err(e) = result {
        eprintln!("mbox-tui: {e}");
        std::process::exit(1);
    }
}
