// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawing.

use chrono::{Datelike, Local, TimeZone};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Focus, Popup};
use crate::body::highlight;
use crate::render::Person;

const ACCENT: Color = Color::Cyan;

fn dim() -> Style {
    Style::default().fg(Color::DarkGray)
}

fn count(n: i64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn list_date(ts: i64) -> String {
    if ts == 0 {
        return String::new();
    }
    let Some(d) = Local.timestamp_opt(ts, 0).single() else { return String::new() };
    let now = Local::now();
    if d.date_naive() == now.date_naive() {
        d.format("%H:%M").to_string()
    } else if d.year() == now.year() {
        d.format("%b %e").to_string()
    } else {
        d.format("%Y-%m-%d").to_string()
    }
}

fn full_date(ts: i64) -> String {
    if ts == 0 {
        return "no date".into();
    }
    Local.timestamp_opt(ts, 0).single().map(|d| d.format("%a, %e %b %Y %H:%M").to_string()).unwrap_or_default()
}

fn people(p: &[Person]) -> String {
    p.iter()
        .map(|x| match (&x.name, &x.address) {
            (Some(n), Some(a)) => format!("{n} <{a}>"),
            (Some(n), None) => n.clone(),
            (None, Some(a)) => a.clone(),
            _ => String::new(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Truncate to a display width, adding an ellipsis.
fn fit(s: &str, width: usize) -> String {
    if s.width() <= width {
        return s.to_string();
    }
    let mut out = String::new();
    for c in s.chars() {
        if out.width() + 2 > width {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

fn panel<'a>(title: String, focused: bool) -> Block<'a> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(if focused { Style::default().fg(ACCENT) } else { dim() })
        .title(Span::styled(format!(" {title} "), if focused { Style::default().fg(ACCENT).add_modifier(Modifier::BOLD) } else { Style::default() }))
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    let rows = Layout::default().direction(Direction::Vertical).constraints([Constraint::Length(1), Constraint::Min(5), Constraint::Length(1)]).split(area);

    draw_top(f, app, rows[0]);

    app.wide = area.width >= 110;
    let mut constraints = Vec::new();
    if app.show_sidebar {
        constraints.push(Constraint::Length(26));
    }
    let reader_visible = app.wide || app.focus == Focus::Reader;
    let list_visible = app.wide || app.focus != Focus::Reader;
    if list_visible {
        constraints.push(if app.wide { Constraint::Percentage(38) } else { Constraint::Min(30) });
    }
    if reader_visible {
        constraints.push(Constraint::Min(40));
    }
    let cols = Layout::default().direction(Direction::Horizontal).constraints(constraints).split(rows[1]);
    let mut i = 0;
    app.sidebar_area = Rect::default();
    app.list_area = Rect::default();
    app.reader_area = Rect::default();
    if app.show_sidebar {
        app.sidebar_area = cols[i];
        draw_sidebar(f, app, cols[i]);
        i += 1;
    }
    if list_visible {
        app.list_area = cols[i];
        draw_list(f, app, cols[i]);
        i += 1;
    }
    if reader_visible {
        app.reader_area = cols[i];
        draw_reader(f, app, cols[i]);
    }

    draw_status(f, app, rows[2]);

    match &app.popup {
        Popup::None => {}
        Popup::Help => draw_help(f, area),
        Popup::Links(sel) => draw_links(f, app, area, *sel),
        Popup::Attachments(sel) => draw_attachments(f, app, area, *sel),
        Popup::Source(s, scroll) => {
            let r = centered(area, 92, 90);
            f.render_widget(Clear, r);
            let p = Paragraph::new(s.as_str()).block(panel("Message source — Esc to close".into(), true)).wrap(Wrap { trim: false }).scroll((*scroll, 0));
            f.render_widget(p, r);
        }
    }
}

fn draw_top(f: &mut Frame, app: &App, area: Rect) {
    let mut spans = vec![
        Span::styled(" mbox-tui ", Style::default().fg(Color::Black).bg(ACCENT).add_modifier(Modifier::BOLD)),
        Span::raw(" "),
        Span::styled(app.info.name.clone(), Style::default().add_modifier(Modifier::BOLD)),
        Span::styled(format!("  {}  ", app.scope.name()), dim()),
    ];
    if let Some(buf) = &app.editing {
        spans.push(Span::styled(" / ", Style::default().fg(Color::Black).bg(Color::Yellow)));
        spans.push(Span::raw(format!(" {buf}")));
        spans.push(Span::styled("█", Style::default().fg(ACCENT)));
    } else if !app.query.is_empty() {
        spans.push(Span::styled(" search: ", dim()));
        spans.push(Span::styled(app.query.clone(), Style::default().fg(Color::Yellow)));
        spans.push(Span::styled("  (Esc clears)", dim()));
    } else {
        spans.push(Span::styled("press / to search", dim()));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_status(f: &mut Frame, app: &App, area: Rect) {
    let line = if !app.status.is_empty() {
        Line::from(Span::styled(format!(" {}", app.status), Style::default().fg(Color::Yellow)))
    } else if app.editing.is_some() {
        Line::from(Span::styled(" Enter: done · Esc: cancel · from: to: subject: body: file: label: has:attachment before: after: \"phrase\" -word", dim()))
    } else {
        let hints: &[(&str, &str)] = match app.focus {
            Focus::Sidebar => &[("j/k", "move"), ("Enter", "show"), ("Tab", "list"), ("b", "hide"), ("?", "help"), ("q", "quit")],
            Focus::List => &[("j/k", "move"), ("Enter", "read"), ("/", "search"), ("s", "sort"), ("b", "sidebar"), ("?", "help"), ("q", "quit")],
            Focus::Reader => &[("j/k", "scroll"), ("J/K", "next/prev"), ("[ ]", "thread"), ("1-9", "open link"), ("w", "w3m"), ("a", "files"), ("o", "browser"), ("Esc", "back")],
        };
        let mut spans = vec![Span::raw(" ")];
        for (k, v) in hints {
            spans.push(Span::styled(k.to_string(), Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)));
            spans.push(Span::styled(format!(" {v}  "), dim()));
        }
        Line::from(spans)
    };
    f.render_widget(Paragraph::new(line), area);
}

fn draw_sidebar(f: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Focus::Sidebar;
    let w = area.width.saturating_sub(4) as usize;
    let mut items = Vec::new();
    let mut sel_line = 0;
    for (i, it) in app.sidebar.iter().enumerate() {
        if let Some(h) = it.heading {
            items.push(ListItem::new(Line::raw("")));
            items.push(ListItem::new(Line::styled(h.to_uppercase(), dim().add_modifier(Modifier::BOLD))));
        }
        if i == app.sidebar_sel {
            sel_line = items.len();
        }
        let n = count(it.count);
        let name = fit(&it.scope.name(), w.saturating_sub(n.len() + 1));
        let pad = w.saturating_sub(name.width() + n.len());
        let active = it.scope == app.scope;
        let style = if active { Style::default().fg(ACCENT).add_modifier(Modifier::BOLD) } else { Style::default() };
        items.push(ListItem::new(Line::from(vec![Span::styled(name, style), Span::raw(" ".repeat(pad)), Span::styled(n, dim())])));
    }
    let list = List::new(items)
        .block(panel("Mailbox".into(), focused))
        .highlight_style(if focused { Style::default().add_modifier(Modifier::REVERSED) } else { Style::default() });
    let mut state = ListState::default();
    state.select(Some(sel_line));
    f.render_stateful_widget(list, area, &mut state);
}

fn draw_list(f: &mut Frame, app: &mut App, area: Rect) {
    let focused = app.focus == Focus::List;
    let title = if app.search_error.is_some() {
        "Search error".to_string()
    } else if app.query.is_empty() {
        format!("{} messages", count(app.total))
    } else {
        format!("{} results", count(app.total))
    };
    let block = panel(format!("{title}{}", if app.oldest_first { " · oldest first" } else { "" }), focused);
    let inner = block.inner(area);
    f.render_widget(block, area);
    if let Some(e) = &app.search_error {
        f.render_widget(Paragraph::new(e.as_str()).style(Style::default().fg(Color::Red)).wrap(Wrap { trim: true }), inner);
        return;
    }
    if app.items.is_empty() {
        f.render_widget(Paragraph::new(if app.query.is_empty() { "No messages here." } else { "No messages match." }).style(dim()), inner);
        return;
    }
    let visible = (inner.height as usize / 2).max(1);
    if app.sel < app.list_offset {
        app.list_offset = app.sel;
    } else if app.sel >= app.list_offset + visible {
        app.list_offset = app.sel + 1 - visible;
    }
    let w = inner.width as usize;
    let mut lines: Vec<Line> = Vec::new();
    for (i, m) in app.items.iter().enumerate().skip(app.list_offset).take(visible) {
        let selected = i == app.sel;
        let date = list_date(m.date);
        let mut badges = String::new();
        if m.attachments > 0 {
            badges.push_str(" @");
        }
        if m.thread_size > 1 {
            badges.push_str(&format!(" ({})", m.thread_size));
        }
        let sender = if m.from_name.is_empty() { &m.from_addr } else { &m.from_name };
        let left_w = w.saturating_sub(date.width() + badges.width() + 2);
        let sender = fit(if sender.is_empty() { "(no sender)" } else { sender }, left_w);
        let pad = w.saturating_sub(sender.width() + badges.width() + date.width() + 1);
        let base = if selected && focused {
            Style::default().bg(Color::Indexed(24)).fg(Color::White)
        } else if selected {
            Style::default().bg(Color::Indexed(237))
        } else {
            Style::default()
        };
        let mut l1 = vec![Span::styled(if selected { "▌" } else { " " }.to_string(), base.fg(ACCENT))];
        l1.extend(highlight(&sender, base.add_modifier(Modifier::BOLD), &app.terms));
        l1.push(Span::styled(badges.clone(), base.fg(if selected && focused { Color::White } else { Color::DarkGray })));
        l1.push(Span::styled(" ".repeat(pad), base));
        l1.push(Span::styled(date, base.fg(if selected && focused { Color::White } else { Color::DarkGray })));
        lines.push(Line::from(l1));

        let subject = if m.subject.is_empty() { "(no subject)" } else { &m.subject };
        let subject = fit(subject, w.saturating_sub(1));
        let rest = w.saturating_sub(subject.width() + 1);
        let snippet = if rest > 6 { format!(" — {}", fit(&m.snippet, rest.saturating_sub(3))) } else { String::new() };
        let mut l2 = vec![Span::styled(if selected { "▌" } else { " " }.to_string(), base.fg(ACCENT))];
        l2.extend(highlight(&subject, base, &app.terms));
        l2.extend(highlight(&snippet, base.fg(if selected && focused { Color::Gray } else { Color::DarkGray }), &app.terms));
        let used: usize = l2.iter().map(|s| s.content.width()).sum();
        l2.push(Span::styled(" ".repeat(w.saturating_sub(used)), base));
        lines.push(Line::from(l2));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_reader(f: &mut Frame, app: &mut App, area: Rect) {
    let focused = app.focus == Focus::Reader;
    let block = panel("Message".into(), focused);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let width = inner.width.saturating_sub(2) as usize;
    if app.reader_width != width {
        app.reader_width = width;
        app.rerender();
    }
    app.reader_height = inner.height;
    let terms = app.terms.clone();
    let Some(r) = app.reader.as_ref() else {
        let msg = vec![
            Line::raw(""),
            Line::styled(format!("  {}", app.info.name), Style::default().add_modifier(Modifier::BOLD)),
            Line::styled(format!("  {} messages", count(app.info.total)), dim()),
            Line::raw(""),
            Line::styled("  Enter opens a message · / searches · ? shows all keys", dim()),
        ];
        f.render_widget(Paragraph::new(msg), inner);
        return;
    };
    let v = &r.view;
    let label = |k: &str| Span::styled(format!("{k:>8} "), dim());
    let mut lines: Vec<Line> = Vec::new();
    let subject = if v.subject.is_empty() { "(no subject)".to_string() } else { v.subject.clone() };
    let mut subj = vec![Span::raw(" ")];
    subj.extend(highlight(&subject, Style::default().add_modifier(Modifier::BOLD).fg(Color::White), &terms));
    lines.push(Line::from(subj));
    lines.push(Line::raw(""));
    let hw = width.saturating_sub(9);
    lines.push(Line::from(vec![label("From"), Span::styled(fit(&people(&v.from), hw), Style::default().fg(ACCENT))]));
    if !v.to.is_empty() {
        lines.push(Line::from(vec![label("To"), Span::raw(fit(&people(&v.to), hw))]));
    }
    if !v.cc.is_empty() {
        lines.push(Line::from(vec![label("Cc"), Span::raw(fit(&people(&v.cc), hw))]));
    }
    lines.push(Line::from(vec![label("Date"), Span::raw(full_date(v.date))]));
    if !v.labels.is_empty() {
        lines.push(Line::from(vec![label("Labels"), Span::styled(fit(&v.labels.join(" · "), hw), Style::default().fg(Color::Magenta))]));
    }
    if !v.attachments.is_empty() {
        let names = v.attachments.iter().map(|a| a.name.clone()).collect::<Vec<_>>().join(", ");
        lines.push(Line::from(vec![label("Files"), Span::raw(fit(&format!("{names}  (a)"), hw))]));
    }
    if r.thread.len() > 1 {
        let pos = r.thread.iter().position(|t| t.id == r.id).map(|i| i + 1).unwrap_or(1);
        lines.push(Line::from(vec![label("Thread"), Span::raw(format!("message {pos} of {}  ([ and ] to move)", r.thread.len()))]));
    }
    if v.html.is_some() && v.has_remote {
        lines.push(Line::from(vec![label(""), Span::styled("remote images not shown · o opens in browser (blocked), O allows them", dim())]));
    }
    if !r.links.is_empty() {
        lines.push(Line::from(vec![label(""), Span::styled(format!("{} links · type a link's number to open it · L lists them", r.links.len()), dim())]));
    }
    lines.push(Line::styled("─".repeat(inner.width as usize), dim()));
    for l in &r.lines {
        let mut spans = vec![Span::raw(" ")];
        spans.extend(l.spans.iter().cloned());
        lines.push(Line::from(spans));
    }
    if r.lines.is_empty() {
        lines.push(Line::styled(" (no text)", dim()));
    }
    f.render_widget(Paragraph::new(lines).scroll((r.scroll, 0)), inner);
}

fn centered(area: Rect, pct_x: u16, pct_y: u16) -> Rect {
    let w = area.width * pct_x / 100;
    let h = area.height * pct_y / 100;
    Rect { x: area.x + (area.width - w) / 2, y: area.y + (area.height - h) / 2, width: w, height: h }
}

fn draw_help(f: &mut Frame, area: Rect) {
    let rows: &[(&str, &str)] = &[
        ("", "Moving around"),
        ("j / k  ↑ / ↓", "next / previous message (or scroll the message)"),
        ("Enter  l", "read the selected message"),
        ("Esc  h", "back to the list"),
        ("J / K", "next / previous message while reading"),
        ("[  ]", "previous / next message in the thread"),
        ("Space  PgDn", "page down in the message"),
        ("g / G", "top / bottom"),
        ("Tab", "cycle sidebar → list → message"),
        ("b", "show or hide the folders & labels sidebar"),
        ("", "Searching"),
        ("/", "search (results update as you type)"),
        ("", "words  \"phrase\"  -exclude  from: to: subject: body: file:"),
        ("", "label:Work  has:attachment  after:2020  before:2021-06-30"),
        ("Esc", "clear the search"),
        ("s", "newest / oldest first"),
        ("", "Messages"),
        ("1 2 3 …", "open link [n] in the browser (Enter after the digits if needed)"),
        ("L", "list links and pick one"),
        ("w", "read the HTML in w3m (q returns; $MBOX_TUI_HTML_VIEWER overrides)"),
        ("a", "attachments: Enter opens, s saves to Downloads"),
        ("o / O", "open the HTML in the browser (remote images blocked / allowed)"),
        ("v", "view the raw source"),
        ("e", "save the message as .eml to Downloads"),
        ("q", "quit"),
    ];
    let lines: Vec<Line> = rows
        .iter()
        .map(|(k, v)| {
            if k.is_empty() && !v.starts_with(' ') && !v.contains(':') && !v.contains('"') {
                Line::styled(format!(" {v}"), Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
            } else {
                Line::from(vec![Span::styled(format!("  {k:<14}"), Style::default().add_modifier(Modifier::BOLD)), Span::raw(v.to_string())])
            }
        })
        .collect();
    let r = centered(area, 70, 85);
    f.render_widget(Clear, r);
    f.render_widget(Paragraph::new(lines).block(panel("Keys — any key to close".into(), true)), r);
}

fn draw_links(f: &mut Frame, app: &App, area: Rect, sel: usize) {
    let Some(r) = app.reader.as_ref() else { return };
    let w = (area.width * 80 / 100).saturating_sub(8) as usize;
    let items: Vec<ListItem> = r.links.iter().enumerate().map(|(i, l)| ListItem::new(format!("[{}] {}", i + 1, fit(l, w)))).collect();
    let rect = centered(area, 80, 60);
    f.render_widget(Clear, rect);
    let list = List::new(items).block(panel("Links — Enter opens in browser".into(), true)).highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    let mut st = ListState::default();
    st.select(Some(sel));
    f.render_stateful_widget(list, rect, &mut st);
}

fn draw_attachments(f: &mut Frame, app: &App, area: Rect, sel: usize) {
    let Some(r) = app.reader.as_ref() else { return };
    let items: Vec<ListItem> = r
        .view
        .attachments
        .iter()
        .map(|a| {
            let size = if a.size >= 1 << 20 { format!("{:.1} MB", a.size as f64 / 1048576.0) } else { format!("{} KB", a.size.div_ceil(1024)) };
            ListItem::new(Line::from(vec![Span::raw(a.name.clone()), Span::styled(format!("  {size}  {}", a.mime), dim())]))
        })
        .collect();
    let rect = centered(area, 70, 50);
    f.render_widget(Clear, rect);
    let list = List::new(items).block(panel("Attachments — Enter opens · s saves to Downloads".into(), true)).highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    let mut st = ListState::default();
    st.select(Some(sel));
    f.render_stateful_widget(list, rect, &mut st);
}
