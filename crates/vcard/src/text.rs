// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Text values: cleaning, escaping, splitting, and the 2.1 encodings (quoted-printable, base64;
//! a `CHARSET` is read by `mailcraft-charset`, as mail is).

/// A one-line field: line breaks and other control characters become spaces, and the ends are
/// trimmed.
pub(crate) fn single(s: &str) -> String {
    let spaced: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    spaced.trim().to_string()
}

/// Text of several lines: `\r\n` and `\r` become `\n`; other control characters except tab are
/// dropped.
pub(crate) fn multi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut after_cr = false;
    for c in s.chars() {
        let cr = c == '\r';
        match c {
            '\n' if after_cr => {}
            '\r' | '\n' => out.push('\n'),
            '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
        after_cr = cr;
    }
    out
}

/// A value ready to write: `\`, `;`, `,` and line breaks escaped.
pub(crate) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len().saturating_add(8));
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

/// Undo [`escape`]: `\n` and `\N` are line breaks, `\\`, `\;`, `\,` (and the `\:` some writers
/// add) their second character; any other backslash is kept. An `\r` right before a `\n` is how some
/// servers write a Windows line break: one break, the two together (#3439). One by itself stays, as a
/// path (`C:\reports`) written without escapes has it.
pub(crate) fn unescape(s: &str) -> String {
    if !s.contains('\\') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            // (The break after it is the line's.)
            Some('r') if matches!(chars.as_str().get(..2), Some("\\n" | "\\N")) => {}
            Some(x @ ('\\' | ';' | ',' | ':')) => out.push(x),
            Some(x) => {
                out.push('\\');
                out.push(x);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The first `max` pieces of `s`, split on its unescaped `separator`s; the pieces are still
/// escaped.
pub(crate) fn split(s: &str, separator: char, max: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut escaped) = (0usize, false);
    for (i, c) in s.char_indices() {
        if out.len() >= max {
            return out;
        }
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == separator {
            out.push(s.get(start..i).unwrap_or(""));
            start = i.saturating_add(c.len_utf8());
        }
    }
    if out.len() < max {
        out.push(s.get(start..).unwrap_or(""));
    }
    out
}

/// One component of a structured value (a name part, a street) as one line of text. vCard 3.0 and
/// 4.0 let a component list several values with commas, which are joined with `joiner`; in 2.1
/// (`v21`) a comma is just a comma.
pub(crate) fn component(piece: &str, joiner: &str, v21: bool) -> String {
    let values = if v21 { vec![piece] } else { split(piece, ',', 32) };
    match values.as_slice() {
        [one] => single(&unescape(one)),
        many => many.iter().map(|v| single(&unescape(v))).filter(|v| !v.is_empty()).collect::<Vec<_>>().join(joiner),
    }
}

/// A street, which may be of several lines: else as [`component`].
pub(crate) fn street(piece: &str, joiner: &str, v21: bool) -> String {
    let line = |v: &str| multi(&unescape(v)).trim().to_string();
    let values = if v21 { vec![piece] } else { split(piece, ',', 32) };
    values.into_iter().map(line).filter(|v| !v.is_empty()).collect::<Vec<_>>().join(joiner)
}

/// The bytes of a quoted-printable value (`=C3=A9`); soft line breaks are already gone, and a `=`
/// that isn't followed by two hex digits is kept.
pub(crate) fn quoted_printable(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let hex = |at: usize| bytes.get(at).and_then(|b| char::from(*b).to_digit(16)).and_then(|d| u8::try_from(d).ok());
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while let Some(&b) = bytes.get(i) {
        if b == b'='
            && let (Some(high), Some(low)) = (hex(i.saturating_add(1)), hex(i.saturating_add(2)))
        {
            out.push(high.saturating_mul(16).saturating_add(low));
            i = i.saturating_add(3);
        } else {
            out.push(b);
            i = i.saturating_add(1);
        }
    }
    out
}

/// The bytes of a base64 value, white space and padding or not; empty for junk.
pub(crate) fn base64_bytes(s: &str) -> Vec<u8> {
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    mailcraft_charset::base64::STANDARD_NO_PAD.decode(compact.trim_end_matches('=')).unwrap_or_default()
}
