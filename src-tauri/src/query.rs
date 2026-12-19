// SPDX-License-Identifier: GPL-3.0-or-later

//! Search box syntax → SQLite FTS5 expression + SQL filters.
//!
//! Supported:
//!   words             every word must appear (prefix match: `inv` finds `invoice`)
//!   "exact phrase"    phrase match
//!   -word             exclude messages containing the word
//!   from:  to:  subject:  body:  file: (attachment name)
//!   label:Name        Gmail label / folder
//!   has:attachment
//!   before:2021-06-30  after:2020  (YYYY, YYYY-MM or YYYY-MM-DD)

#[derive(Debug, Default, PartialEq)]
pub struct Parsed {
    /// FTS5 MATCH expression for required terms (None = no text terms).
    pub fts: Option<String>,
    /// FTS5 MATCH expressions whose matches are excluded.
    pub exclude: Vec<String>,
    pub has_attachment: bool,
    pub labels: Vec<String>,
    pub before: Option<i64>,
    pub after: Option<i64>,
    /// Plain terms, for highlighting in the UI.
    pub terms: Vec<String>,
}

fn column_for(key: &str) -> Option<&'static str> {
    Some(match key {
        "from" | "sender" => "sender",
        "to" | "cc" | "recipient" => "recipients",
        "subject" | "title" => "subject",
        "body" | "text" => "body",
        "file" | "filename" | "attachment" => "attachments",
        _ => return None,
    })
}

/// Quote a user string as an FTS5 string literal.
fn fts_string(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// Does the text contain anything the tokenizer would keep?
fn has_token_chars(s: &str) -> bool {
    s.chars().any(|c| c.is_alphanumeric())
}

/// Split the input into tokens, keeping quoted phrases (with an optional
/// `-` / `key:` prefix) together.
fn tokenize(input: &str) -> Vec<String> {
    // An unbalanced quote would swallow the rest of the line; ignore quotes then.
    let stripped;
    let input = if input.matches('"').count() % 2 == 1 {
        stripped = input.replace('"', "");
        stripped.as_str()
    } else {
        input
    };
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    for c in input.chars() {
        match c {
            '"' => {
                in_quote = !in_quote;
                cur.push(c);
            }
            c if c.is_whitespace() && !in_quote => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Parse YYYY, YYYY-MM or YYYY-MM-DD. Returns (start, end) timestamps (UTC) of the period.
pub fn parse_date(s: &str) -> Option<(i64, i64)> {
    let parts: Vec<&str> = s.split(['-', '/', '.']).collect();
    let y: i64 = parts.first()?.parse().ok()?;
    if !(1970..=2200).contains(&y) {
        return None;
    }
    let num = |i: usize| -> Option<i64> {
        match parts.get(i) {
            None => Some(0),
            Some(p) => p.parse().ok(),
        }
    };
    let (m, d) = (num(1)?, num(2)?);
    if parts.len() > 3 {
        return None;
    }
    let day = 86_400;
    match (m, d) {
        (0, _) => Some((days_from_civil(y, 1, 1) * day, days_from_civil(y + 1, 1, 1) * day)),
        (1..=12, 0) => {
            let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
            Some((days_from_civil(y, m, 1) * day, days_from_civil(ny, nm, 1) * day))
        }
        (1..=12, 1..=31) => {
            let start = days_from_civil(y, m, d) * day;
            Some((start, start + day))
        }
        _ => None,
    }
}

pub fn parse(input: &str) -> Parsed {
    let mut p = Parsed::default();
    let mut required: Vec<String> = Vec::new();

    for raw in tokenize(input) {
        let (negate, tok) = match raw.strip_prefix('-') {
            Some(rest) if !rest.is_empty() => (true, rest.to_string()),
            _ => (false, raw.clone()),
        };

        // key:value (but not inside a quoted phrase, and not URLs like http://)
        let (key, value) = match tok.split_once(':') {
            Some((k, v)) if !k.starts_with('"') && !v.starts_with("//") && !k.is_empty() => (Some(k.to_ascii_lowercase()), v.to_string()),
            _ => (None, tok.clone()),
        };

        let quoted = value.len() >= 2 && value.starts_with('"') && value.ends_with('"');
        let text = value.trim_matches('"').to_string();

        match key.as_deref() {
            Some("has") if text.eq_ignore_ascii_case("attachment") || text.eq_ignore_ascii_case("attachments") => {
                p.has_attachment = true;
                continue;
            }
            Some("label") | Some("in") | Some("folder") => {
                if !text.is_empty() {
                    p.labels.push(text);
                }
                continue;
            }
            Some("before") => {
                if let Some((start, _)) = parse_date(&text) {
                    p.before = Some(start);
                    continue;
                }
            }
            Some("after") | Some("since") => {
                // Inclusive: after:2020 means from 1 Jan 2020 on.
                if let Some((start, _)) = parse_date(&text) {
                    p.after = Some(start);
                    continue;
                }
            }
            _ => {}
        }

        let column = key.as_deref().and_then(column_for);
        // An unknown key ("re:", "note:") is just part of the text.
        let text = if key.is_some() && column.is_none() { tok.trim_matches('"').to_string() } else { text };
        if !has_token_chars(&text) {
            continue;
        }
        let mut expr = fts_string(&text);
        if !quoted {
            expr.push('*');
        }
        if let Some(col) = column {
            expr = format!("{col} : {expr}");
        }
        if negate {
            p.exclude.push(expr);
        } else {
            if column.is_none() || column == Some("subject") || column == Some("body") {
                p.terms.push(text.clone());
            }
            required.push(expr);
        }
    }

    if !required.is_empty() {
        p.fts = Some(required.join(" AND "));
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_are_prefix_terms() {
        let p = parse("invoice march");
        assert_eq!(p.fts.as_deref(), Some("\"invoice\"* AND \"march\"*"));
        assert_eq!(p.terms, vec!["invoice", "march"]);
    }

    #[test]
    fn phrases_columns_and_negation() {
        let p = parse("\"annual report\" from:alice@example.com -draft subject:q3");
        assert_eq!(
            p.fts.as_deref(),
            Some("\"annual report\" AND sender : \"alice@example.com\"* AND subject : \"q3\"*")
        );
        assert_eq!(p.exclude, vec!["\"draft\"*"]);
    }

    #[test]
    fn filters() {
        let p = parse("has:attachment label:Work before:2021-02 after:2020");
        assert!(p.has_attachment);
        assert_eq!(p.labels, vec!["Work"]);
        assert_eq!(p.before, Some(1_612_137_600)); // 2021-02-01
        assert_eq!(p.after, Some(1_577_836_800)); // 2020-01-01
        assert_eq!(p.fts, None);
    }

    #[test]
    fn quotes_inside_terms_are_escaped_and_junk_ignored() {
        let p = parse("a\"b -- ? http://x.org");
        assert_eq!(p.fts.as_deref(), Some("\"ab\"* AND \"http://x.org\"*"));
    }

    #[test]
    fn unknown_keys_stay_text() {
        let p = parse("re:meeting");
        assert_eq!(p.fts.as_deref(), Some("\"re:meeting\"*"));
    }

    #[test]
    fn dates() {
        assert_eq!(parse_date("1970-01-02"), Some((86_400, 172_800)));
        assert_eq!(parse_date("2024-12").map(|d| d.1), Some(1_735_689_600));
        assert_eq!(parse_date("nope"), None);
    }
}
