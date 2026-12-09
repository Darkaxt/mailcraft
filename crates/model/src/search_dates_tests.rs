// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #329: `received:` takes a range of days, as Outlook's Advanced Search writes it
//! (`received:A..B`), or one side of one (`>=`, `<=`, `>`, `<`); a date without a year and the days
//! Outlook names in words, in a search made on a day.

use mailcraft_time::{Date, DateTime, Weekday};

use crate::Message;
use crate::search::{Query, keyword_spans};

fn day(y: i32, m: u8, d: u8) -> Date {
    Date::new(y, m, d).unwrap()
}

/// A message received at `h:mm` UTC on that day, sent three days before.
fn at(date: Date, h: u8, mi: u8) -> Message {
    let received = DateTime::new(date, h, mi, 0).unwrap().civil_seconds();
    Message { date: received.saturating_sub(3 * 86_400), received, subject: "Budget".into(), ..Default::default() }
}

fn on(y: i32, m: u8, d: u8) -> Message {
    at(day(y, m, d), 12, 0)
}

fn finds(q: &str, m: &Message) -> bool {
    Query::parse(q).matches(m, 0)
}

/// Which of the 20th to the 25th of October 2026 `q` finds.
fn days_found(q: &str) -> Vec<u8> {
    (20..=25).filter(|&d| finds(q, &on(2026, 10, d))).collect()
}

#[test]
fn a_range_holds_both_its_days() {
    assert_eq!(days_found("received:2026-10-21..2026-10-23"), [21, 22, 23]);
    assert_eq!(days_found("received:10/21/2026..10/23/2026"), [21, 22, 23], "in the form Outlook writes");
    assert_eq!(days_found("received:2026-10-21..10/23/2026"), [21, 22, 23], "each side in either form");
    assert_eq!(days_found("received:2026-10-22..2026-10-22"), [22], "one day");
    assert_eq!(days_found("RECEIVED:2026-10-21..2026-10-23"), [21, 22, 23]);
    assert_eq!(days_found("received: 2026-10-21..2026-10-23"), [21, 22, 23], "a space after the colon");
}

/// `received:` looks at the day a message came in, not the day it was sent; one that doesn't say
/// when it came in, at the day it was sent.
#[test]
fn received_is_the_day_it_came_in() {
    let m = on(2026, 10, 22);
    assert!(finds("received:2026-10-22", &m) && !finds("received:2026-10-19", &m));
    assert!(finds("on:2026-10-19", &m), "on: stays the day it was sent");
    let unsaid = Message { received: 0, ..m };
    assert!(finds("received:2026-10-19", &unsaid) && finds("received:>=2026-10-19", &unsaid));
}

/// A day is the owner's day: in UTC+1 a message at 23:30 UTC on the 20th was received on the 21st.
#[test]
fn a_range_counts_days_where_the_owner_is() {
    let late = at(day(2026, 10, 20), 23, 30);
    let q = Query::parse("received:2026-10-21..2026-10-22");
    assert!(q.matches(&late, 60) && !q.matches(&late, 0));
    let q = Query::parse("received:<=2026-10-20");
    assert!(!q.matches(&late, 60) && q.matches(&late, 0));
}

/// What isn't a range or a date is text, as a date that can't be read is today: it finds no day
/// by its date, and is drawn as text.
#[test]
fn what_is_not_a_range_is_text() {
    for q in [
        "received:2026-10-21..",
        "received:..2026-10-21",
        "received:2026-10-21..2026-10-22..2026-10-23",
        "received:>=",
        "received:>=junk",
        "received:>=2026-10-21..2026-10-22",
        "received:10/21/2026/1..10/22/2026",
        "received:2026-02-30..2026-03-01",
    ] {
        assert!(days_found(q).is_empty(), "{q} is not a range");
        assert!(keyword_spans(q).is_empty(), "{q} is drawn as text, not a pill");
    }
    assert!(!finds("received:10/22/2026/junk", &on(2026, 10, 22)), "a date has three parts");
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(512))]

    /// Whatever follows `received:` is read without a panic.
    #[test]
    fn any_value_after_received_is_read(v in "[0-9/<>=.\\-]{0,24}", d in 0i64..100_000, offset in -840i32..=840) {
        let m = Message { date: d * 86_400, ..Default::default() };
        let q = Query::parse(&format!("received:{v}"));
        let _ = q.matches(&m, offset);
        let _ = q.for_server();
        let _ = keyword_spans(&format!("received:{v}"));
    }
}

// ---- dates without a year and days in words: a search made on a day ----

/// The day the searches below are made on: Monday, October 26, 2026.
fn monday() -> Date {
    day(2026, 10, 26)
}

/// Which days from `from` to `to` `q` finds, made on `today` with weeks from `first`.
fn found_on(q: &str, today: Date, first: Weekday, from: Date, to: Date) -> Vec<Date> {
    let query = Query::parse(q).on(today, first);
    (0..=from.days_until(to)).map(|i| from.add_days(i)).filter(|d| query.matches(&at(*d, 12, 0), 0)).collect()
}

/// The first and last day `q` finds within a year either side of `today`, and how many.
fn span_on(q: &str, today: Date, first: Weekday) -> Option<(Date, Date, usize)> {
    let found = found_on(q, today, first, today.add_days(-400), today.add_days(400));
    Some((*found.first()?, *found.last()?, found.len()))
}

/// As Outlook takes them: any case, the two-word ones in quotes, the whole value and nothing more.
#[test]
fn days_in_words_as_outlook_writes_them() {
    let today = monday();
    assert_eq!(span_on("received:TODAY", today, Weekday::Sun), Some((today, today, 1)));
    assert_eq!(span_on("Received:\"Last Week\"", today, Weekday::Sun), Some((day(2026, 10, 18), day(2026, 10, 24), 7)));
    let q = "received:\"last week\"";
    assert_eq!(keyword_spans(q).len(), 1, "one pill");
    assert_eq!(&q[keyword_spans(q)[0].range.clone()], q, "with its quotes");
    for q in [
        "received:last week",
        "received:lastweek",
        "received:>=today",
        "received:today..10/30",
        "received:tomorrow",
        "received:\"next week\"",
        "received:\"last year\"",
        "received:october",
        "received:monday",
        "on:today",
        "before:yesterday",
    ] {
        assert!(span_on(q, today, Weekday::Sun).is_none(), "{q} finds no day");
    }
    assert!(keyword_spans("received:tomorrow").is_empty(), "not a day: text");
    // Left out: every day but today.
    let found = found_on("-received:today", today, Weekday::Sun, day(2026, 10, 25), day(2026, 10, 27));
    assert_eq!(found, [day(2026, 10, 25), day(2026, 10, 27)]);
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(512))]
}
