// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Content lines (RFC 5545 §3.1–3.2): unfolding on the way in, folding on the way out, and the
//! `NAME;PARAM=value;PARAM="quoted":value` shape in between.

/// Longest logical line kept, in bytes; the rest of a longer line is dropped.
pub(crate) const MAX_LINE: usize = 1 << 20;
/// Most parameters read from one line, and most values of one parameter.
const MAX_PARAMS: usize = 64;
/// Octets per physical line when writing.
const FOLD_AT: usize = 75;

/// The longest prefix of `s` of at most `max` bytes that ends on a char boundary.
pub(crate) fn prefix(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s.get(..end).unwrap_or("")
}

/// The logical (unfolded) lines of a text. Lines end at CRLF, LF or CR; a line that starts with a
/// space or a tab continues the one before.
pub(crate) struct Lines<'a> {
    rest: &'a str,
}

impl<'a> Lines<'a> {
    pub(crate) fn new(text: &'a str) -> Lines<'a> {
        Lines { rest: text.strip_prefix('\u{feff}').unwrap_or(text) }
    }

    /// The next physical line, without its line break.
    fn physical(&mut self) -> Option<&'a str> {
        if self.rest.is_empty() {
            return None;
        }
        let bytes = self.rest.as_bytes();
        let end = bytes.iter().position(|b| matches!(b, b'\r' | b'\n')).unwrap_or(bytes.len());
        let skip = match (bytes.get(end), bytes.get(end.saturating_add(1))) {
            (Some(b'\r'), Some(b'\n')) => 2,
            (Some(_), _) => 1,
            (None, _) => 0,
        };
        let line = self.rest.get(..end).unwrap_or("");
        self.rest = self.rest.get(end.saturating_add(skip)..).unwrap_or("");
        Some(line)
    }
}

impl Iterator for Lines<'_> {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        let mut line = String::new();
        push_capped(&mut line, self.physical()?);
        while self.rest.starts_with([' ', '\t']) {
            let Some(more) = self.physical() else { break };
            push_capped(&mut line, more.get(1..).unwrap_or(""));
        }
        Some(line)
    }
}

fn push_capped(line: &mut String, more: &str) {
    line.push_str(prefix(more, MAX_LINE.saturating_sub(line.len())));
}

/// One property parameter: `CN="Ada Lovelace"`, `ROLE=OPT-PARTICIPANT`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Param {
    /// Upper-cased.
    pub name: String,
    pub values: Vec<String>,
}

/// One property: `ATTENDEE;CN=Ada:mailto:ada@example.org`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ContentLine {
    /// Upper-cased.
    pub name: String,
    pub params: Vec<Param>,
    /// As written: still escaped.
    pub value: String,
}

impl ContentLine {
    /// Parse an unfolded line; `None` for a line without a name or without a `:`.
    pub(crate) fn parse(line: &str) -> Option<ContentLine> {
        // Every delimiter is ASCII, so the byte positions found here are char boundaries.
        let bytes = line.as_bytes();
        let stop = |from: usize, at: &[u8]| {
            bytes.get(from..).and_then(|b| b.iter().position(|c| at.contains(c))).map_or(bytes.len(), |i| from.saturating_add(i))
        };
        let mut pos = stop(0, b";:");
        let name = line.get(..pos)?.trim();
        if name.is_empty() {
            return None;
        }
        let mut params = Vec::new();
        while bytes.get(pos) == Some(&b';') {
            let start = pos.saturating_add(1);
            pos = stop(start, b"=;:");
            let param = line.get(start..pos)?.trim().to_ascii_uppercase();
            let mut values = Vec::new();
            while matches!(bytes.get(pos), Some(b'=' | b',')) {
                let from = pos.saturating_add(1);
                let value = if bytes.get(from) == Some(&b'"') {
                    let open = from.saturating_add(1);
                    let close = stop(open, b"\"");
                    // A quote that never closes: the line has no value.
                    bytes.get(close)?;
                    pos = stop(close, b",;:");
                    line.get(open..close)?
                } else {
                    pos = stop(from, b",;:");
                    line.get(from..pos)?
                };
                if values.len() < MAX_PARAMS {
                    values.push(caret_decode(value));
                }
            }
            if !param.is_empty() && params.len() < MAX_PARAMS {
                params.push(Param { name: param, values });
            }
        }
        if bytes.get(pos) != Some(&b':') {
            return None;
        }
        Some(ContentLine { name: name.to_ascii_uppercase(), params, value: line.get(pos.saturating_add(1)..)?.to_string() })
    }

    /// The first value of the parameter `name` (upper case).
    pub(crate) fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|p| p.name == name).and_then(|p| p.values.first()).map(String::as_str)
    }
}

/// Undo RFC 6868: `^n` is a line break, `^'` a double quote, `^^` a caret.
fn caret_decode(s: &str) -> String {
    if !s.contains('^') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        let decoded = match (c, chars.peek()) {
            ('^', Some('n')) => Some('\n'),
            ('^', Some('\'')) => Some('"'),
            ('^', Some('^')) => Some('^'),
            _ => None,
        };
        match decoded {
            Some(d) => {
                out.push(d);
                chars.next();
            }
            None => out.push(c),
        }
    }
    out
}

/// A parameter value ready to write: RFC 6868 escapes for what a parameter can't hold, other
/// control characters dropped, and quotes around it when it needs them.
pub(crate) fn param_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len().saturating_add(2));
    for c in s.chars() {
        match c {
            '^' => out.push_str("^^"),
            '"' => out.push_str("^'"),
            '\n' => out.push_str("^n"),
            '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    if out.contains([';', ':', ',']) || out.starts_with(' ') || out.ends_with(' ') { format!("\"{out}\"") } else { out }
}

/// Append `line` to `out` with CRLF, folded so no physical line is longer than 75 octets and no
/// character is split.
pub(crate) fn fold(out: &mut String, line: &str) {
    let mut rest = line;
    let mut room = FOLD_AT;
    while rest.len() > room {
        let head = prefix(rest, room);
        if head.is_empty() {
            break;
        }
        out.push_str(head);
        out.push_str("\r\n ");
        rest = rest.get(head.len()..).unwrap_or("");
        // The leading space counts.
        room = FOLD_AT - 1;
    }
    out.push_str(rest);
    out.push_str("\r\n");
}
