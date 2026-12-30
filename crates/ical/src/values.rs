// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Property values: dates and times, durations and escaped text.

use mailcraft_time::{DAY, Date, DateTime, Timestamp};

/// Longest duration read, in seconds (some 10 000 years): sums of it can't overflow.
const MAX_DURATION: i64 = 10_000 * 366 * DAY;

/// A DATE or DATE-TIME value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum When {
    /// `20261012`: a whole day.
    Date(Date),
    /// `20261012T090000`: a wall-clock time, floating or in a named zone.
    Local(DateTime),
    /// `20261012T090000Z`.
    Utc(DateTime),
}

impl When {
    /// From `YYYYMMDD`, `YYYYMMDDTHHMMSS` or `YYYYMMDDTHHMMSSZ`; the seconds may be missing, and
    /// the ISO 8601 punctuation some writers add (`2026-10-12T09:00:00Z`) is let through.
    pub(crate) fn parse(s: &str) -> Option<When> {
        let s = s.trim();
        if s.len() > 32 || !s.is_ascii() {
            return None;
        }
        let (date, time) = match s.find(['T', 't']) {
            Some(i) => (s.get(..i)?, Some(s.get(i.saturating_add(1)..)?)),
            None => (s, None),
        };
        let date = Date::parse_iso(date)?;
        let Some(time) = time else { return Some(When::Date(date)) };
        let (clock, utc) = match time.strip_suffix(['Z', 'z']) {
            Some(clock) => (clock, true),
            None => (time, false),
        };
        let digits: String = clock.chars().filter(|c| *c != ':').collect();
        if !matches!(digits.len(), 4 | 6) || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let part = |at: usize| digits.get(at..at.saturating_add(2)).and_then(|d| d.parse::<u8>().ok());
        // A leap second (60) is read as the last second of the minute.
        let second = if digits.len() == 6 { part(4)?.min(59) } else { 0 };
        let t = DateTime::new(date, part(0)?, part(2)?, second)?;
        Some(if utc { When::Utc(t) } else { When::Local(t) })
    }

    /// The date and time as written, whatever the zone.
    pub(crate) fn wall(self) -> DateTime {
        match self {
            When::Date(d) => DateTime::at_midnight(d),
            When::Local(t) | When::Utc(t) => t,
        }
    }

    /// The local wall-clock time: a UTC time is converted, anything else is taken as written.
    pub(crate) fn local(self, offset_at: &dyn Fn(Timestamp) -> i32) -> DateTime {
        match self {
            When::Utc(t) => {
                let ts = t.to_timestamp(0);
                DateTime::from_timestamp(ts, offset_at(ts))
            }
            other => other.wall(),
        }
    }

    /// The instant: anything but a UTC time is read in the local zone.
    pub(crate) fn timestamp(self, offset_at: &dyn Fn(Timestamp) -> i32) -> Timestamp {
        match self {
            When::Utc(t) => t.to_timestamp(0),
            other => {
                let t = other.wall();
                // Asked twice, so a time near a daylight-saving change still gets its own offset.
                let guess = t.to_timestamp(offset_at(t.to_timestamp(0)));
                t.to_timestamp(offset_at(guess))
            }
        }
    }
}

/// A duration in seconds from `PT15M`, `-PT1H30M`, `P1D`, `P1DT12H`, `P2W`; `None` for junk.
pub(crate) fn parse_duration(s: &str) -> Option<i64> {
    let s = s.trim();
    let (negative, body) = match s.strip_prefix('-') {
        Some(body) => (true, body),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let body = body.strip_prefix(['P', 'p'])?;
    let (mut total, mut number, mut in_time, mut any) = (0i64, None::<i64>, false, false);
    for c in body.chars() {
        match c.to_ascii_uppercase() {
            '0'..='9' => {
                let digit = i64::from(c.to_digit(10)?);
                number = Some(number.unwrap_or(0).checked_mul(10)?.checked_add(digit)?);
            }
            'T' if number.is_none() => in_time = true,
            unit => {
                let seconds = match (unit, in_time) {
                    ('W', false) => 7 * DAY,
                    ('D', false) => DAY,
                    ('H', true) => 3600,
                    ('M', true) => 60,
                    ('S', true) => 1,
                    _ => return None,
                };
                total = total.checked_add(number.take()?.checked_mul(seconds)?)?;
                any = true;
            }
        }
    }
    if number.is_some() || !any || total > MAX_DURATION {
        return None;
    }
    Some(if negative { -total } else { total })
}

/// A date that exists: hostile fields (month 13, year 0) are brought back into the calendar.
fn valid_date(d: Date) -> Date {
    Date::new(d.year, d.month, d.day).unwrap_or_else(|| Date::from_days(d.to_days()))
}

/// A date and time that exist.
pub(crate) fn valid_time(t: DateTime) -> DateTime {
    DateTime::new(valid_date(t.date), t.hour, t.minute, t.second).unwrap_or_else(|| DateTime::from_civil_seconds(t.civil_seconds()))
}

/// `20261012`.
pub(crate) fn format_date(d: Date) -> String {
    let d = valid_date(d);
    format!("{:04}{:02}{:02}", d.year, d.month, d.day)
}

/// `20261012T090000` (floating).
pub(crate) fn format_local(t: DateTime) -> String {
    let t = valid_time(t);
    format!("{}T{:02}{:02}{:02}", format_date(t.date), t.hour, t.minute, t.second)
}

/// `20261012T130000Z`.
pub(crate) fn format_utc(ts: Timestamp) -> String {
    format!("{}Z", format_local(DateTime::from_timestamp(ts, 0)))
}

/// A TEXT value ready to write: `\`, `;`, `,` and line breaks escaped (`\r\n` and `\r` count as
/// one line break), other control characters except tab dropped.
pub(crate) fn escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len().saturating_add(8));
    let mut after_cr = false;
    for c in s.chars() {
        let cr = c == '\r';
        match c {
            '\n' if after_cr => {}
            '\r' | '\n' => out.push_str("\\n"),
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
        after_cr = cr;
    }
    out
}

/// Undo [`escape_text`]: `\n` and `\N` are line breaks, `\\`, `\;`, `\,` (and the `\:` and `\"`
/// some writers add) their second character; any other backslash is kept. An `\r` right before a `\n`
/// is how some servers write a Windows line break: one break, the two together (#3439); one by itself
/// stays, as a path (`C:\reports`) written without escapes has it. Control characters except tab are
/// dropped.
pub(crate) fn unescape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                // (The break after it is the line's.)
                Some('r') if matches!(chars.as_str().get(..2), Some("\\n" | "\\N")) => {}
                Some(x @ ('\\' | ';' | ',' | ':' | '"')) => out.push(x),
                Some(x) => {
                    out.push('\\');
                    if !x.is_control() || x == '\t' {
                        out.push(x);
                    }
                }
                None => out.push('\\'),
            },
            '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// The first `max` items of a list value, split on its unescaped commas; the items are still
/// escaped.
pub(crate) fn split_list(s: &str, max: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut escaped) = (0usize, false);
    for (i, c) in s.char_indices() {
        if out.len() >= max {
            return out;
        }
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            ',' => {
                out.push(s.get(start..i).unwrap_or(""));
                start = i.saturating_add(1);
            }
            _ => {}
        }
    }
    if out.len() < max {
        out.push(s.get(start..).unwrap_or(""));
    }
    out
}
