// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A series that came from a calendar document counts its days as RFC 5545 does. What is changed of
//! it here, by a form or a program that knows nothing of that, leaves it on the same days.

use mailcraft_model::Id;
use mailcraft_time::{Date, DateTime, Timestamp};
use serde_json::json;

use crate::Session;

fn d(y: i32, m: u8, day: u8) -> Date {
    Date::new(y, m, day).unwrap()
}

fn session() -> Session {
    let now: Timestamp = DateTime::at_midnight(d(2026, 12, 1)).to_timestamp(0);
    Session::at(crate::sample::mailbox(now, 0), now, 0)
}

/// The series of a document with these lines, in the mailbox.
fn series(s: &mut Session, start: &str, rule: &str) -> Id {
    let text =
        format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:rent@example.org\nSUMMARY:Rent\nDTSTART:{start}\nRRULE:{rule}\nEND:VEVENT\nEND:VCALENDAR\n");
    let mut event = mailcraft_ical::parse(&text, &|_| 0).events.remove(0);
    (event.id, event.calendar) = (900_001, s.mailbox.calendars[0].id);
    s.mailbox.events.insert(event.id, event.into());
    900_001
}

fn days(s: &Session, id: Id) -> Vec<String> {
    let all = s.mailbox.event(id).unwrap().occurrences_in(d(2027, 1, 1), d(2027, 12, 31), &|_| 0);
    all.into_iter().map(|o| o.start.date.iso()).collect()
}

/// A part of a series' days is one until the owner says other days: no server is given it as the
/// series.
#[test]
fn a_series_kept_in_part_stays_so_until_it_is_given_other_days() {
    let mut s = session();
    let id = series(&mut s, "20270101T090000", "FREQ=MONTHLY;BYMONTHDAY=1,15");
    let rule = |s: &Session| s.mailbox.event(id).unwrap().recurrence.clone().unwrap();
    let first = d(2027, 1, 1);
    s.run("calendar.edit", &json!({"id": id, "title": "Rent, new", "recurrence": {"freq": "monthly", "interval": 1}})).unwrap();
    assert!(rule(&s).partly && !rule(&s).as_outlook_counts(first));
    s.run("calendar.edit", &json!({"id": id, "recurrence": {"freq": "monthly", "interval": 2}})).unwrap();
    assert!(!rule(&s).partly && rule(&s).as_outlook_counts(first));
}
