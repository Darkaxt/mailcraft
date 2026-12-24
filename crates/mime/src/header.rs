// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Header fields: reading them (unfolding, parameters) and writing them (folding).

use crate::{AUTH_AS, DIRECTIONALITY, MAX_AUTH_AS};

use crate::charset;
use crate::words::decode_words;

/// Most header fields kept from one header block; the rest are read past.
const MAX_FIELDS: usize = 2000;

/// Longest header value kept, in bytes; continuation lines past it are dropped.
const MAX_VALUE: usize = 256 * 1024;

/// Most header bytes kept from one header block in all (names and values together).
const MAX_BLOCK: usize = 4 * 1024 * 1024;

/// Longest value of an [`AUTH_AS`] or [`DIRECTIONALITY`] field kept, in bytes.
const AUTH_AS_BYTES: usize = 64;

/// Most parameters read from one `Content-Type` or `Content-Disposition`.
const MAX_PARAMS: usize = 64;

/// Where a written header line is folded, when there is white space to fold at.
const FOLD_AT: usize = 78;

/// A header field: its name as written, and its value unfolded and trimmed (encoded-words not decoded).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Field {
    pub name: String,
    pub value: String,
}

/// The header fields of a message or of one MIME part, in order, and whether any were left out
/// or cut short past the caps of [`split`] (#566: what they said can't be told).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Headers(pub Vec<Field>, pub bool);

impl Headers {
    /// The value of the first field called `name` (any letter case).
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|f| f.name.eq_ignore_ascii_case(name)).map(|f| f.value.as_str())
    }
}

/// The line that starts at `pos`, without its line break, and where the next one starts.
pub(crate) fn line_at(bytes: &[u8], pos: usize) -> (&[u8], usize) {
    let rest = bytes.get(pos..).unwrap_or_default();
    let (line, next) = match rest.iter().position(|b| *b == b'\n') {
        Some(i) => (rest.get(..i).unwrap_or_default(), pos + i + 1),
        None => (rest, bytes.len()),
    };
    (line.strip_suffix(b"\r").unwrap_or(line), next)
}

/// Split a message (or a MIME part) into its header fields and its body.
///
/// Takes CRLF or bare LF line ends. Folded lines are joined. The header block ends at the first
/// empty line, or at the first line that can't be a header field (some senders forget the empty
/// line). At the `top` of a message a leading mbox `From ` line is skipped.
pub(crate) fn split(bytes: &[u8], top: bool) -> (Headers, &[u8]) {
    fn push(fields: &mut Vec<Field>, kept: &mut usize, stamps: &mut [usize; 2], cut: &mut bool, current: Option<(String, Vec<u8>)>) {
        let Some((name, value)) = current else { return };
        // Exchange's own stamps get room past both caps, so that a sender's padding can't push
        // them out, at most `MAX_AUTH_AS` of each; each is cut short, with a mark so that it is
        // never cut down to `Internal` or `Incoming`.
        let stamp = [AUTH_AS, DIRECTIONALITY].iter().position(|stamp| name.eq_ignore_ascii_case(stamp));
        if let Some(count) = stamp.and_then(|i| stamps.get_mut(i)) {
            if *count < MAX_AUTH_AS {
                *count += 1;
                let value = value.trim_ascii();
                let mut text = charset::guess(value.get(..AUTH_AS_BYTES).unwrap_or(value));
                if value.len() > AUTH_AS_BYTES {
                    text.push('…');
                }
                fields.push(Field { name, value: text });
            } else {
                *cut = true;
            }
            return;
        }
        if fields.len() < MAX_FIELDS && *kept + name.len() + value.len() <= MAX_BLOCK {
            *kept += name.len() + value.len();
            fields.push(Field { name, value: charset::guess(value.trim_ascii()) });
        } else {
            *cut = true;
        }
    }
    let mut fields = Vec::new();
    let mut cut = false;
    let mut kept = 0usize;
    let mut stamps = [0usize; 2];
    let mut current: Option<(String, Vec<u8>)> = None;
    let mut pos = 0;
    let mut first = true;
    let body = loop {
        if pos >= bytes.len() {
            break bytes.len();
        }
        let (line, next) = line_at(bytes, pos);
        if line.is_empty() {
            break next;
        }
        if matches!(line.first(), Some(b' ' | b'\t')) {
            match &mut current {
                Some((_, value)) => {
                    if value.len() + line.len() <= MAX_VALUE {
                        value.extend_from_slice(line);
                    } else {
                        cut = true;
                    }
                }
                // A continuation of nothing: this is not a header block.
                None => break pos,
            }
        } else if let Some((name, value)) = field(line) {
            push(&mut fields, &mut kept, &mut stamps, &mut cut, current.take());
            cut |= value.len() > MAX_VALUE;
            current = Some((name, value.get(..MAX_VALUE).unwrap_or(value).to_vec()));
        } else if !(top && first && (line.starts_with(b"From ") || line.starts_with(b">From "))) {
            break pos;
        }
        first = false;
        pos = next;
    };
    push(&mut fields, &mut kept, &mut stamps, &mut cut, current.take());
    (Headers(fields, cut), bytes.get(body..).unwrap_or_default())
}

/// A header line as a name and a raw value, when it is one.
fn field(line: &[u8]) -> Option<(String, &[u8])> {
    let colon = line.iter().position(|b| *b == b':')?;
    let name = line.get(..colon)?.trim_ascii_end();
    if !is_token(name) {
        return None;
    }
    Some((String::from_utf8_lossy(name).into_owned(), line.get(colon + 1..)?))
}

/// Whether bytes can be a header field name: printable ASCII without spaces or a colon.
pub(crate) fn is_token(name: &[u8]) -> bool {
    !name.is_empty() && name.iter().all(|b| (33..=126).contains(b) && *b != b':')
}

/// A structured header value: `text/plain; charset=utf-8`, `attachment; filename="a.txt"`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Params {
    /// The value before the first `;`, lower case.
    pub value: String,
    params: Vec<Param>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Param {
    name: String,
    value: String,
    /// Came in the RFC 2231 form (`name*=`), which says its own character set.
    extended: bool,
}

impl Params {
    /// A parameter as written (quotes removed).
    pub fn get(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|p| p.name == name).map(|p| p.value.as_str())
    }

    /// A parameter that holds text for people (a file name): RFC 2231 decoded, or RFC 2047
    /// encoded-words decoded, which many senders put there although they shouldn't.
    pub fn text(&self, name: &str) -> Option<String> {
        self.params.iter().find(|p| p.name == name).map(|p| if p.extended { p.value.clone() } else { decode_words(&p.value) })
    }
}

/// One `name=value` piece of a parameter list, before RFC 2231 pieces are put together.
struct Piece {
    name: String,
    /// The position of a continuation (`name*1`).
    index: Option<u32>,
    /// Percent-encoded (`name*=` or `name*1*=`).
    encoded: bool,
    value: String,
}

/// Parse a structured header value and its parameters, RFC 2231 forms included
/// (`filename*=utf-8''na%C3%AFve.txt`, and the continuations `filename*0=…; filename*1=…`).
pub(crate) fn parse_params(s: &str) -> Params {
    let (main, list) = s.split_once(';').unwrap_or((s, ""));
    let value = main.split(|c: char| c.is_whitespace() || c == '(').find(|t| !t.is_empty()).unwrap_or("").to_ascii_lowercase();

    let mut pieces: Vec<Piece> = Vec::new();
    let mut chars = list.chars().peekable();
    while pieces.len() < MAX_PARAMS {
        while chars.next_if(|c| c.is_whitespace() || *c == ';').is_some() {}
        if chars.peek().is_none() {
            break;
        }
        let mut name = String::new();
        while let Some(c) = chars.next_if(|c| *c != '=' && *c != ';') {
            name.push(c);
        }
        let mut value = String::new();
        if chars.next_if_eq(&'=').is_some() {
            while chars.next_if(|c| c.is_whitespace()).is_some() {}
            if chars.next_if_eq(&'"').is_some() {
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        // Only `\"` and `\\` are escapes; a lone backslash (a Windows path) stays.
                        '\\' => value.push(chars.next_if(|n| *n == '"' || *n == '\\').unwrap_or('\\')),
                        c => value.push(c),
                    }
                }
                // Anything between the closing quote and the next `;` is noise.
                while chars.next_if(|c| *c != ';').is_some() {}
            } else {
                while let Some(c) = chars.next_if(|c| *c != ';') {
                    value.push(c);
                }
                value.truncate(value.trim_end().len());
            }
        }
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        let mut parts = name.split('*');
        let base = parts.next().unwrap_or("").to_string();
        let piece = match (parts.next(), parts.next()) {
            (None, _) => Piece { name: base, index: None, encoded: false, value },
            (Some(""), _) => Piece { name: base, index: None, encoded: true, value },
            (Some(n), star) => match n.parse::<u32>() {
                Ok(index) => Piece { name: base, index: Some(index), encoded: star == Some(""), value },
                Err(_) => continue,
            },
        };
        pieces.push(piece);
    }

    let mut params: Vec<Param> = Vec::new();
    for piece in &pieces {
        if params.iter().any(|p| p.name == piece.name) {
            continue;
        }
        let mut extended: Vec<&Piece> = pieces.iter().filter(|p| p.name == piece.name && (p.encoded || p.index.is_some())).collect();
        if extended.is_empty() {
            params.push(Param { name: piece.name.clone(), value: piece.value.clone(), extended: false });
            continue;
        }
        // The RFC 2231 form wins over a plain parameter of the same name.
        extended.sort_by_key(|p| p.index.unwrap_or(0));
        let mut charset = String::new();
        let mut bytes = Vec::new();
        for (i, p) in extended.iter().enumerate() {
            if !p.encoded {
                charset::append(&mut bytes, p.value.as_bytes(), &charset);
                continue;
            }
            // The first piece starts with `charset'language'`.
            let mut text = p.value.as_str();
            if i == 0 {
                let mut it = text.splitn(3, '\'');
                if let (Some(cs), Some(_language), Some(rest)) = (it.next(), it.next(), it.next()) {
                    charset = cs.to_string();
                    text = rest;
                }
            }
            charset::append(&mut bytes, &percent_decode(text), &charset);
        }
        params.push(Param { name: piece.name.clone(), value: charset::decode(&bytes, &charset), extended: true });
    }
    Params { value, params }
}

fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let hex = |i: usize| b.get(i).and_then(|c| char::from(*c).to_digit(16)).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        match (c, hex(i + 1), hex(i + 2)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h << 4) | l);
                i += 3;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Remove what must never reach a header: CR, LF and NUL.
pub(crate) fn clean(value: &str) -> String {
    value.chars().filter(|c| !matches!(c, '\r' | '\n' | '\0')).collect()
}

/// Write one header field with its CRLF, folded at white space so lines stay within 78
/// characters where the value allows. CR, LF and NUL in the value are dropped, so a value can
/// never start a new header field.
pub(crate) fn write_field(out: &mut Vec<u8>, name: &str, value: &str) {
    let value = clean(value);
    let value = value.as_str();
    out.extend_from_slice(name.as_bytes());
    out.push(b':');
    if !value.is_empty() {
        out.push(b' ');
    }
    let is_space = |c: char| c == ' ' || c == '\t';
    let mut col = name.len() + 2;
    let mut pos = 0;
    while pos < value.len() {
        // A chunk is a run of white space and the word after it.
        let rest = value.get(pos..).unwrap_or("");
        let word = rest.find(|c: char| !is_space(c)).unwrap_or(rest.len());
        let len = rest.get(word..).and_then(|w| w.find(is_space)).map_or(rest.len(), |i| word + i);
        // Fold before the white space, never before the first word and never to leave a blank line.
        if pos > 0 && word > 0 && len > word && col + len > FOLD_AT {
            out.extend_from_slice(b"\r\n");
            col = 0;
        }
        out.extend_from_slice(rest.get(..len).unwrap_or("").as_bytes());
        col += len;
        pos += len.max(1);
    }
    out.extend_from_slice(b"\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(bytes: &[u8]) -> Vec<(String, String)> {
        split(bytes, true).0.0.into_iter().map(|f| (f.name, f.value)).collect()
    }

    fn pair(n: &str, v: &str) -> (String, String) {
        (n.to_string(), v.to_string())
    }

    fn written(name: &str, value: &str) -> String {
        let mut out = Vec::new();
        write_field(&mut out, name, value);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn splits_headers_from_body() {
        let (h, body) = split(b"Subject: Hi\r\nTo: bob@example.org\r\n\r\nBody\r\nmore", true);
        assert_eq!(h.get("subject"), Some("Hi"));
        assert_eq!(h.get("TO"), Some("bob@example.org"));
        assert_eq!(h.get("cc"), None);
        assert_eq!(body, b"Body\r\nmore");
    }

    #[test]
    fn folded_lines_are_joined() {
        let got = fields(b"Subject: a\r\n b\r\n\tc\r\nX:\r\n folded value\r\n\r\n");
        assert_eq!(got, [pair("Subject", "a b\tc"), pair("X", "folded value")]);
    }

    #[test]
    fn header_counts_and_sizes_are_capped() {
        let many = "X: 1\r\n".repeat(MAX_FIELDS + 50) + "\r\nBody";
        let (h, body) = split(many.as_bytes(), true);
        assert_eq!(h.0.len(), MAX_FIELDS);
        assert_eq!(body, b"Body");
        let long = format!("X: start\r\n{}\r\nbody", " more\r\n".repeat(100_000));
        let (h, body) = split(long.as_bytes(), true);
        assert!(h.get("x").is_some_and(|v| v.len() <= MAX_VALUE));
        assert_eq!(body, b"body");
        let one_line = format!("X: {}\r\n\r\n", "a".repeat(MAX_VALUE * 2));
        // The cut includes the space after the colon, which is then trimmed.
        assert_eq!(split(one_line.as_bytes(), true).0.get("x").map(str::len), Some(MAX_VALUE - 1));
    }

    #[test]
    fn parameters() {
        let p = parse_params("Text/Plain; charset=\"UTF-8\"; Format=flowed");
        assert_eq!(p.value, "text/plain");
        assert_eq!(p.get("charset"), Some("UTF-8"));
        assert_eq!(p.get("format"), Some("flowed"));
        assert_eq!(p.get("missing"), None);
        assert_eq!(parse_params("attachment").value, "attachment");
        assert_eq!(parse_params("").value, "");
        assert_eq!(parse_params("text/html (a comment); charset=us-ascii").value, "text/html");
    }

    #[test]
    fn rfc2231_continuations() {
        let p = parse_params("attachment; filename*1=\"second half.txt\"; filename*0=\"first half and \"");
        assert_eq!(p.text("filename").as_deref(), Some("first half and second half.txt"));
        let p = parse_params("attachment; filename*0*=utf-8''%E2%82%AC%20; filename*1*=r%C3%A9sum%C3%A9; filename*2=\" (1).pdf\"");
        assert_eq!(p.text("filename").as_deref(), Some("€ résumé (1).pdf"));
        // A character cut between two pieces.
        let p = parse_params("x; n*0*=utf-8''caf%C3; n*1*=%A9");
        assert_eq!(p.text("n").as_deref(), Some("café"));
        assert_eq!(parse_params("x; n*x=1; n*99999999999=2; m=3").get("m"), Some("3"));
    }

    #[test]
    fn long_fields_fold_at_white_space() {
        let value = "word ".repeat(40);
        let value = value.trim_end();
        let text = written("Subject", value);
        assert!(text.ends_with("\r\n"));
        let lines: Vec<&str> = text.trim_end_matches("\r\n").split("\r\n").collect();
        assert!(lines.len() > 2);
        for (i, line) in lines.iter().enumerate() {
            assert!(line.len() <= 78, "{line}");
            assert_eq!(line.starts_with(' '), i > 0);
            assert!(!line.trim().is_empty());
        }
        // Unfolding gives the value back.
        assert_eq!(fields(format!("{text}\r\n").as_bytes()), [pair("Subject", value)]);
    }

    #[test]
    fn line_breaks_cannot_be_injected() {
        assert_eq!(written("Subject", "Hi\r\nBcc: eve@example.org"), "Subject: HiBcc: eve@example.org\r\n");
        assert_eq!(written("Subject", "a\nb\rc\0d"), "Subject: abcd\r\n");
        assert_eq!(clean("\r\n\0"), "");
    }

    proptest::proptest! {
        #[test]
        fn any_bytes_split(data in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..400)) {
            let (h, body) = split(&data, true);
            proptest::prop_assert!(body.len() <= data.len());
            for f in &h.0 {
                proptest::prop_assert!(is_token(f.name.as_bytes()));
            }
        }

        #[test]
        fn written_fields_read_back(value in "[ -~\t]{0,300}") {
            let text = written("X-Any", &value);
            proptest::prop_assert!(!text.trim_end_matches("\r\n").split("\r\n").any(|l| l.trim().is_empty()));
            let (h, _) = split(format!("{text}\r\n").as_bytes(), true);
            proptest::prop_assert_eq!(h.get("x-any"), Some(value.trim_matches([' ', '\t'])));
        }
    }
}
