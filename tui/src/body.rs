// SPDX-License-Identifier: GPL-3.0-or-later

//! Message bodies as styled terminal lines: HTML is laid out as rich text (bold,
//! italics, tables, lists, numbered links), plain text gets dimmed quotes and
//! highlighted URLs. Search terms are highlighted in both.

use html2text::render::RichAnnotation;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

pub struct Rendered {
    pub lines: Vec<Line<'static>>,
    pub links: Vec<String>,
}

pub fn link_style() -> Style {
    Style::default().fg(Color::Cyan).add_modifier(Modifier::UNDERLINED)
}

fn mark_style() -> Style {
    Style::default().bg(Color::Yellow).fg(Color::Black)
}

/// Split `text` into spans with `base` style, highlighting every term (case-insensitive).
pub fn highlight(text: &str, base: Style, terms: &[String]) -> Vec<Span<'static>> {
    let terms: Vec<String> = terms.iter().map(|t| t.to_lowercase()).filter(|t| !t.is_empty()).collect();
    if terms.is_empty() || text.is_empty() {
        return vec![Span::styled(text.to_string(), base)];
    }
    let lower = text.to_lowercase();
    // Lowercasing can change byte lengths for some scripts; only highlight when it doesn't.
    if lower.len() != text.len() {
        return vec![Span::styled(text.to_string(), base)];
    }
    let mut out = Vec::new();
    let mut i = 0;
    let mut plain_start = 0;
    while i < text.len() {
        let hit = terms.iter().filter(|t| lower[i..].starts_with(t.as_str())).map(|t| t.len()).max();
        match hit {
            Some(n) if text.is_char_boundary(i + n) => {
                if plain_start < i {
                    out.push(Span::styled(text[plain_start..i].to_string(), base));
                }
                out.push(Span::styled(text[i..i + n].to_string(), base.patch(mark_style())));
                i += n;
                plain_start = i;
            }
            _ => {
                i += text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            }
        }
    }
    if plain_start < text.len() {
        out.push(Span::styled(text[plain_start..].to_string(), base));
    }
    out
}

fn style_for(tags: &[RichAnnotation]) -> (Style, Option<&str>) {
    let mut s = Style::default();
    let mut link = None;
    for t in tags {
        match t {
            RichAnnotation::Strong => s = s.add_modifier(Modifier::BOLD),
            RichAnnotation::Emphasis => s = s.add_modifier(Modifier::ITALIC),
            RichAnnotation::Strikeout => s = s.add_modifier(Modifier::CROSSED_OUT),
            RichAnnotation::Code | RichAnnotation::Preformat(_) => s = s.fg(Color::Yellow),
            RichAnnotation::Link(url) => {
                s = s.patch(link_style());
                link = Some(url.as_str());
            }
            RichAnnotation::Image(_) => s = s.fg(Color::DarkGray).add_modifier(Modifier::ITALIC),
            // Email colours are designed for white backgrounds; keep the terminal's own.
            _ => {}
        }
    }
    (s, link)
}

/// Lay out sanitized HTML for a terminal `width` columns wide.
pub fn html(html: &str, width: usize, terms: &[String]) -> Rendered {
    let width = width.max(20);
    let lines = html2text::config::rich()
        .no_link_wrapping()
        .no_table_borders()
        .lines_from_read(html.as_bytes(), width)
        .unwrap_or_default();
    let mut links: Vec<String> = Vec::new();
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut blank_run = 0;
    for line in lines {
        let mut spans: Vec<Span<'static>> = Vec::new();
        let mut current_link: Option<String> = None;
        let mut text_len = 0;
        for ts in line.tagged_strings() {
            let (style, link) = style_for(&ts.tag);
            // A link ends: append its number.
            if current_link.as_deref() != link {
                if let Some(prev) = current_link.take() {
                    spans.push(link_number(&mut links, prev));
                }
                current_link = link.map(str::to_string);
            }
            text_len += ts.s.trim().len();
            spans.extend(highlight(&ts.s, style, terms));
        }
        if let Some(prev) = current_link.take() {
            spans.push(link_number(&mut links, prev));
        }
        // Collapse runs of empty lines (spacer tables in newsletters).
        if text_len == 0 {
            blank_run += 1;
            if blank_run > 1 {
                continue;
            }
        } else {
            blank_run = 0;
        }
        out.push(heading(Line::from(spans)));
    }
    while out.last().map(|l| l.width() == 0 || l.spans.iter().all(|s| s.content.trim().is_empty())).unwrap_or(false) {
        out.pop();
    }
    Rendered { lines: out, links }
}

/// html2text marks headings with "# "; show them bold instead.
fn heading(mut line: Line<'static>) -> Line<'static> {
    let Some(first) = line.spans.first() else { return line };
    let t = first.content.as_ref();
    let hashes = t.chars().take_while(|c| *c == '#').count();
    if hashes == 0 || hashes > 6 || !t[hashes..].starts_with(' ') {
        return line;
    }
    let rest = t[hashes + 1..].to_string();
    line.spans[0].content = rest.into();
    let style = Style::default().add_modifier(Modifier::BOLD).fg(if hashes == 1 { Color::White } else { Color::Reset });
    for s in line.spans.iter_mut() {
        s.style = s.style.patch(style);
    }
    line
}

fn link_number(links: &mut Vec<String>, url: String) -> Span<'static> {
    let n = match links.iter().position(|l| *l == url) {
        Some(i) => i + 1,
        None => {
            links.push(url);
            links.len()
        }
    };
    Span::styled(format!("[{n}]"), Style::default().fg(Color::DarkGray))
}

fn find_url(s: &str) -> Option<(usize, usize)> {
    let start = ["https://", "http://"].iter().filter_map(|p| s.find(p)).min()?;
    let rest = &s[start..];
    let mut end = rest.find(|c: char| c.is_whitespace() || "<>\"'`".contains(c)).unwrap_or(rest.len());
    while end > 0 && ".,;:!?)]}".contains(&rest[..end][end - 1..]) {
        end -= 1;
    }
    Some((start, start + end))
}

/// Wrap plain text to `width`, dim quoted lines and number URLs.
pub fn text(body: &str, width: usize, terms: &[String]) -> Rendered {
    let width = width.max(20);
    let mut links: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for raw in body.replace("\r\n", "\n").lines() {
        let quoted = raw.trim_start().starts_with('>');
        let base = if quoted { Style::default().fg(Color::DarkGray) } else { Style::default() };
        for line in wrap(raw, width) {
            let mut spans = Vec::new();
            let mut rest = line.as_str();
            while let Some((a, b)) = find_url(rest) {
                spans.extend(highlight(&rest[..a], base, terms));
                let url = rest[a..b].to_string();
                spans.extend(highlight(&url, link_style(), terms));
                spans.push(link_number(&mut links, url));
                rest = &rest[b..];
            }
            spans.extend(highlight(rest, base, terms));
            out.push(Line::from(spans));
        }
    }
    while out.last().map(|l: &Line| l.width() == 0).unwrap_or(false) {
        out.pop();
    }
    Rendered { lines: out, links }
}

/// Greedy word wrap by display width; very long words are split.
pub fn wrap(line: &str, width: usize) -> Vec<String> {
    use unicode_width::UnicodeWidthStr;
    if line.width() <= width {
        return vec![line.to_string()];
    }
    let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in line.split_whitespace() {
        let need = if cur.is_empty() { word.width() } else { cur.width() + 1 + word.width() };
        if need > width && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        if cur.is_empty() && out.is_empty() {
            cur.push_str(&indent);
        } else if !cur.is_empty() {
            cur.push(' ');
        }
        if word.width() > width {
            for ch in word.chars() {
                if cur.width() + 1 > width {
                    out.push(std::mem::take(&mut cur));
                }
                cur.push(ch);
            }
        } else {
            cur.push_str(word);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect()).collect()
    }

    #[test]
    fn html_gets_rich_text_and_numbered_links() {
        let r = html("<h1>Hello</h1><p>Read <b>this</b> <a href=\"https://x.org/a\">article</a> and <a href=\"https://x.org/a\">again</a>.</p><table><tr><td>a</td><td>b</td></tr></table>", 60, &[]);
        let text = plain(&r.lines).join("\n");
        assert!(text.starts_with("Hello"), "{text}");
        assert!(r.lines[0].spans[0].style.add_modifier.contains(Modifier::BOLD));
        assert!(text.contains("article[1]"), "{text}");
        assert!(text.contains("again[1]"), "{text}");
        assert_eq!(r.links, vec!["https://x.org/a"]);
        let bold = r.lines.iter().flat_map(|l| &l.spans).find(|s| s.content == "this").unwrap();
        assert!(bold.style.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn plain_text_quotes_links_and_wrap() {
        let r = text("See https://example.com/x.\n> quoted line\nword ".to_string().repeat(1).as_str(), 40, &["see".into()]);
        let t = plain(&r.lines);
        assert_eq!(t[0], "See https://example.com/x[1].");
        assert_eq!(r.links, vec!["https://example.com/x"]);
        assert_eq!(r.lines[1].spans[0].style.fg, Some(Color::DarkGray));
        assert_eq!(r.lines[0].spans[0].style.bg, Some(Color::Yellow));
        assert_eq!(wrap("aaa bbb ccc", 7), vec!["aaa bbb", "ccc"]);
        assert_eq!(wrap("  indented text here", 10), vec!["  indented", "text here"]);
    }

    #[test]
    fn highlighting() {
        let s = highlight("Invoice and invoices", Style::default(), &["invoice".into()]);
        let marked: Vec<_> = s.iter().filter(|s| s.style.bg == Some(Color::Yellow)).map(|s| s.content.to_string()).collect();
        assert_eq!(marked, vec!["Invoice", "invoice"]);
    }
}
