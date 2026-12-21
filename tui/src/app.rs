// SPDX-License-Identifier: GPL-3.0-or-later

//! Application state and key handling.

use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::text::Line;
use rusqlite::Connection;

use crate::body;
use crate::index::{self, ListRequest, MailboxInfo, Summary};
use crate::render::{self, MessageView};

const PAGE: i64 = 500;

#[derive(Clone, PartialEq)]
pub enum Scope {
    All,
    Attachments,
    File(i64, String),
    Label(i64, String),
}

impl Scope {
    pub fn name(&self) -> String {
        match self {
            Scope::All => "All messages".into(),
            Scope::Attachments => "With attachments".into(),
            Scope::File(_, n) | Scope::Label(_, n) => n.clone(),
        }
    }
}

pub struct SidebarItem {
    pub scope: Scope,
    pub count: i64,
    pub heading: Option<&'static str>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Focus {
    Sidebar,
    List,
    Reader,
}

pub enum Popup {
    None,
    Help,
    Links(usize),
    Attachments(usize),
    Source(String, u16),
}

pub struct Reader {
    pub id: i64,
    pub view: MessageView,
    pub thread: Vec<Summary>,
    pub rendered_width: usize,
    pub lines: Vec<Line<'static>>,
    pub links: Vec<String>,
    pub scroll: u16,
}

pub struct App {
    pub db: Connection,
    pub info: MailboxInfo,
    pub sidebar: Vec<SidebarItem>,
    pub sidebar_sel: usize,
    pub show_sidebar: bool,
    pub scope: Scope,
    pub query: String,
    pub editing: Option<String>,
    pub oldest_first: bool,
    pub items: Vec<Summary>,
    pub total: i64,
    pub terms: Vec<String>,
    pub sel: usize,
    pub list_offset: usize,
    pub search_error: Option<String>,
    pub reader: Option<Reader>,
    pub focus: Focus,
    pub popup: Popup,
    pub status: String,
    /// Digits typed while reading: the number of the link to open.
    pub link_input: String,
    /// A command to run with the terminal handed over (e.g. w3m); set by keys, run by main.
    pub external: Option<(Vec<String>, String)>,
    pub quit: bool,
    /// Layout facts from the last draw (for wrapping and mouse hit-testing).
    pub wide: bool,
    pub reader_width: usize,
    pub reader_height: u16,
    pub list_area: ratatui::layout::Rect,
    pub sidebar_area: ratatui::layout::Rect,
    pub reader_area: ratatui::layout::Rect,
}

fn open_external(target: &str) -> std::io::Result<()> {
    let cmd = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(cmd)
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (2..).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|p| !p.exists()).unwrap()
}

fn downloads() -> PathBuf {
    dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from("."))
}

pub enum LinkStep {
    /// Open link n (1-based).
    Open(usize),
    /// More digits could still follow (e.g. "1" when there are 12 links).
    Wait,
    Invalid,
}

/// Decide what the typed digits mean given the number of links in the message.
pub fn link_step(typed: &str, count: usize) -> LinkStep {
    match typed.parse::<usize>() {
        Ok(n) if n >= 1 && n <= count && !typed.starts_with('0') => {
            if n * 10 > count {
                LinkStep::Open(n)
            } else {
                LinkStep::Wait
            }
        }
        _ => LinkStep::Invalid,
    }
}

/// Find a program on PATH.
pub fn which(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let p = PathBuf::from(program);
        return p.is_file().then_some(p);
    }
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|d| d.join(program)).find(|p| p.is_file()))
}

/// The terminal HTML viewer command: $MBOX_TUI_HTML_VIEWER, else w3m.
pub fn html_viewer() -> Vec<String> {
    match std::env::var("MBOX_TUI_HTML_VIEWER") {
        Ok(v) if !v.trim().is_empty() => v.split_whitespace().map(str::to_string).collect(),
        _ => ["w3m", "-T", "text/html", "-o", "confirm_qq=false"].map(String::from).to_vec(),
    }
}

/// The same standalone, script-free document the desktop app shows, with its own CSP.
pub fn html_document(body: &str, allow_remote: bool) -> String {
    let remote = if allow_remote { " https: http:" } else { "" };
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:{remote}; style-src 'unsafe-inline'{remote}; font-src data:{remote}\">\
<style>body{{max-width:900px;margin:24px auto;padding:0 16px;font:15px/1.5 -apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;color:#1f2328;background:#fff}}img{{max-width:100%;height:auto}}</style>\
</head><body>{body}</body></html>"
    )
}

impl App {
    pub fn new(db: Connection, info: MailboxInfo) -> Self {
        let mut sidebar = vec![
            SidebarItem { scope: Scope::All, count: info.total, heading: None },
            SidebarItem { scope: Scope::Attachments, count: info.with_attachments, heading: None },
        ];
        if info.files.len() > 1 {
            for (i, f) in info.files.iter().enumerate() {
                sidebar.push(SidebarItem { scope: Scope::File(f.id, f.name.clone()), count: f.count, heading: (i == 0).then_some("Folders") });
            }
        }
        for (i, l) in info.labels.iter().enumerate() {
            sidebar.push(SidebarItem { scope: Scope::Label(l.id, l.name.clone()), count: l.count, heading: (i == 0).then_some("Labels") });
        }
        let show_sidebar = sidebar.len() > 2;
        let mut app = App {
            db,
            info,
            sidebar,
            sidebar_sel: 0,
            show_sidebar,
            scope: Scope::All,
            query: String::new(),
            editing: None,
            oldest_first: false,
            items: Vec::new(),
            total: 0,
            terms: Vec::new(),
            sel: 0,
            list_offset: 0,
            search_error: None,
            reader: None,
            focus: Focus::List,
            popup: Popup::None,
            status: String::new(),
            link_input: String::new(),
            external: None,
            quit: false,
            wide: true,
            reader_width: 80,
            reader_height: 20,
            list_area: Default::default(),
            sidebar_area: Default::default(),
            reader_area: Default::default(),
        };
        app.reload();
        app
    }

    fn request(&self, offset: i64) -> ListRequest {
        ListRequest {
            query: self.query.clone(),
            label: match &self.scope {
                Scope::Label(id, _) => Some(*id),
                _ => None,
            },
            file: match &self.scope {
                Scope::File(id, _) => Some(*id),
                _ => None,
            },
            attachments: self.scope == Scope::Attachments,
            oldest_first: self.oldest_first,
            offset,
            limit: PAGE,
        }
    }

    pub fn reload(&mut self) {
        match index::list(&self.db, &self.request(0)) {
            Ok(r) => {
                self.items = r.items;
                self.total = r.total;
                self.terms = r.terms;
                self.search_error = None;
            }
            Err(e) => {
                self.items.clear();
                self.total = 0;
                self.search_error = Some(e.to_string());
            }
        }
        self.sel = 0;
        self.list_offset = 0;
        if self.wide {
            self.open_selected(false);
        }
    }

    fn load_more(&mut self) {
        if (self.items.len() as i64) >= self.total {
            return;
        }
        if let Ok(r) = index::list(&self.db, &self.request(self.items.len() as i64)) {
            self.items.extend(r.items);
        }
    }

    pub fn selected(&self) -> Option<&Summary> {
        self.items.get(self.sel)
    }

    /// Show message `id` in the reader.
    pub fn show(&mut self, id: i64, keep_thread: bool) {
        let result = index::locate(&self.db, id).and_then(|(p, off, len)| {
            let raw = render::read_raw(&p, off, len)?;
            let labels = index::labels_of(&self.db, id).unwrap_or_default();
            render::view(id, &raw, labels)
        });
        match result {
            Ok(view) => {
                let thread = if keep_thread {
                    self.reader.as_ref().map(|r| r.thread.clone()).unwrap_or_default()
                } else {
                    index::thread(&self.db, id).unwrap_or_default()
                };
                self.reader = Some(Reader { id, view, thread, rendered_width: 0, lines: Vec::new(), links: Vec::new(), scroll: 0 });
                self.rerender();
            }
            Err(e) => self.status = e.to_string(),
        }
    }

    fn open_selected(&mut self, focus: bool) {
        if let Some(id) = self.selected().map(|s| s.id) {
            if self.reader.as_ref().map(|r| r.id) != Some(id) {
                self.show(id, false);
            }
            if focus {
                self.focus = Focus::Reader;
            }
        } else {
            self.reader = None;
        }
    }

    /// Lay out the body for the current reader width (cached per width).
    pub fn rerender(&mut self) {
        let width = self.reader_width;
        let terms = self.terms.clone();
        if let Some(r) = self.reader.as_mut() {
            if r.rendered_width == width && !r.lines.is_empty() {
                return;
            }
            let out = match (&r.view.html, &r.view.text) {
                (Some(h), _) => body::html(h, width, &terms),
                (None, Some(t)) => body::text(t, width, &terms),
                _ => body::text("", width, &terms),
            };
            r.lines = out.lines;
            r.links = out.links;
            r.rendered_width = width;
        }
    }

    fn move_sel(&mut self, delta: i64) {
        if self.items.is_empty() {
            return;
        }
        let n = self.items.len() as i64;
        let s = (self.sel as i64 + delta).clamp(0, n - 1) as usize;
        self.sel = s;
        if self.sel + 50 > self.items.len() {
            self.load_more();
        }
        if self.wide {
            self.open_selected(false);
        }
    }

    fn scroll_reader(&mut self, delta: i32) {
        let h = self.reader_height;
        if let Some(r) = self.reader.as_mut() {
            let max = (r.lines.len() as i32 + 14 - h as i32).max(0);
            r.scroll = (r.scroll as i32 + delta).clamp(0, max) as u16;
        }
    }

    fn thread_step(&mut self, delta: i32) {
        let Some(r) = self.reader.as_ref() else { return };
        let Some(i) = r.thread.iter().position(|t| t.id == r.id) else { return };
        let j = i as i32 + delta;
        if j < 0 || j >= r.thread.len() as i32 {
            self.status = if delta < 0 { "First message in this thread".into() } else { "Last message in this thread".into() };
            return;
        }
        let id = r.thread[j as usize].id;
        self.show(id, true);
    }

    fn set_scope(&mut self, i: usize) {
        if let Some(item) = self.sidebar.get(i) {
            self.scope = item.scope.clone();
            self.sidebar_sel = i;
            self.reader = None;
            self.reload();
            self.focus = Focus::List;
        }
    }

    // ---------------------------------------------------------- actions

    fn save_attachment(&mut self, idx: usize) {
        let Some(r) = self.reader.as_ref() else { return };
        let Some(a) = r.view.attachments.get(idx) else { return };
        let id = r.id;
        let index = a.index;
        let res = index::locate(&self.db, id).and_then(|(p, o, l)| {
            let raw = render::read_raw(&p, o, l)?;
            let (name, bytes) = render::attachment(&raw, index)?;
            let path = unique_path(&downloads(), &render::safe_file_name(&name));
            std::fs::write(&path, bytes)?;
            Ok(path)
        });
        self.status = match res {
            Ok(p) => format!("Saved {}", p.display()),
            Err(e) => e.to_string(),
        };
    }

    fn open_attachment(&mut self, idx: usize) {
        let Some(r) = self.reader.as_ref() else { return };
        let Some(a) = r.view.attachments.get(idx) else { return };
        let (id, index) = (r.id, a.index);
        let res = index::locate(&self.db, id).and_then(|(p, o, l)| {
            let raw = render::read_raw(&p, o, l)?;
            let (name, bytes) = render::attachment(&raw, index)?;
            let dir = std::env::temp_dir().join("mbox-reader").join(format!("{id}-{index}"));
            std::fs::create_dir_all(&dir)?;
            let path = dir.join(render::safe_file_name(&name));
            std::fs::write(&path, bytes)?;
            open_external(&path.to_string_lossy())?;
            Ok(name)
        });
        self.status = match res {
            Ok(n) => format!("Opened {n}"),
            Err(e) => e.to_string(),
        };
    }

    /// Write the message as a standalone HTML file (with its CSP) and return its path.
    fn write_html(&self, allow_remote: bool) -> std::io::Result<Option<PathBuf>> {
        let Some(r) = self.reader.as_ref() else { return Ok(None) };
        let body = match (&r.view.html, &r.view.text) {
            (Some(h), _) => h.clone(),
            (None, Some(t)) => format!("<pre style=\"white-space:pre-wrap\">{}</pre>", render::escape_html(t)),
            _ => String::new(),
        };
        let dir = std::env::temp_dir().join("mbox-reader");
        let path = dir.join(format!("message-{}.html", r.id));
        std::fs::create_dir_all(&dir)?;
        std::fs::write(&path, html_document(&body, allow_remote))?;
        Ok(Some(path))
    }

    /// Hand the terminal to w3m (or $MBOX_TUI_HTML_VIEWER) showing this message.
    fn open_in_terminal_viewer(&mut self) {
        let mut cmd = html_viewer();
        let Some(program) = cmd.first().cloned() else { return };
        if which(&program).is_none() {
            self.status = if program == "w3m" {
                "w3m is not installed: brew install w3m (or apt install w3m), or set MBOX_TUI_HTML_VIEWER".into()
            } else {
                format!("{program} not found (MBOX_TUI_HTML_VIEWER)")
            };
            return;
        }
        match self.write_html(false) {
            Ok(Some(path)) => {
                cmd.push(path.to_string_lossy().to_string());
                self.external = Some((cmd, program));
            }
            Ok(None) => {}
            Err(e) => self.status = e.to_string(),
        }
    }

    fn open_link(&mut self, n: usize) {
        let Some(url) = self.reader.as_ref().and_then(|r| r.links.get(n - 1).cloned()) else { return };
        self.status = match open_external(&url) {
            Ok(_) => format!("Opened [{n}] {url}"),
            Err(e) => e.to_string(),
        };
    }

    /// A digit typed while a message is shown: build up a link number and open it as soon
    /// as it can't be the start of a longer one (Enter opens it right away).
    fn link_digit(&mut self, c: char) {
        let count = self.reader.as_ref().map(|r| r.links.len()).unwrap_or(0);
        if count == 0 {
            self.status = "No links in this message".into();
            return;
        }
        self.link_input.push(c);
        match link_step(&self.link_input, count) {
            LinkStep::Open(n) => {
                self.link_input.clear();
                self.open_link(n);
            }
            LinkStep::Wait => {
                self.status = format!("Link {}… (another digit, or Enter to open; Esc cancels)", self.link_input);
            }
            LinkStep::Invalid => {
                self.status = format!("No link [{}] — this message has {count}", self.link_input);
                self.link_input.clear();
            }
        }
    }

    fn open_in_browser(&mut self, allow_remote: bool) {
        let res = self.write_html(allow_remote).and_then(|p| match p {
            Some(path) => open_external(&path.to_string_lossy()),
            None => Ok(()),
        });
        self.status = match res {
            Ok(_) if allow_remote => "Opened in browser (remote images allowed)".into(),
            Ok(_) => "Opened in browser — remote images blocked (B allows them)".into(),
            Err(e) => e.to_string(),
        };
    }

    fn save_eml(&mut self) {
        let Some(r) = self.reader.as_ref() else { return };
        let subject = if r.view.subject.is_empty() { "message".to_string() } else { r.view.subject.clone() };
        let id = r.id;
        let res = index::locate(&self.db, id).and_then(|(p, o, l)| {
            let raw = render::read_raw(&p, o, l)?;
            let name: String = render::safe_file_name(&subject).chars().take(100).collect();
            let path = unique_path(&downloads(), &format!("{name}.eml"));
            std::fs::write(&path, raw)?;
            Ok(path)
        });
        self.status = match res {
            Ok(p) => format!("Saved {}", p.display()),
            Err(e) => e.to_string(),
        };
    }

    fn view_source(&mut self) {
        let Some(id) = self.reader.as_ref().map(|r| r.id) else { return };
        let res = index::locate(&self.db, id).and_then(|(p, o, l)| render::read_raw(&p, o, l));
        match res {
            Ok(raw) => {
                let s = String::from_utf8_lossy(&raw[..raw.len().min(2_000_000)]).into_owned();
                self.popup = Popup::Source(s, 0);
            }
            Err(e) => self.status = e.to_string(),
        }
    }

    // -------------------------------------------------------------- input

    pub fn on_key(&mut self, k: KeyEvent) {
        if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        self.status.clear();

        if let Some(buf) = self.editing.as_mut() {
            match k.code {
                KeyCode::Esc => {
                    self.editing = None;
                    self.reload();
                }
                KeyCode::Enter => {
                    self.editing = None;
                    self.focus = Focus::List;
                }
                KeyCode::Backspace => {
                    buf.pop();
                    self.query = buf.clone();
                    self.reload();
                }
                KeyCode::Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                    buf.clear();
                    self.query.clear();
                    self.reload();
                }
                KeyCode::Char(c) => {
                    buf.push(c);
                    self.query = buf.clone();
                    self.reload();
                }
                KeyCode::Down => {
                    self.editing = None;
                    self.focus = Focus::List;
                }
                _ => {}
            }
            return;
        }

        if !self.link_input.is_empty() {
            match k.code {
                KeyCode::Enter => {
                    let n: usize = self.link_input.parse().unwrap_or(0);
                    self.link_input.clear();
                    self.open_link(n.max(1));
                    return;
                }
                KeyCode::Esc => {
                    self.link_input.clear();
                    return;
                }
                KeyCode::Backspace => {
                    self.link_input.pop();
                    return;
                }
                KeyCode::Char(c) if c.is_ascii_digit() => {
                    self.link_digit(c);
                    return;
                }
                _ => self.link_input.clear(), // any other key cancels and acts normally
            }
        }

        match &mut self.popup {
            Popup::None => {}
            Popup::Help => {
                self.popup = Popup::None;
                return;
            }
            Popup::Source(_, scroll) => {
                match k.code {
                    KeyCode::Char('j') | KeyCode::Down => *scroll = scroll.saturating_add(1),
                    KeyCode::Char('k') | KeyCode::Up => *scroll = scroll.saturating_sub(1),
                    KeyCode::Char(' ') | KeyCode::PageDown => *scroll = scroll.saturating_add(20),
                    KeyCode::PageUp => *scroll = scroll.saturating_sub(20),
                    KeyCode::Char('g') => *scroll = 0,
                    _ => self.popup = Popup::None,
                }
                return;
            }
            Popup::Links(sel) => {
                let n = self.reader.as_ref().map(|r| r.links.len()).unwrap_or(0);
                match k.code {
                    KeyCode::Char('j') | KeyCode::Down => *sel = (*sel + 1).min(n.saturating_sub(1)),
                    KeyCode::Char('k') | KeyCode::Up => *sel = sel.saturating_sub(1),
                    KeyCode::Enter | KeyCode::Char('o') => {
                        let url = self.reader.as_ref().and_then(|r| r.links.get(*sel).cloned());
                        self.popup = Popup::None;
                        if let Some(u) = url {
                            self.status = match open_external(&u) {
                                Ok(_) => format!("Opened {u}"),
                                Err(e) => e.to_string(),
                            };
                        }
                    }
                    KeyCode::Char(c) if c.is_ascii_digit() && c != '0' => {
                        let i = c.to_digit(10).unwrap() as usize - 1;
                        if i < n {
                            *sel = i;
                        }
                    }
                    _ => self.popup = Popup::None,
                }
                return;
            }
            Popup::Attachments(sel) => {
                let n = self.reader.as_ref().map(|r| r.view.attachments.len()).unwrap_or(0);
                let s = *sel;
                match k.code {
                    KeyCode::Char('j') | KeyCode::Down => *sel = (s + 1).min(n.saturating_sub(1)),
                    KeyCode::Char('k') | KeyCode::Up => *sel = s.saturating_sub(1),
                    KeyCode::Enter | KeyCode::Char('o') => {
                        self.popup = Popup::None;
                        self.open_attachment(s);
                    }
                    KeyCode::Char('s') => {
                        self.popup = Popup::None;
                        self.save_attachment(s);
                    }
                    _ => self.popup = Popup::None,
                }
                return;
            }
        }

        // Global keys
        match k.code {
            KeyCode::Char('q') => {
                if !self.wide && self.focus == Focus::Reader {
                    self.focus = Focus::List;
                } else {
                    self.quit = true;
                }
                return;
            }
            KeyCode::Char('?') => {
                self.popup = Popup::Help;
                return;
            }
            KeyCode::Char('/') => {
                self.editing = Some(self.query.clone());
                return;
            }
            KeyCode::Char('b') if self.focus != Focus::Reader || !self.wide => {
                self.show_sidebar = !self.show_sidebar;
                if !self.show_sidebar && self.focus == Focus::Sidebar {
                    self.focus = Focus::List;
                }
                return;
            }
            KeyCode::Char('s') if self.focus != Focus::Reader => {
                self.oldest_first = !self.oldest_first;
                self.reload();
                self.status = if self.oldest_first { "Oldest first".into() } else { "Newest first".into() };
                return;
            }
            KeyCode::Tab => {
                self.focus = match self.focus {
                    Focus::Sidebar => Focus::List,
                    Focus::List if self.reader.is_some() && self.wide => Focus::Reader,
                    Focus::List if self.show_sidebar => Focus::Sidebar,
                    Focus::List => Focus::List,
                    Focus::Reader if self.show_sidebar => Focus::Sidebar,
                    Focus::Reader => Focus::List,
                };
                return;
            }
            KeyCode::Esc if !self.query.is_empty() && self.focus != Focus::Reader => {
                self.query.clear();
                self.reload();
                return;
            }
            _ => {}
        }

        match self.focus {
            Focus::Sidebar => match k.code {
                KeyCode::Char('j') | KeyCode::Down => self.sidebar_sel = (self.sidebar_sel + 1).min(self.sidebar.len() - 1),
                KeyCode::Char('k') | KeyCode::Up => self.sidebar_sel = self.sidebar_sel.saturating_sub(1),
                KeyCode::Char('g') | KeyCode::Home => self.sidebar_sel = 0,
                KeyCode::Char('G') | KeyCode::End => self.sidebar_sel = self.sidebar.len() - 1,
                KeyCode::Enter | KeyCode::Char('l') | KeyCode::Right => self.set_scope(self.sidebar_sel),
                _ => {}
            },
            Focus::List => match k.code {
                KeyCode::Char('j') | KeyCode::Down => self.move_sel(1),
                KeyCode::Char('k') | KeyCode::Up => self.move_sel(-1),
                KeyCode::PageDown | KeyCode::Char('d') if k.code == KeyCode::PageDown || k.modifiers.contains(KeyModifiers::CONTROL) => self.move_sel(20),
                KeyCode::PageUp | KeyCode::Char('u') if k.code == KeyCode::PageUp || k.modifiers.contains(KeyModifiers::CONTROL) => self.move_sel(-20),
                KeyCode::Char('g') | KeyCode::Home => self.move_sel(-(self.items.len() as i64)),
                KeyCode::Char('G') | KeyCode::End => {
                    while (self.items.len() as i64) < self.total && self.items.len() < 100_000 {
                        let before = self.items.len();
                        self.load_more();
                        if self.items.len() == before {
                            break;
                        }
                    }
                    self.move_sel(self.items.len() as i64)
                }
                KeyCode::Enter | KeyCode::Char('l') | KeyCode::Right => self.open_selected(true),
                KeyCode::Char('h') | KeyCode::Left if self.show_sidebar => self.focus = Focus::Sidebar,
                KeyCode::Char(' ') if self.wide => self.scroll_reader(self.reader_height as i32 - 2),
                _ => self.reader_keys(k),
            },
            Focus::Reader => match k.code {
                KeyCode::Char('j') | KeyCode::Down => self.scroll_reader(1),
                KeyCode::Char('k') | KeyCode::Up => self.scroll_reader(-1),
                KeyCode::Char(' ') | KeyCode::PageDown => self.scroll_reader(self.reader_height as i32 - 2),
                KeyCode::Char('d') if k.modifiers.contains(KeyModifiers::CONTROL) => self.scroll_reader(self.reader_height as i32 / 2),
                KeyCode::Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => self.scroll_reader(-(self.reader_height as i32 / 2)),
                KeyCode::PageUp | KeyCode::Backspace => self.scroll_reader(-(self.reader_height as i32 - 2)),
                KeyCode::Char('g') | KeyCode::Home => self.scroll_reader(-100_000),
                KeyCode::Char('G') | KeyCode::End => self.scroll_reader(100_000),
                KeyCode::Char('J') => {
                    self.move_sel(1);
                    self.open_selected(true);
                }
                KeyCode::Char('K') => {
                    self.move_sel(-1);
                    self.open_selected(true);
                }
                KeyCode::Esc | KeyCode::Char('h') | KeyCode::Left => self.focus = Focus::List,
                _ => self.reader_keys(k),
            },
        }
    }

    /// Keys that act on the open message from the list or the reader.
    fn reader_keys(&mut self, k: KeyEvent) {
        if self.reader.is_none() {
            return;
        }
        match k.code {
            KeyCode::Char(']') => self.thread_step(1),
            KeyCode::Char('[') => self.thread_step(-1),
            KeyCode::Char('L') => {
                if self.reader.as_ref().is_some_and(|r| !r.links.is_empty()) {
                    self.popup = Popup::Links(0);
                } else {
                    self.status = "No links in this message".into();
                }
            }
            KeyCode::Char('a') => {
                if self.reader.as_ref().is_some_and(|r| !r.view.attachments.is_empty()) {
                    self.popup = Popup::Attachments(0);
                } else {
                    self.status = "No attachments".into();
                }
            }
            KeyCode::Char(c) if c.is_ascii_digit() => self.link_digit(c),
            KeyCode::Char('w') => self.open_in_terminal_viewer(),
            KeyCode::Char('o') => self.open_in_browser(false),
            KeyCode::Char('O') => self.open_in_browser(true),
            KeyCode::Char('v') => self.view_source(),
            KeyCode::Char('e') => self.save_eml(),
            _ => {}
        }
    }

    pub fn on_mouse(&mut self, m: MouseEvent) {
        let inside = |r: ratatui::layout::Rect| m.column >= r.x && m.column < r.x + r.width && m.row >= r.y && m.row < r.y + r.height;
        match m.kind {
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                let d = if matches!(m.kind, MouseEventKind::ScrollDown) { 3 } else { -3 };
                if let Popup::Source(_, s) = &mut self.popup {
                    *s = (*s as i32 + d).max(0) as u16;
                } else if inside(self.reader_area) {
                    self.scroll_reader(d);
                } else if inside(self.list_area) {
                    self.move_sel(d as i64 / 3);
                }
            }
            MouseEventKind::Down(_) => {
                if !matches!(self.popup, Popup::None) {
                    return;
                }
                if inside(self.list_area) {
                    // Rows are 2 lines tall, below a 1-line border.
                    let row = (m.row.saturating_sub(self.list_area.y + 1)) as usize / 2;
                    let i = self.list_offset + row;
                    if i < self.items.len() {
                        self.sel = i;
                        self.focus = Focus::List;
                        self.open_selected(!self.wide);
                    }
                } else if inside(self.sidebar_area) {
                    let row = m.row.saturating_sub(self.sidebar_area.y + 1) as usize;
                    // Headings take a line each; map the screen row to an item.
                    let mut line = 0;
                    for (i, it) in self.sidebar.iter().enumerate() {
                        if it.heading.is_some() {
                            line += 2;
                        }
                        if line == row {
                            self.set_scope(i);
                            break;
                        }
                        line += 1;
                    }
                } else if inside(self.reader_area) {
                    self.focus = Focus::Reader;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(t: &str, n: usize) -> String {
        match link_step(t, n) {
            LinkStep::Open(i) => format!("open {i}"),
            LinkStep::Wait => "wait".into(),
            LinkStep::Invalid => "invalid".into(),
        }
    }

    #[test]
    fn link_numbers() {
        assert_eq!(step("3", 5), "open 3");
        assert_eq!(step("6", 5), "invalid");
        assert_eq!(step("0", 5), "invalid");
        assert_eq!(step("1", 12), "wait"); // could be 1, 10, 11 or 12
        assert_eq!(step("2", 12), "open 2"); // 20+ doesn't exist
        assert_eq!(step("12", 12), "open 12");
        assert_eq!(step("13", 12), "invalid");
        assert_eq!(step("1", 1), "open 1");
        assert_eq!(step("10", 120), "wait");
        assert_eq!(step("01", 5), "invalid");
    }

    #[test]
    fn viewer_command() {
        std::env::remove_var("MBOX_TUI_HTML_VIEWER");
        assert_eq!(html_viewer()[0], "w3m");
        assert!(which("sh").is_some());
        assert!(which("definitely-not-a-program-xyz").is_none());
    }
}
