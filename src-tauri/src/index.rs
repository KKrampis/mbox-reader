// SPDX-License-Identifier: GPL-3.0-or-later

//! The on-disk index: one SQLite database per opened mailbox, with message metadata,
//! byte offsets back into the mbox file(s), Gmail labels / folders and an FTS5
//! full-text index. Message bodies are never copied; they are re-read from the mbox
//! with a single seek when a message is opened.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, UNIX_EPOCH};

use mail_parser::{HeaderValue, MessageParser, MimeHeaders};
use rayon::prelude::*;
use rusqlite::{params, params_from_iter, types::Value, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::mbox::{self, MboxReader, RawMessage};
use crate::query;

/// Bump when the schema or the extraction changes, to force a re-index.
const INDEX_VERSION: &str = "2";
/// Cap on the body text that goes into the full-text index, per message.
const MAX_INDEXED_BODY: usize = 256 * 1024;
const BATCH: usize = 512;

// ------------------------------------------------------------------ sources

#[derive(Debug, Clone, Serialize)]
pub struct SourceFile {
    pub path: PathBuf,
    /// Display name: the folder name for multi-file sources, the file stem otherwise.
    pub name: String,
    pub size: u64,
    pub mtime: u64,
}

fn looks_like_mbox(path: &Path) -> bool {
    let mut buf = [0u8; 5];
    File::open(path).and_then(|mut f| f.read_exact(&mut buf)).is_ok() && &buf == b"From "
}

fn file_entry(path: &Path, name: String) -> Option<SourceFile> {
    let meta = fs::metadata(path).ok()?;
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    Some(SourceFile { path: path.to_path_buf(), name, size: meta.len(), mtime })
}

/// Clean a folder name: "Inbox.mbox" → "Inbox", "Work.sbd/Clients" → "Work/Clients".
fn display_name(rel: &Path) -> String {
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .filter(|p| p != "mbox")
        .map(|p| {
            for ext in [".mbox", ".sbd", ".mbx", ".mbs"] {
                if let Some(s) = p.strip_suffix(ext) {
                    return s.to_string();
                }
            }
            p
        })
        .collect();
    if parts.is_empty() {
        "Mailbox".into()
    } else {
        parts.join("/")
    }
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<SourceFile>, depth: usize) {
    if depth > 8 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let path = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            walk(&path, root, out, depth + 1);
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let ext = Path::new(&lower).extension().map(|e| e.to_string_lossy().to_string());
        let candidate = match ext.as_deref() {
            Some("mbox" | "mbx" | "mbs") => true,
            None => lower == "mbox" || looks_like_mbox(&path),
            Some(_) => false,
        };
        if candidate {
            let rel = path.strip_prefix(root).unwrap_or(&path);
            if let Some(f) = file_entry(&path, display_name(rel)) {
                out.push(f);
            }
        }
    }
}

/// Resolve what the user opened (a file, an Apple Mail `.mbox` bundle, or a folder of
/// mailboxes) into the list of mbox files to index.
pub fn discover(path: &Path) -> Result<Vec<SourceFile>> {
    if path.is_file() {
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Mailbox".into());
        return Ok(file_entry(path, stem).into_iter().collect());
    }
    if !path.is_dir() {
        return Err(Error::msg(format!("{} does not exist", path.display())));
    }
    let mut out = Vec::new();
    walk(path, path, &mut out, 0);
    if out.is_empty() {
        return Err(Error::msg("No mbox files found in that folder."));
    }
    // A folder that is itself one mailbox (Apple Mail export: Foo.mbox/mbox).
    if out.len() == 1 {
        out[0].name = display_name(Path::new(&path.file_name().unwrap_or_default()));
    }
    Ok(out)
}

fn fingerprint(files: &[SourceFile]) -> String {
    let mut h = Sha256::new();
    h.update(INDEX_VERSION.as_bytes());
    for f in files {
        h.update(f.path.to_string_lossy().as_bytes());
        h.update(f.size.to_le_bytes());
        h.update(f.mtime.to_le_bytes());
    }
    hex::encode(h.finalize())
}

/// Where the index for a source lives.
pub fn index_path(cache_dir: &Path, source: &Path) -> PathBuf {
    let digest = hex::encode(Sha256::digest(source.to_string_lossy().as_bytes()));
    cache_dir.join(format!("{}.sqlite", &digest[..24]))
}

// ------------------------------------------------------------- extraction

/// Everything we store about one message.
#[derive(Debug, Default)]
pub struct Row {
    pub offset: u64,
    pub len: u64,
    pub date: i64,
    pub from_name: String,
    pub from_addr: String,
    pub to_text: String,
    pub recipients: String,
    pub subject: String,
    pub snippet: String,
    pub body: String,
    pub attachment_names: Vec<String>,
    pub attachments: i64,
    pub message_id: String,
    pub thread_key: String,
    pub labels: Vec<String>,
}

fn header_ids(v: &HeaderValue) -> Vec<String> {
    match v {
        HeaderValue::Text(t) => vec![t.to_string()],
        HeaderValue::TextList(l) => l.iter().map(|t| t.to_string()).collect(),
        _ => Vec::new(),
    }
}

pub fn format_address(name: Option<&str>, addr: Option<&str>) -> String {
    match (name.map(str::trim).filter(|s| !s.is_empty()), addr) {
        (Some(n), Some(a)) => format!("{n} <{a}>"),
        (Some(n), None) => n.to_string(),
        (None, Some(a)) => a.to_string(),
        (None, None) => String::new(),
    }
}

fn address_list(a: Option<&mail_parser::Address>) -> Vec<String> {
    a.map(|a| a.iter().map(|x| format_address(x.name(), x.address())).filter(|s| !s.is_empty()).collect()).unwrap_or_default()
}

/// Split a Gmail `X-Gmail-Labels` value: comma separated, entries may be quoted.
pub fn split_labels(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in raw.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            '\r' | '\n' => {}
            c => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

fn truncate_chars(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// A one-line preview: skip quoted replies and collapse whitespace.
pub fn make_snippet(body: &str) -> String {
    let mut out = String::new();
    'lines: for line in body.lines() {
        let t = line.trim();
        if t.starts_with('>') {
            continue;
        }
        for word in t.split_whitespace() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(word);
            if out.len() > 240 {
                break 'lines;
            }
        }
    }
    let t = truncate_chars(&out, 220);
    if t.len() < out.len() {
        format!("{}…", t.trim_end())
    } else {
        out
    }
}

/// Is this part an inline image referenced from the HTML (not a "real" attachment)?
pub fn is_inline_image(part: &mail_parser::MessagePart) -> bool {
    let is_image = part.content_type().map(|c| c.ctype().eq_ignore_ascii_case("image")).unwrap_or(false);
    let disposition_attachment =
        part.content_disposition().map(|d| d.ctype().eq_ignore_ascii_case("attachment")).unwrap_or(false);
    is_image && part.content_id().is_some() && !disposition_attachment
}

pub fn attachment_name(part: &mail_parser::MessagePart, index: usize) -> String {
    if let Some(n) = part.attachment_name() {
        return n.to_string();
    }
    if let Some(m) = part.message() {
        if let Some(s) = m.subject() {
            return format!("{s}.eml");
        }
        return format!("message-{}.eml", index + 1);
    }
    let ext = part.content_type().and_then(|c| c.subtype().map(|s| s.to_ascii_lowercase())).unwrap_or_else(|| "bin".into());
    format!("attachment-{}.{}", index + 1, ext)
}

/// Insert line breaks after block-level closing tags so that the HTML→text conversion
/// does not glue a heading to the paragraph after it ("Top storyTomorrow…").
pub fn block_breaks(html: &str) -> String {
    const BLOCKS: [&str; 16] = ["h1", "h2", "h3", "h4", "h5", "h6", "div", "tr", "li", "td", "th", "table", "blockquote", "section", "header", "footer"];
    let mut out = String::with_capacity(html.len() + html.len() / 16);
    let mut rest = html;
    while let Some(i) = rest.find("</") {
        let (head, tail) = rest.split_at(i);
        out.push_str(head);
        let name_end = tail[2..].find(|c: char| !c.is_ascii_alphanumeric()).map(|n| n + 2).unwrap_or(tail.len());
        let name = &tail[2..name_end];
        let close = tail.find('>').map(|n| n + 1).unwrap_or(tail.len());
        out.push_str(&tail[..close]);
        if BLOCKS.iter().any(|b| b.eq_ignore_ascii_case(name)) {
            out.push_str(if name.eq_ignore_ascii_case("td") || name.eq_ignore_ascii_case("th") { " " } else { "<br>" });
        }
        rest = &tail[close..];
    }
    out.push_str(rest);
    out
}

/// The text used for the snippet and the full-text index. HTML-only messages get a
/// block-aware HTML→text conversion.
fn index_text(msg: &mail_parser::Message) -> String {
    match msg.text_part(0) {
        Some(part) if part.is_text_html() => {
            mail_parser::decoders::html::html_to_text(&block_breaks(part.text_contents().unwrap_or("")))
        }
        Some(_) => msg.body_text(0).map(|b| b.into_owned()).unwrap_or_default(),
        None => String::new(),
    }
}

pub fn extract(raw: &RawMessage) -> Row {
    let needs_unescape = raw.bytes.windows(6).any(|w| w == b">From ");
    let unescaped;
    let data: &[u8] = if needs_unescape {
        unescaped = mbox::unescape(&raw.bytes);
        &unescaped
    } else {
        &raw.bytes
    };

    let mut row = Row { offset: raw.offset, len: raw.len, ..Default::default() };
    let Some(msg) = MessageParser::default().parse(data) else {
        row.subject = "(unreadable message)".into();
        row.thread_key = format!("#{}", raw.offset);
        return row;
    };

    row.subject = msg.subject().unwrap_or("").trim().to_string();
    if let Some(from) = msg.from().and_then(|f| f.first()) {
        row.from_name = from.name().unwrap_or("").trim().to_string();
        row.from_addr = from.address().unwrap_or("").trim().to_string();
    }
    let to = address_list(msg.to());
    let cc = address_list(msg.cc());
    let bcc = address_list(msg.bcc());
    row.to_text = to.join(", ");
    row.recipients = [to, cc, bcc].concat().join(", ");
    row.date = msg.date().map(|d| d.to_timestamp()).unwrap_or(0);
    row.message_id = msg.message_id().unwrap_or("").to_string();

    // Thread: Gmail's own thread id when present, else the root of References.
    row.thread_key = msg
        .header_raw("X-GM-THRID")
        .map(|t| format!("gm:{}", t.trim()))
        .or_else(|| header_ids(msg.references()).into_iter().next())
        .or_else(|| header_ids(msg.in_reply_to()).into_iter().next())
        .or_else(|| (!row.message_id.is_empty()).then(|| row.message_id.clone()))
        .unwrap_or_else(|| format!("#{}", raw.offset));

    if let Some(l) = msg.header_raw("X-Gmail-Labels") {
        row.labels = split_labels(l);
    }

    let body = index_text(&msg);
    row.snippet = make_snippet(&body);
    row.body = truncate_chars(&body, MAX_INDEXED_BODY).to_string();

    for (i, part) in msg.attachments().enumerate() {
        if is_inline_image(part) {
            continue;
        }
        row.attachments += 1;
        row.attachment_names.push(attachment_name(part, i));
    }
    row
}

// --------------------------------------------------------------- building

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub file_name: String,
    pub file_index: usize,
    pub file_count: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub messages: u64,
}

const SCHEMA: &str = r#"
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE files(id INTEGER PRIMARY KEY, path TEXT NOT NULL, name TEXT NOT NULL);
CREATE TABLE messages(
  id INTEGER PRIMARY KEY,
  file_id INTEGER NOT NULL,
  offset INTEGER NOT NULL,
  len INTEGER NOT NULL,
  date INTEGER NOT NULL,
  from_name TEXT NOT NULL,
  from_addr TEXT NOT NULL,
  to_text TEXT NOT NULL,
  subject TEXT NOT NULL,
  snippet TEXT NOT NULL,
  attachments INTEGER NOT NULL,
  message_id TEXT NOT NULL,
  thread_key TEXT NOT NULL,
  thread_size INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE labels(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
CREATE TABLE message_labels(label_id INTEGER NOT NULL, msg_id INTEGER NOT NULL, PRIMARY KEY(label_id, msg_id)) WITHOUT ROWID;
CREATE VIRTUAL TABLE fts USING fts5(
  subject, sender, recipients, body, attachments,
  content='', tokenize='unicode61 remove_diacritics 2', prefix='2 3'
);
"#;

/// Build a fresh index for `files` at `db_path`. Writes to a temporary file and moves
/// it into place only when complete, so an interrupted build is never reused.
pub fn build(db_path: &Path, files: &[SourceFile], cancel: &AtomicBool, mut progress: impl FnMut(&Progress)) -> Result<()> {
    if let Some(dir) = db_path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = db_path.with_extension("building");
    let _ = fs::remove_file(&tmp);
    let mut db = Connection::open(&tmp)?;
    db.execute_batch("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-65536;")?;
    db.execute_batch(SCHEMA)?;

    let bytes_total: u64 = files.iter().map(|f| f.size).sum();
    let mut prog = Progress { file_name: String::new(), file_index: 0, file_count: files.len(), bytes_done: 0, bytes_total, messages: 0 };
    let mut label_ids: HashMap<String, i64> = HashMap::new();
    let mut last_emit = Instant::now();
    let parser_pool = rayon::ThreadPoolBuilder::new().build().map_err(|e| Error::msg(e.to_string()))?;

    let tx = db.transaction()?;
    {
        let mut ins_file = tx.prepare("INSERT INTO files(id, path, name) VALUES (?1, ?2, ?3)")?;
        let mut ins_msg = tx.prepare(
            "INSERT INTO messages(file_id, offset, len, date, from_name, from_addr, to_text, subject, snippet, attachments, message_id, thread_key)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )?;
        let mut ins_fts = tx.prepare("INSERT INTO fts(rowid, subject, sender, recipients, body, attachments) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
        let mut ins_label = tx.prepare("INSERT INTO labels(name) VALUES (?1)")?;
        let mut ins_ml = tx.prepare("INSERT OR IGNORE INTO message_labels(label_id, msg_id) VALUES (?1, ?2)")?;

        let mut done_before = 0u64;
        for (fi, f) in files.iter().enumerate() {
            let file_id = fi as i64 + 1;
            ins_file.execute(params![file_id, f.path.to_string_lossy(), f.name])?;
            prog.file_name = f.name.clone();
            prog.file_index = fi;

            let reader = BufReader::with_capacity(1 << 20, File::open(&f.path)?);
            let mut it = MboxReader::new(reader);
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err(Error::Cancelled);
                }
                let mut batch: Vec<RawMessage> = Vec::with_capacity(BATCH);
                for m in it.by_ref() {
                    batch.push(m?);
                    if batch.len() == BATCH {
                        break;
                    }
                }
                if batch.is_empty() {
                    break;
                }
                let rows: Vec<Row> = parser_pool.install(|| batch.par_iter().map(extract).collect());
                drop(batch);
                for r in rows {
                    ins_msg.execute(params![
                        file_id,
                        r.offset as i64,
                        r.len as i64,
                        r.date,
                        r.from_name,
                        r.from_addr,
                        r.to_text,
                        r.subject,
                        r.snippet,
                        r.attachments,
                        r.message_id,
                        r.thread_key
                    ])?;
                    let id = tx.last_insert_rowid();
                    let sender = format_address(Some(&r.from_name), Some(&r.from_addr));
                    ins_fts.execute(params![id, r.subject, sender, r.recipients, r.body, r.attachment_names.join(" ")])?;
                    for l in &r.labels {
                        let lid = match label_ids.get(l) {
                            Some(id) => *id,
                            None => {
                                ins_label.execute([l])?;
                                let lid = tx.last_insert_rowid();
                                label_ids.insert(l.clone(), lid);
                                lid
                            }
                        };
                        ins_ml.execute(params![lid, id])?;
                    }
                    prog.messages += 1;
                }
                prog.bytes_done = done_before + it.position();
                if last_emit.elapsed().as_millis() > 150 {
                    progress(&prog);
                    last_emit = Instant::now();
                }
            }
            done_before += f.size;
        }

        tx.execute_batch(
            "CREATE INDEX messages_date ON messages(date, id);
             CREATE INDEX messages_thread ON messages(thread_key, date);
             CREATE INDEX messages_file ON messages(file_id, date);
             CREATE INDEX message_labels_msg ON message_labels(msg_id);
             UPDATE messages SET thread_size = t.n FROM (SELECT thread_key, count(*) AS n FROM messages GROUP BY thread_key) AS t
               WHERE messages.thread_key = t.thread_key AND t.n > 1;",
        )?;
        let mut meta = tx.prepare("INSERT INTO meta(key, value) VALUES (?1, ?2)")?;
        meta.execute(["version", INDEX_VERSION])?;
        meta.execute(["fingerprint", &fingerprint(files)])?;
    }
    tx.commit()?;
    prog.bytes_done = bytes_total;
    progress(&prog);
    db.execute_batch("INSERT INTO fts(fts) VALUES('optimize'); ANALYZE;")?;
    db.close().map_err(|(_, e)| e)?;
    fs::rename(&tmp, db_path)?;
    Ok(())
}

/// Open an existing index if it matches the current files; `None` if it must be rebuilt.
pub fn open_existing(db_path: &Path, files: &[SourceFile]) -> Option<Connection> {
    if !db_path.exists() {
        return None;
    }
    let db = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    let fp: String = db.query_row("SELECT value FROM meta WHERE key='fingerprint'", [], |r| r.get(0)).ok()?;
    (fp == fingerprint(files)).then_some(db)
}

pub fn open_readonly(db_path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    db.execute_batch("PRAGMA cache_size=-32768; PRAGMA mmap_size=268435456;")?;
    Ok(db)
}

// ---------------------------------------------------------------- queries

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: i64,
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailboxInfo {
    pub path: String,
    pub name: String,
    pub total: i64,
    pub with_attachments: i64,
    pub first_date: i64,
    pub last_date: i64,
    pub files: Vec<Folder>,
    pub labels: Vec<Folder>,
}

pub fn info(db: &Connection, source: &Path) -> Result<MailboxInfo> {
    let (total, with_att, first, last): (i64, i64, i64, i64) = db.query_row(
        "SELECT count(*), coalesce(sum(attachments > 0), 0), coalesce(min(nullif(date, 0)), 0), coalesce(max(date), 0) FROM messages",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let mut st = db.prepare("SELECT f.id, f.name, count(m.id) FROM files f LEFT JOIN messages m ON m.file_id = f.id GROUP BY f.id ORDER BY f.id")?;
    let files = st.query_map([], |r| Ok(Folder { id: r.get(0)?, name: r.get(1)?, count: r.get(2)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut st = db.prepare(
        "SELECT l.id, l.name, count(*) AS n FROM labels l JOIN message_labels ml ON ml.label_id = l.id GROUP BY l.id ORDER BY n DESC, l.name",
    )?;
    let labels = st.query_map([], |r| Ok(Folder { id: r.get(0)?, name: r.get(1)?, count: r.get(2)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let name = display_name(Path::new(&source.file_name().unwrap_or(source.as_os_str())));
    Ok(MailboxInfo {
        path: source.to_string_lossy().to_string(),
        name,
        total,
        with_attachments: with_att,
        first_date: first,
        last_date: last,
        files,
        labels,
    })
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ListRequest {
    pub query: String,
    pub label: Option<i64>,
    pub file: Option<i64>,
    pub attachments: bool,
    pub oldest_first: bool,
    pub offset: i64,
    pub limit: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: i64,
    pub date: i64,
    pub from_name: String,
    pub from_addr: String,
    pub to_text: String,
    pub subject: String,
    pub snippet: String,
    pub attachments: i64,
    pub thread_size: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListResult {
    pub total: i64,
    pub items: Vec<Summary>,
    pub terms: Vec<String>,
}

const SUMMARY_COLS: &str = "m.id, m.date, m.from_name, m.from_addr, m.to_text, m.subject, m.snippet, m.attachments, m.thread_size";

fn summary(r: &rusqlite::Row) -> rusqlite::Result<Summary> {
    Ok(Summary {
        id: r.get(0)?,
        date: r.get(1)?,
        from_name: r.get(2)?,
        from_addr: r.get(3)?,
        to_text: r.get(4)?,
        subject: r.get(5)?,
        snippet: r.get(6)?,
        attachments: r.get(7)?,
        thread_size: r.get(8)?,
    })
}

pub fn list(db: &Connection, req: &ListRequest) -> Result<ListResult> {
    let q = query::parse(&req.query);
    let mut conds: Vec<String> = Vec::new();
    let mut args: Vec<Value> = Vec::new();

    if let Some(fts) = &q.fts {
        conds.push("m.id IN (SELECT rowid FROM fts WHERE fts MATCH ?)".into());
        args.push(fts.clone().into());
    }
    for ex in &q.exclude {
        conds.push("m.id NOT IN (SELECT rowid FROM fts WHERE fts MATCH ?)".into());
        args.push(ex.clone().into());
    }
    if q.has_attachment || req.attachments {
        conds.push("m.attachments > 0".into());
    }
    for l in &q.labels {
        conds.push(
            "m.id IN (SELECT ml.msg_id FROM message_labels ml JOIN labels l ON l.id = ml.label_id WHERE l.name = ? COLLATE NOCASE
                      UNION SELECT m2.id FROM messages m2 JOIN files f ON f.id = m2.file_id WHERE f.name = ? COLLATE NOCASE)"
                .into(),
        );
        args.push(l.clone().into());
        args.push(l.clone().into());
    }
    if let Some(b) = q.before {
        conds.push("m.date < ?".into());
        args.push(b.into());
    }
    if let Some(a) = q.after {
        conds.push("m.date >= ?".into());
        args.push(a.into());
    }
    if let Some(label) = req.label {
        conds.push("m.id IN (SELECT msg_id FROM message_labels WHERE label_id = ?)".into());
        args.push(label.into());
    }
    if let Some(file) = req.file {
        conds.push("m.file_id = ?".into());
        args.push(file.into());
    }

    let where_ = if conds.is_empty() { String::new() } else { format!("WHERE {}", conds.join(" AND ")) };
    let map_fts = |e: rusqlite::Error| -> Error {
        let s = e.to_string();
        if s.contains("fts5") || s.contains("syntax error") {
            Error::msg("That search could not be understood — try removing special characters.")
        } else {
            e.into()
        }
    };

    let total: i64 =
        db.query_row(&format!("SELECT count(*) FROM messages m {where_}"), params_from_iter(args.iter()), |r| r.get(0)).map_err(map_fts)?;

    let order = if req.oldest_first { "m.date ASC, m.id ASC" } else { "m.date DESC, m.id DESC" };
    let limit = if req.limit <= 0 { 200 } else { req.limit.min(2000) };
    let sql = format!("SELECT {SUMMARY_COLS} FROM messages m {where_} ORDER BY {order} LIMIT {limit} OFFSET {}", req.offset.max(0));
    let mut st = db.prepare(&sql)?;
    let items = st.query_map(params_from_iter(args.iter()), summary).map_err(map_fts)?.collect::<rusqlite::Result<Vec<_>>>().map_err(map_fts)?;
    Ok(ListResult { total, items, terms: q.terms })
}

pub fn thread(db: &Connection, id: i64) -> Result<Vec<Summary>> {
    let mut st = db.prepare(&format!(
        "SELECT {SUMMARY_COLS} FROM messages m WHERE m.thread_key = (SELECT thread_key FROM messages WHERE id = ?1) ORDER BY m.date ASC, m.id ASC LIMIT 500"
    ))?;
    let items = st.query_map([id], summary)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(items)
}

/// Location of a message's bytes.
pub fn locate(db: &Connection, id: i64) -> Result<(PathBuf, u64, u64)> {
    db.query_row("SELECT f.path, m.offset, m.len FROM messages m JOIN files f ON f.id = m.file_id WHERE m.id = ?1", [id], |r| {
        Ok((PathBuf::from(r.get::<_, String>(0)?), r.get::<_, i64>(1)? as u64, r.get::<_, i64>(2)? as u64))
    })
    .map_err(|_| Error::msg("Message not found"))
}

pub fn labels_of(db: &Connection, id: i64) -> Result<Vec<String>> {
    let mut st = db.prepare("SELECT l.name FROM message_labels ml JOIN labels l ON l.id = ml.label_id WHERE ml.msg_id = ?1 ORDER BY l.name")?;
    let v = st.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const SAMPLE: &str = concat!(
        "From a@x Sat Jan  3 01:05:34 2015\n",
        "From: Alice Example <alice@example.com>\n",
        "To: Bob <bob@example.com>\n",
        "Subject: Quarterly invoice\n",
        "Date: Sat, 03 Jan 2015 01:05:34 +0000\n",
        "Message-ID: <root@example.com>\n",
        "X-Gmail-Labels: Inbox,\"Work, Clients\"\n",
        "\n",
        "Please find the invoice attached. Café prices went up.\n",
        ">From the archive: nothing.\n",
        "\n",
        "From b@x Sun Jan  4 09:00:00 2015\n",
        "From: Bob <bob@example.com>\n",
        "To: Alice Example <alice@example.com>\n",
        "Subject: Re: Quarterly invoice\n",
        "Date: Sun, 04 Jan 2015 09:00:00 +0000\n",
        "Message-ID: <reply@example.com>\n",
        "In-Reply-To: <root@example.com>\n",
        "References: <root@example.com>\n",
        "X-Gmail-Labels: Sent\n",
        "Content-Type: multipart/mixed; boundary=\"b\"\n",
        "\n",
        "--b\n",
        "Content-Type: text/html; charset=utf-8\n",
        "\n",
        "<p>Thanks, <b>paid</b> today.</p>\n",
        "--b\n",
        "Content-Type: application/pdf; name=\"receipt.pdf\"\n",
        "Content-Disposition: attachment; filename=\"receipt.pdf\"\n",
        "Content-Transfer-Encoding: base64\n",
        "\n",
        "JVBERi0xLjQK\n",
        "--b--\n",
        "\n",
        "From c@x Mon Feb  2 10:00:00 2015\n",
        "From: Carol <carol@example.org>\n",
        "Subject: Lunch?\n",
        "Date: Mon, 02 Feb 2015 10:00:00 +0000\n",
        "\n",
        "Noodles at noon\n",
    );

    fn build_sample() -> (tempfile::TempDir, Connection, Vec<SourceFile>) {
        let dir = tempfile::tempdir().unwrap();
        let mbox_path = dir.path().join("All mail.mbox");
        File::create(&mbox_path).unwrap().write_all(SAMPLE.as_bytes()).unwrap();
        let files = discover(&mbox_path).unwrap();
        let db_path = index_path(dir.path(), &mbox_path);
        let mut seen = 0;
        build(&db_path, &files, &AtomicBool::new(false), |p| seen = p.messages).unwrap();
        assert_eq!(seen, 3);
        let db = open_existing(&db_path, &files).expect("fresh index is reusable");
        (dir, db, files)
    }

    fn search(db: &Connection, q: &str) -> Vec<String> {
        list(db, &ListRequest { query: q.into(), ..Default::default() }).unwrap().items.into_iter().map(|s| s.subject).collect()
    }

    #[test]
    fn indexes_and_searches() {
        let (_d, db, files) = build_sample();
        let info = info(&db, &files[0].path).unwrap();
        assert_eq!(info.total, 3);
        assert_eq!(info.with_attachments, 1);
        assert_eq!(info.files[0].name, "All mail");
        let labels: Vec<_> = info.labels.iter().map(|l| l.name.as_str()).collect();
        assert!(labels.contains(&"Work, Clients"));

        assert_eq!(search(&db, ""), vec!["Lunch?", "Re: Quarterly invoice", "Quarterly invoice"]);
        assert_eq!(search(&db, "invo"), vec!["Re: Quarterly invoice", "Quarterly invoice"]);
        assert_eq!(search(&db, "cafe"), vec!["Quarterly invoice"]); // diacritics folded
        assert_eq!(search(&db, "paid"), vec!["Re: Quarterly invoice"]); // HTML body indexed
        assert_eq!(search(&db, "file:receipt"), vec!["Re: Quarterly invoice"]);
        assert_eq!(search(&db, "from:carol"), vec!["Lunch?"]);
        assert_eq!(search(&db, "invoice -paid"), vec!["Quarterly invoice"]);
        assert_eq!(search(&db, "has:attachment"), vec!["Re: Quarterly invoice"]);
        assert_eq!(search(&db, "label:sent"), vec!["Re: Quarterly invoice"]);
        assert_eq!(search(&db, "after:2015-02"), vec!["Lunch?"]);
        assert_eq!(search(&db, "before:2015-01-04"), vec!["Quarterly invoice"]);
    }

    #[test]
    fn threads_and_locations() {
        let (_d, db, _files) = build_sample();
        let all = list(&db, &ListRequest::default()).unwrap();
        let reply = all.items.iter().find(|s| s.subject.starts_with("Re:")).unwrap();
        assert_eq!(reply.thread_size, 2);
        let t = thread(&db, reply.id).unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].subject, "Quarterly invoice");

        let (path, off, len) = locate(&db, t[0].id).unwrap();
        let bytes = fs::read(path).unwrap();
        let raw = &bytes[off as usize..(off + len) as usize];
        assert!(raw.starts_with(b"From: Alice"));
        assert!(raw.ends_with(b">From the archive: nothing.\n"));
    }

    #[test]
    fn stale_index_is_not_reused() {
        let (dir, _db, files) = build_sample();
        let mut changed = files.clone();
        changed[0].size += 1;
        let db_path = index_path(dir.path(), &files[0].path);
        assert!(open_existing(&db_path, &changed).is_none());
    }

    #[test]
    fn helpers() {
        assert_eq!(split_labels("Inbox,\"Category Updates\",Important"), vec!["Inbox", "Category Updates", "Important"]);
        assert_eq!(display_name(Path::new("Work.sbd/Clients")), "Work/Clients");
        assert_eq!(display_name(Path::new("Archive.mbox/mbox")), "Archive");
        assert_eq!(make_snippet("Hi there,\n\n> quoted\n  how   are you?"), "Hi there, how are you?");
        let text = mail_parser::decoders::html::html_to_text(&block_breaks("<h1>Top story</h1><p>Body</p><table><tr><td>a</td><td>b</td></tr></table>"));
        assert_eq!(make_snippet(&text), "Top story Body a b");
    }
}
