// SPDX-License-Identifier: GPL-3.0-or-later

//! Turns one stored message into what the reader shows: headers, sanitized HTML (or
//! plain text), and the attachment list. Inline `cid:` images are embedded as data
//! URLs; remote content is left for the viewer's Content-Security-Policy to block
//! unless the user asks to load it.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use base64::Engine;
use mail_parser::{Message, MessageParser, MimeHeaders};
use serde::Serialize;

use crate::error::{Error, Result};
use crate::index::{attachment_name, is_inline_image};
use crate::mbox;

/// Inline images larger than this are not embedded (they stay downloadable).
const MAX_INLINE_IMAGE: usize = 8 * 1024 * 1024;

pub fn read_raw(path: &Path, offset: u64, len: u64) -> Result<Vec<u8>> {
    let mut f = File::open(path).map_err(|e| Error::msg(format!("Cannot open {}: {e}", path.display())))?;
    f.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; len as usize];
    f.read_exact(&mut buf).map_err(|_| Error::msg("The mailbox file changed since it was indexed — reopen it to re-index."))?;
    Ok(mbox::unescape(&buf))
}

pub fn parse(raw: &[u8]) -> Result<Message<'_>> {
    MessageParser::default().parse(raw).ok_or_else(|| Error::msg("This message could not be parsed."))
}

#[derive(Debug, Clone, Serialize)]
pub struct Person {
    pub name: Option<String>,
    pub address: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInfo {
    pub index: usize,
    pub name: String,
    pub mime: String,
    pub size: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageView {
    pub id: i64,
    pub subject: String,
    pub from: Vec<Person>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub bcc: Vec<Person>,
    pub reply_to: Vec<Person>,
    pub date: i64,
    pub message_id: String,
    /// Sanitized HTML body fragment, when the message has an HTML part.
    pub html: Option<String>,
    /// Plain-text body, when there is no HTML part.
    pub text: Option<String>,
    /// Whether the HTML refers to remote images / styles (blocked by default).
    pub has_remote: bool,
    pub attachments: Vec<AttachmentInfo>,
    pub labels: Vec<String>,
}

fn people(a: Option<&mail_parser::Address>) -> Vec<Person> {
    a.map(|a| {
        a.iter()
            .map(|x| Person { name: x.name().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()), address: x.address().map(str::to_string) })
            .collect()
    })
    .unwrap_or_default()
}

fn mime_of(part: &mail_parser::MessagePart) -> String {
    part.content_type()
        .map(|c| match c.subtype() {
            Some(s) => format!("{}/{}", c.ctype(), s),
            None => c.ctype().to_string(),
        })
        .unwrap_or_else(|| "application/octet-stream".into())
        .to_ascii_lowercase()
}

pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn data_url(part: &mail_parser::MessagePart) -> Option<String> {
    let bytes = part.contents();
    if bytes.is_empty() || bytes.len() > MAX_INLINE_IMAGE {
        return None;
    }
    Some(format!("data:{};base64,{}", mime_of(part), base64::engine::general_purpose::STANDARD.encode(bytes)))
}

pub fn has_remote_refs(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    ["src=\"http", "src='http", "src=http", "url(http", "url('http", "url(\"http", "background=\"http", "srcset=\"http", "url(//", "src=\"//"]
        .iter()
        .any(|p| lower.contains(p))
}

/// Sanitize an email's HTML for display. Keeps the layout attributes and `<style>`
/// blocks that real-world email depends on; drops scripts, forms, frames, event
/// handlers and anything that is not a plain link or image URL.
pub fn sanitize(html: &str) -> String {
    let mut b = ammonia::Builder::default();
    b.rm_clean_content_tags(&["style"])
        .add_clean_content_tags(&["title"])
        .add_tags(&[
            "style", "center", "font", "table", "thead", "tbody", "tfoot", "tr", "td", "th", "caption", "col", "colgroup", "span", "div",
            "img", "u", "s", "strike", "big", "small", "sub", "sup", "hr", "br", "section", "article", "header", "footer", "main", "figure",
            "figcaption", "picture", "abbr", "address",
        ])
        .add_generic_attributes(&[
            "style", "class", "id", "align", "valign", "bgcolor", "width", "height", "border", "cellpadding", "cellspacing", "dir",
            "color", "face", "size", "background", "role", "lang", "nowrap",
        ])
        .add_tag_attributes("img", &["src", "alt", "title", "width", "height", "srcset"])
        .add_tag_attributes("a", &["href", "title", "name"])
        .add_tag_attributes("td", &["colspan", "rowspan"])
        .add_tag_attributes("th", &["colspan", "rowspan", "scope"])
        .add_tag_attributes("col", &["span"])
        .add_tag_attributes("ol", &["start", "type"])
        .add_tag_attributes("table", &["summary"])
        .add_url_schemes(&["data", "cid"])
        .url_relative(ammonia::UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .strip_comments(true);
    b.clean(html).to_string()
}

/// Build the HTML body: concatenates the HTML body parts (plain-text parts in between
/// become `<pre>`, inline images become `<img>`), resolves `cid:` references.
fn html_body(msg: &Message) -> Option<String> {
    let has_html = (0..msg.html_body_count() as u32).any(|i| msg.html_part(i).map(|p| p.is_text_html()).unwrap_or(false));
    if !has_html {
        return None;
    }
    let mut html = String::new();
    for i in 0..msg.html_body_count() as u32 {
        let Some(part) = msg.html_part(i) else { continue };
        if part.is_text_html() {
            html.push_str(part.text_contents().unwrap_or(""));
        } else if part.is_text() {
            html.push_str("<pre>");
            html.push_str(&escape_html(part.text_contents().unwrap_or("")));
            html.push_str("</pre>");
        } else if mime_of(part).starts_with("image/") && part.content_id().is_none() {
            if let Some(src) = data_url(part) {
                html.push_str(&format!("<p><img src=\"{src}\" alt=\"\"></p>"));
            }
        }
    }
    // Inline images referenced as cid:…
    for part in msg.attachments() {
        if let Some(cid) = part.content_id() {
            let cid = cid.trim_matches(|c| c == '<' || c == '>');
            let needle = format!("cid:{cid}");
            if html.contains(&needle) {
                if let Some(src) = data_url(part) {
                    html = html.replace(&needle, &src);
                }
            }
        }
    }
    Some(html)
}

pub fn view(id: i64, raw: &[u8], labels: Vec<String>) -> Result<MessageView> {
    let msg = parse(raw)?;
    let html = html_body(&msg);
    let has_remote = html.as_deref().map(has_remote_refs).unwrap_or(false);
    let html = html.map(|h| sanitize(&h));
    let text = if html.is_none() { Some(msg.body_text(0).map(|t| t.into_owned()).unwrap_or_default()) } else { None };

    let attachments = msg
        .attachments()
        .enumerate()
        .filter(|(_, p)| !is_inline_image(p))
        .map(|(i, p)| AttachmentInfo { index: i, name: attachment_name(p, i), mime: mime_of(p), size: p.len() })
        .collect();

    Ok(MessageView {
        id,
        subject: msg.subject().unwrap_or("").trim().to_string(),
        from: people(msg.from()),
        to: people(msg.to()),
        cc: people(msg.cc()),
        bcc: people(msg.bcc()),
        reply_to: people(msg.reply_to()),
        date: msg.date().map(|d| d.to_timestamp()).unwrap_or(0),
        message_id: msg.message_id().unwrap_or("").to_string(),
        html,
        text,
        has_remote,
        attachments,
        labels,
    })
}

/// The decoded bytes and file name of attachment `index`.
pub fn attachment(raw: &[u8], index: usize) -> Result<(String, Vec<u8>)> {
    let msg = parse(raw)?;
    let part = msg.attachments().nth(index).ok_or_else(|| Error::msg("Attachment not found"))?;
    let name = attachment_name(part, index);
    // A forwarded message (message/rfc822) is saved as its original bytes.
    let bytes = match part.message() {
        Some(m) => m.raw_message().to_vec(),
        None => part.contents().to_vec(),
    };
    Ok((name, bytes))
}

/// A filesystem-safe version of an attachment name.
pub fn safe_file_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let trimmed = cleaned.trim().trim_start_matches('.').to_string();
    if trimmed.is_empty() {
        "attachment".into()
    } else {
        trimmed.chars().take(180).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizer_keeps_layout_and_drops_active_content() {
        let out = sanitize(concat!(
            "<html><head><title>T</title><style>td{color:red}</style></head><body>",
            "<table width=\"600\" bgcolor=\"#fff\"><tr><td style=\"padding:4px\" onclick=\"x()\">Hi</td></tr></table>",
            "<script>alert(1)</script><iframe src=\"https://evil\"></iframe>",
            "<a href=\"javascript:alert(1)\">bad</a><a href=\"https://ok.example/\">ok</a>",
            "<img src=\"cid:x\"><img src=\"/relative.png\"><form><input></form></body></html>"
        ));
        assert!(out.contains("<style>td{color:red}</style>"), "{out}");
        assert!(out.contains("width=\"600\""));
        assert!(out.contains("style=\"padding:4px\""));
        assert!(!out.contains("onclick"));
        assert!(!out.contains("script"));
        assert!(!out.contains("iframe"));
        assert!(!out.contains("javascript"));
        assert!(out.contains("href=\"https://ok.example/\""));
        assert!(out.contains("rel=\"noopener noreferrer\""));
        assert!(out.contains("src=\"cid:x\""));
        assert!(!out.contains("relative.png"));
        assert!(!out.contains("<input"));
        assert!(!out.contains(">T<"));
    }

    #[test]
    fn renders_html_with_inline_cid_image_and_attachments() {
        let raw = concat!(
            "From: Ann <ann@example.com>\n",
            "To: bob@example.com, Carl <carl@example.com>\n",
            "Subject: Pics\n",
            "Content-Type: multipart/mixed; boundary=\"m\"\n\n",
            "--m\n",
            "Content-Type: multipart/related; boundary=\"r\"\n\n",
            "--r\n",
            "Content-Type: text/html\n\n",
            "<p>Look <img src=\"cid:logo@x\"> and <img src=\"https://tracker.example/p.gif\"></p>\n",
            "--r\n",
            "Content-Type: image/png\n",
            "Content-ID: <logo@x>\n",
            "Content-Transfer-Encoding: base64\n\n",
            "iVBORw0KGgo=\n",
            "--r--\n",
            "--m\n",
            "Content-Type: text/plain; name=\"notes.txt\"\n",
            "Content-Disposition: attachment; filename=\"notes.txt\"\n\n",
            "hello\n",
            "--m--\n"
        );
        let v = view(7, raw.as_bytes(), vec!["Inbox".into()]).unwrap();
        assert_eq!(v.subject, "Pics");
        assert_eq!(v.to.len(), 2);
        let html = v.html.unwrap();
        assert!(html.contains("src=\"data:image/png;base64,iVBORw0KGgo=\""), "{html}");
        assert!(v.has_remote);
        assert_eq!(v.attachments.len(), 1);
        assert_eq!(v.attachments[0].name, "notes.txt");
        let (name, bytes) = attachment(raw.as_bytes(), v.attachments[0].index).unwrap();
        assert_eq!(name, "notes.txt");
        assert_eq!(String::from_utf8(bytes).unwrap().trim(), "hello");
    }

    #[test]
    fn plain_text_messages_stay_text() {
        let v = view(1, b"Subject: hi\n\nJust text <b>not html</b>\n", vec![]).unwrap();
        assert!(v.html.is_none());
        assert_eq!(v.text.as_deref().map(str::trim), Some("Just text <b>not html</b>"));
    }

    #[test]
    fn file_names_are_made_safe() {
        assert_eq!(safe_file_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_file_name("  "), "attachment");
        assert_eq!(safe_file_name("report: Q1?.pdf"), "report_ Q1_.pdf");
    }
}
