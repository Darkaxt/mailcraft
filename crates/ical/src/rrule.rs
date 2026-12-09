// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Recurrence rules (RFC 5545 §3.3.10), as far as the model holds them.

use mailcraft_model::{Freq, Recurrence};
use mailcraft_time::{DateTime, Timestamp, Weekday};

use crate::lines::prefix;
use crate::values::{When, format_date, valid_time};

/// Longest rule read, in bytes, and most parts (and most `BYDAY` days) of one rule.
const MAX_RULE: usize = 4096;
const MAX_PARTS: usize = 64;

/// `FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE` as a [`Recurrence`]; `None` for a rule the model can't hold
/// (`SECONDLY`, `MINUTELY`, `HOURLY`, junk).
///
/// `UNTIL` gives its date, whether it is written as a date or a date-time. `BYDAY=2TU`, `BYDAY=-1FR`
/// and `BYDAY=TU;BYSETPOS=2` give `nth`. Parts that only restate the start (`BYMONTH`,
/// `BYMONTHDAY`, `WKST`) and parts the model has no place for are ignored.
pub fn parse_rrule(rule: &str) -> Option<Recurrence> {
    parse_with(rule, None)
}

/// [`parse_rrule`] for a rule read from a file: with `offset_at`, a UTC `UNTIL` gives its local day.
pub(crate) fn parse_with(rule: &str, offset_at: Option<&dyn Fn(Timestamp) -> i32>) -> Option<Recurrence> {
    let rule = prefix(rule.trim(), MAX_RULE);
    let rule = match rule.get(..6) {
        Some(name) if name.eq_ignore_ascii_case("RRULE:") => rule.get(6..).unwrap_or(""),
        _ => rule,
    };
    let mut freq = None;
    let mut interval = 1u32;
    let (mut count, mut until, mut set_pos) = (None, None, None);
    let mut days: Vec<(Option<i32>, Weekday)> = Vec::new();
    // Parts that pick days in a way the model can't: with them, a bare BYDAY means something else.
    let mut limited = false;
    for part in rule.split(';').take(MAX_PARTS) {
        let Some((key, value)) = part.split_once('=') else { continue };
        let value = value.trim();
        match key.trim().to_ascii_uppercase().as_str() {
            "FREQ" => freq = Some(Freq::parse(value)?),
            "INTERVAL" => interval = value.parse().ok().filter(|n| *n > 0).unwrap_or(1),
            "COUNT" => count = value.parse::<u32>().ok(),
            "UNTIL" => {
                until = When::parse(value).map(|w| match offset_at {
                    Some(offset_at) => w.local(offset_at).date,
                    None => w.wall().date,
                })
            }
            "BYDAY" => days = value.split(',').take(MAX_PARTS).filter_map(by_day).collect(),
            "BYSETPOS" => set_pos = value.parse::<i32>().ok(),
            "BYMONTH" | "BYMONTHDAY" | "BYYEARDAY" | "BYWEEKNO" => limited = true,
            _ => {}
        }
    }
    let mut freq = freq?;
    let by_month = matches!(freq, Freq::Monthly | Freq::Yearly);
    // `1MO,3MO` isn't one position: the first one is kept.
    let ordinal = days.iter().find_map(|(ordinal, _)| *ordinal);
    if by_month && ordinal.is_some() {
        days.retain(|(o, _)| *o == ordinal);
    }
    let mut by_day: Vec<Weekday> = Vec::new();
    for (_, day) in &days {
        if !by_day.contains(day) {
            by_day.push(*day);
        }
    }
    let mut nth = None;
    if by_month {
        nth = match (ordinal, set_pos) {
            (Some(ordinal), _) => position(ordinal),
            // A position in a set of several weekdays ("the last working day") isn't a weekday's position.
            (None, Some(pos)) if by_day.len() == 1 || (by_day.is_empty() && !limited) => position(pos),
            _ => None,
        };
        if nth.is_none() {
            if freq == Freq::Monthly && interval == 1 && !by_day.is_empty() && ordinal.is_none() && set_pos.is_none() && !limited {
                // Every Monday of every month is every Monday.
                freq = Freq::Weekly;
            } else {
                by_day.clear();
            }
        }
    }
    Some(Recurrence { freq, interval, by_day, nth, count, until })
}

/// `MO`, `2TU`, `-1FR`: the position, when there is one, and the day.
fn by_day(item: &str) -> Option<(Option<i32>, Weekday)> {
    let item = item.trim();
    let split = item.len().checked_sub(2)?;
    let day = Weekday::from_ical(item.get(split..)?)?;
    let ordinal = item.get(..split)?;
    Some((if ordinal.is_empty() { None } else { Some(ordinal.parse::<i32>().ok()?) }, day))
}

/// A position the model holds: the first to the fifth, or the last.
fn position(n: i32) -> Option<i8> {
    if (1..=5).contains(&n) || n == -1 { i8::try_from(n).ok() } else { None }
}

/// A [`Recurrence`] as an RRULE value: `FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE`.
///
/// An `nth` without a `by_day` means "the start's weekday", which a rule alone can't say: it is
/// written as a bare `BYSETPOS`, which [`parse_rrule`] reads back but other programs may not.
/// [`write`](crate::write()) knows the start and writes the weekday (and the month of a yearly rule)
/// out. For monthly and yearly rules without an `nth` the model ignores `by_day`, so it isn't
/// written.
pub fn format_rrule(r: &Recurrence) -> String {
    format(r, None, None)
}

/// The rule of an event that starts at `start`: the start's weekday and month are spelled out
/// where the rule leans on them, and `UNTIL` has the start's value type.
pub(crate) fn format_for(r: &Recurrence, start: DateTime, all_day: bool) -> String {
    format(r, Some((valid_time(start), all_day)), None)
}

/// The rule of a timed event whose start is written in a zone: as [`format_for`], with `UNTIL`
/// as the instant `until` in UTC, which is how RFC 5545 has it beside such a start.
pub(crate) fn format_zoned(r: &Recurrence, start: DateTime, until: Option<Timestamp>) -> String {
    format(r, Some((valid_time(start), false)), until)
}

fn format(r: &Recurrence, start: Option<(DateTime, bool)>, until_at: Option<Timestamp>) -> String {
    let mut out = format!("FREQ={}", r.freq.code().to_ascii_uppercase());
    if r.interval > 1 {
        out.push_str(&format!(";INTERVAL={}", r.interval));
    }
    let mut days: Vec<Weekday> = Vec::new();
    for day in &r.by_day {
        if !days.contains(day) {
            days.push(*day);
        }
    }
    let list = |days: &[Weekday], position: &str| days.iter().map(|d| format!("{position}{}", d.ical())).collect::<Vec<_>>().join(",");
    match (r.freq, r.nth.filter(|n| *n != 0)) {
        (Freq::Daily | Freq::Weekly, _) => {
            if !days.is_empty() {
                out.push_str(&format!(";BYDAY={}", list(&days, "")));
            }
        }
        (_, None) => {}
        (freq, Some(nth)) => {
            // Any negative position is "the last" to the model.
            let nth = nth.max(-1);
            if let Some((start, _)) = start {
                if days.is_empty() {
                    days.push(start.date.weekday());
                }
                if freq == Freq::Yearly {
                    out.push_str(&format!(";BYMONTH={}", start.date.month));
                }
            }
            if days.is_empty() {
                out.push_str(&format!(";BYSETPOS={nth}"));
            } else {
                out.push_str(&format!(";BYDAY={}", list(&days, &nth.to_string())));
            }
        }
    }
    if let Some(count) = r.count {
        out.push_str(&format!(";COUNT={count}"));
    }
    if let (Some(_), Some(at)) = (r.until, until_at) {
        out.push_str(&format!(";UNTIL={}", crate::values::format_utc(at)));
    } else if let Some(until) = r.until {
        out.push_str(&format!(";UNTIL={}", format_date(until)));
        // The whole last day of a timed series.
        if matches!(start, Some((_, false))) {
            out.push_str("T235959");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use mailcraft_time::Date;
    use proptest::prelude::*;

    use super::*;

    fn d(y: i32, m: u8, day: u8) -> Date {
        Date::new(y, m, day).unwrap()
    }

    fn rule(freq: Freq) -> Recurrence {
        Recurrence::every(freq)
    }

    #[test]
    fn parses_the_common_rules() {
        assert_eq!(parse_rrule("FREQ=DAILY"), Some(rule(Freq::Daily)));
        assert_eq!(
            parse_rrule("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE"),
            Some(Recurrence { interval: 2, by_day: vec![Weekday::Mon, Weekday::Wed], ..rule(Freq::Weekly) })
        );
        assert_eq!(
            parse_rrule("freq=weekly;byday=fr,mo;count=10;wkst=su"),
            Some(Recurrence { by_day: vec![Weekday::Fri, Weekday::Mon], count: Some(10), ..rule(Freq::Weekly) })
        );
        assert_eq!(
            parse_rrule("FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR"),
            Some(Recurrence { by_day: vec![Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri], ..rule(Freq::Daily) })
        );
        assert_eq!(parse_rrule("FREQ=MONTHLY;INTERVAL=3"), Some(Recurrence { interval: 3, ..rule(Freq::Monthly) }));
        assert_eq!(parse_rrule("FREQ=YEARLY"), Some(rule(Freq::Yearly)));
        // The property name and stray spaces are let through.
        assert_eq!(parse_rrule(" RRULE:FREQ=DAILY; INTERVAL = 4 ;"), Some(Recurrence { interval: 4, ..rule(Freq::Daily) }));
    }
}
