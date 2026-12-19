// SPDX-License-Identifier: GPL-3.0-or-later

//! Streaming mbox splitter.
//!
//! Reads an mbox file one line at a time and yields each message's bytes together with
//! its byte offset in the file, so a message can later be re-read with a single seek.
//! Handles the common variants: mboxo / mboxrd (`>From ` quoting), Gmail Takeout, Apple
//! Mail and Thunderbird exports, CRLF line endings.

use std::io::{self, BufRead};

/// One message inside an mbox file. `offset` and `len` cover the message itself
/// (headers + body), without the `From ` separator line.
#[derive(Debug, Clone)]
pub struct RawMessage {
    pub offset: u64,
    pub len: u64,
    pub bytes: Vec<u8>,
}

/// Is this line a `From ` separator? Requires the classic shape
/// `From <sender> <asctime date>`, i.e. a time of day somewhere on the line, so that a
/// body line that merely begins with "From " is not taken for a separator.
pub fn is_from_line(line: &[u8]) -> bool {
    if !line.starts_with(b"From ") || line.len() > 400 {
        return false;
    }
    let rest = &line[5..];
    // A time like 12:34 (or 1:02) anywhere after the sender.
    rest.windows(5).any(|w| {
        w[0].is_ascii_digit() && w[1].is_ascii_digit() && w[2] == b':' && w[3].is_ascii_digit() && w[4].is_ascii_digit()
    }) || rest.windows(4).any(|w| w[0] == b' ' && w[1].is_ascii_digit() && w[2] == b':' && w[3].is_ascii_digit())
}

/// Undo mboxrd / mboxo quoting: a line `>From ` (any number of `>`) loses one `>`.
pub fn unescape(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        let quotes = line.iter().take_while(|b| **b == b'>').count();
        if quotes > 0 && line[quotes..].starts_with(b"From ") {
            out.extend_from_slice(&line[1..]);
        } else {
            out.extend_from_slice(line);
        }
    }
    out
}

/// Iterator over the messages of an mbox stream.
pub struct MboxReader<R: BufRead> {
    reader: R,
    pos: u64,
    line: Vec<u8>,
    /// Offset of the message currently being collected (after its From line).
    current: Option<(u64, Vec<u8>)>,
    prev_blank: bool,
    done: bool,
    started: bool,
}

impl<R: BufRead> MboxReader<R> {
    pub fn new(reader: R) -> Self {
        Self { reader, pos: 0, line: Vec::with_capacity(256), current: None, prev_blank: true, done: false, started: false }
    }

    /// Bytes consumed so far (for progress reporting).
    pub fn position(&self) -> u64 {
        self.pos
    }

    fn finish(mut start: u64, mut bytes: Vec<u8>) -> RawMessage {
        // Drop the blank separator line that precedes the next From line.
        if bytes.ends_with(b"\r\n\r\n") {
            bytes.truncate(bytes.len() - 2);
        } else if bytes.ends_with(b"\n\n") {
            bytes.truncate(bytes.len() - 1);
        }
        // Tolerate leading blank lines between the From line and the headers.
        let lead = bytes.iter().take_while(|b| **b == b'\n' || **b == b'\r').count();
        if lead > 0 {
            bytes.drain(..lead);
            start += lead as u64;
        }
        RawMessage { offset: start, len: bytes.len() as u64, bytes }
    }
}

impl<R: BufRead> Iterator for MboxReader<R> {
    type Item = io::Result<RawMessage>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        loop {
            self.line.clear();
            let n = match self.reader.read_until(b'\n', &mut self.line) {
                Ok(n) => n,
                Err(e) => {
                    self.done = true;
                    return Some(Err(e));
                }
            };
            if n == 0 {
                self.done = true;
                return self.current.take().map(|(s, b)| Ok(Self::finish(s, b)));
            }
            let line_start = self.pos;
            self.pos += n as u64;

            let separator = is_from_line(&self.line) && (self.prev_blank || !self.started);
            let blank = self.line == b"\n" || self.line == b"\r\n";

            if separator {
                self.started = true;
                self.prev_blank = false;
                let previous = self.current.replace((line_start + n as u64, Vec::new()));
                if let Some((s, b)) = previous {
                    return Some(Ok(Self::finish(s, b)));
                }
                continue;
            }

            if !self.started {
                // Not an mbox separator yet: tolerate leading junk / blank lines, but if
                // the file starts straight with headers treat it as a single message.
                if blank {
                    continue;
                }
                self.started = true;
                self.current = Some((line_start, Vec::new()));
            }
            if let Some((_, buf)) = self.current.as_mut() {
                buf.extend_from_slice(&self.line);
            }
            self.prev_blank = blank;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(input: &str) -> Vec<String> {
        MboxReader::new(input.as_bytes())
            .map(|m| String::from_utf8(m.unwrap().bytes).unwrap())
            .collect()
    }

    #[test]
    fn splits_messages_and_records_offsets() {
        let input = "From a@x Sat Jan  3 01:05:34 1996\nSubject: one\n\nHello\n\nFrom b@x Sat Jan  3 01:06:10 1996\nSubject: two\n\nHi\n";
        let msgs: Vec<_> = MboxReader::new(input.as_bytes()).map(|m| m.unwrap()).collect();
        assert_eq!(msgs.len(), 2);
        assert_eq!(String::from_utf8_lossy(&msgs[0].bytes), "Subject: one\n\nHello\n");
        assert_eq!(String::from_utf8_lossy(&msgs[1].bytes), "Subject: two\n\nHi\n");
        let o = msgs[1].offset as usize;
        assert_eq!(&input[o..o + msgs[1].len as usize], "Subject: two\n\nHi\n");
    }

    #[test]
    fn body_line_starting_with_from_is_not_a_separator() {
        let input = "From a@x Sat Jan  3 01:05:34 1996\nSubject: one\n\nFrom my point of view, this is fine.\n\nFrom here on\n";
        assert_eq!(split(input).len(), 1);
    }

    #[test]
    fn gmail_takeout_from_lines() {
        let input = "From 1790123456789012345@xxx Wed Feb 01 12:00:00 +0000 2023\r\nX-Gmail-Labels: Inbox,Important\r\nSubject: a\r\n\r\nbody\r\n\r\nFrom 1790123456789012346@xxx Thu Feb 02 08:30:00 +0000 2023\r\nSubject: b\r\n\r\nbody2\r\n";
        let m = split(input);
        assert_eq!(m.len(), 2);
        assert!(m[0].ends_with("body\r\n"));
    }

    #[test]
    fn single_eml_without_from_line() {
        let m = split("Subject: lone\n\nbody\n");
        assert_eq!(m, vec!["Subject: lone\n\nbody\n".to_string()]);
    }

    #[test]
    fn unescapes_mboxrd_quoting() {
        let out = unescape(b"a\n>From here\n>>From there\n> From not\n");
        assert_eq!(String::from_utf8(out).unwrap(), "a\nFrom here\n>From there\n> From not\n");
    }
}
