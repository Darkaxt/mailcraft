// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Time zones through the whole crate: a time in any zone lands at its instant wherever it is
//! read, what is written in zones reads back the same, and no zone, however odd, panics or
//! silently moves an event.

use mailcraft_model::{Event, Freq, Recurrence};
use mailcraft_time::{Date, DateTime, Zone};
use proptest::prelude::*;

use crate::{IcsFile, parse};

fn d(y: i32, m: u8, day: u8) -> Date {
    Date::new(y, m, day).unwrap()
}

fn at(y: i32, m: u8, day: u8, h: u8, min: u8) -> DateTime {
    DateTime::new(d(y, m, day), h, min, 0).unwrap()
}

fn zone(name: &str) -> Zone {
    Zone::named(name).unwrap()
}

/// Read `text` where the calendar is shown in `zone`.
fn read_in(text: &str, zone: Zone) -> IcsFile {
    parse(text, &|instant| zone.offset_at(instant))
}

/// One event from the properties of a `VEVENT`, read in `zone`.
fn event_in(properties: &str, zone: Zone) -> Event {
    let file = read_in(&format!("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n{properties}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"), zone);
    assert_eq!(file.events.len(), 1, "{properties}");
    assert!(file.notes.is_empty(), "{:?}", file.notes);
    file.events.into_iter().next().unwrap()
}

#[test]
fn an_invitation_from_another_zone_lands_at_the_right_time_here() {
    let chicago = zone("America/Chicago");
    // By the names the big programs write: IANA, Windows', with a prefix, in quotes.
    for (tzid, written, here) in [
        ("Europe/Berlin", "20261012T160000", at(2026, 10, 12, 9, 0)),
        ("W. Europe Standard Time", "20261012T160000", at(2026, 10, 12, 9, 0)),
        ("\"W. Europe Standard Time\"", "20261012T160000", at(2026, 10, 12, 9, 0)),
        ("/example.org/20250101_1/Europe/Berlin", "20261012T160000", at(2026, 10, 12, 9, 0)),
        // The week Europe has put its clocks back and America has not.
        ("Europe/Berlin", "20261027T160000", at(2026, 10, 27, 10, 0)),
        // The south, in its summer and in its winter; and across the date line.
        ("Australia/Sydney", "20260115T090000", at(2026, 1, 14, 16, 0)),
        ("AUS Eastern Standard Time", "20260715T090000", at(2026, 7, 14, 18, 0)),
        ("Pacific/Kiritimati", "20261012T000000", at(2026, 10, 11, 5, 0)),
        // Half and three quarters of an hour.
        ("Asia/Kolkata", "20261012T193000", at(2026, 10, 12, 9, 0)),
        ("India Standard Time", "20261012T193000", at(2026, 10, 12, 9, 0)),
        ("Asia/Kathmandu", "20261012T194500", at(2026, 10, 12, 9, 0)),
        ("Australia/Eucla", "20261012T224500", at(2026, 10, 12, 9, 0)),
        // Its own zone: as written.
        ("America/Chicago", "20261012T090000", at(2026, 10, 12, 9, 0)),
        ("Central Standard Time", "20261012T090000", at(2026, 10, 12, 9, 0)),
        // An offset is a zone too.
        ("\"UTC+05:30\"", "20261012T193000", at(2026, 10, 12, 9, 0)),
    ] {
        let e = event_in(&format!("DTSTART;TZID={tzid}:{written}\r\nDURATION:PT1H"), chicago);
        assert_eq!((e.start, e.end), (here, here.add_minutes(60)), "{tzid} {written}");
        // It says where it was made, unless that is where it is read.
        let own = Zone::named(tzid).unwrap();
        assert_eq!(e.start_zone, if own.same_clock(chicago, 1_790_000_000) { String::new() } else { own.id() }, "{tzid}");
    }
    // An end in another zone: a flight.
    let flight = event_in("DTSTART;TZID=America/Chicago:20261012T110000\r\nDTEND;TZID=Asia/Tokyo:20261013T140000", chicago);
    assert_eq!((flight.start, flight.end), (at(2026, 10, 12, 11, 0), at(2026, 10, 13, 0, 0)));
    assert_eq!((flight.start_zone.as_str(), flight.end_zone.as_str()), ("America/Chicago", "Asia/Tokyo"));
    // A long time ago, and a long time from now: the rule of the day.
    let old = event_in("DTSTART;TZID=America/New_York:20060320T090000", zone("Europe/London"));
    assert_eq!(old.start, at(2006, 3, 20, 14, 0));
    let new = event_in("DTSTART;TZID=America/New_York:20070320T090000", zone("Europe/London"));
    assert_eq!(new.start, at(2007, 3, 20, 13, 0));
    let far = event_in("DTSTART;TZID=America/New_York:23000704T090000", zone("Asia/Kolkata"));
    assert_eq!(far.start, at(2300, 7, 4, 18, 30));
    let past = event_in("DTSTART;TZID=Europe/Berlin:18500601T120000", Zone::UTC);
    assert_eq!(past.start.iso(), "1850-06-01T11:06:32");
}

/// The zone as a mail program defines it in an invitation: today's rule only, from 1601.
const BERLIN: &str = "BEGIN:VTIMEZONE\r\nTZID:W. Europe Standard Time\r\nBEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n";

#[test]
fn zones_nobody_knows_are_said_and_nothing_is_guessed() {
    let chicago = zone("America/Chicago");
    let read = |properties: &str| read_in(&format!("BEGIN:VEVENT\r\n{properties}\r\nEND:VEVENT\r\n"), chicago);
    // Nothing is known: as written, and it says so.
    let file = read("DTSTART;TZID=Customized Time Zone:20261012T160000\r\nDTEND;TZID=Customized Time Zone:20261012T170000\r\nRRULE:FREQ=DAILY");
    assert_eq!(
        (file.events[0].start, file.events[0].end, file.events[0].start_zone.as_str()),
        (at(2026, 10, 12, 16, 0), at(2026, 10, 12, 17, 0), "")
    );
    assert_eq!(file.notes, ["The time zone \"Customized Time Zone\" isn't one that is known: its times are kept as they are written."]);
    // The name gives an offset: kept at that offset, which is said.
    let file = read("DTSTART;TZID=\"(UTC+01:00) Somewhere in Europe\":20261012T160000\r\nRRULE:FREQ=DAILY");
    assert_eq!((file.events[0].start, file.events[0].start_zone.as_str()), (at(2026, 10, 12, 10, 0), "UTC+01:00"));
    assert_eq!(file.notes.len(), 1);
    assert!(file.notes[0].contains("its times are kept at UTC+01:00"), "{:?}", file.notes);
    // A hundred thousand letters of name, control characters in it, a name that is only quotes.
    for tzid in ["Z".repeat(100_000), "\"A\u{7}B\"".into(), "\"\"".into(), "Europe/Berlin/".repeat(1000), "🕰".repeat(5_000)] {
        let file = read(&format!("DTSTART;TZID={tzid}:20261012T160000"));
        assert_eq!(file.events[0].start, at(2026, 10, 12, 16, 0), "{}", tzid.len());
        assert!(file.notes.len() <= 1 && file.notes.iter().all(|note| note.len() < 400 && !note.contains('\u{7}')));
    }
    // A megabyte of it is more than a line may hold: there is no start left to read, and so no
    // event; what follows is read.
    let huge = format!(
        "BEGIN:VEVENT\r\nDTSTART;TZID={}:20261012T160000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART:20261013T160000\r\nEND:VEVENT\r\n",
        "Z".repeat(1 << 20)
    );
    let file = read_in(&huge, chicago);
    assert_eq!(file.events.iter().map(|e| e.start).collect::<Vec<_>>(), [at(2026, 10, 13, 16, 0)]);
    // A definition that contradicts its name: the file's own times, and a word about it.
    let wrong = BERLIN.replace("+0200", "-0700").replace("+0100", "-0800");
    let file = read_in(&format!("{wrong}BEGIN:VEVENT\r\nDTSTART;TZID=W. Europe Standard Time:20261012T160000\r\nEND:VEVENT\r\n"), chicago);
    assert_eq!(file.events[0].start, at(2026, 10, 12, 18, 0));
    assert!(file.notes[0].contains("is defined in the file otherwise than the zone of that name"), "{:?}", file.notes);
    // Offsets of days are no definition: the name is all there is, and it is a good one.
    let days = BERLIN.replace("+0200", "+9900").replace("+0100", "-9900");
    let file = read_in(&format!("{days}BEGIN:VEVENT\r\nDTSTART;TZID=W. Europe Standard Time:20261012T160000\r\nEND:VEVENT\r\n"), chicago);
    assert_eq!((file.events[0].start, file.notes.len()), (at(2026, 10, 12, 9, 0), 0));
    // Many zones nobody knows: a few notes, not thousands.
    let many: String = (0..500).map(|n| format!("BEGIN:VEVENT\r\nDTSTART;TZID=Nowhere {n}:20261012T160000\r\nEND:VEVENT\r\n")).collect();
    let file = read_in(&many, chicago);
    assert_eq!((file.events.len(), file.notes.len()), (500, 20));
}

fn rule() -> impl Strategy<Value = Option<Recurrence>> {
    let freq = proptest::sample::select(vec![Freq::Daily, Freq::Weekly, Freq::Monthly, Freq::Yearly]);
    let until = proptest::option::of(0i64..800);
    proptest::option::of((freq, 1u32..4, until, proptest::option::of(1u32..30)))
        .prop_map(|rule| rule.map(|(freq, interval, until, count)| (Recurrence { freq, interval, count, ..Default::default() }, until)))
        .prop_map(|rule| {
            rule.map(|(rule, until)| Recurrence {
                until: until.map(|days| d(2026, 1, 1).add_days(days)),
                count: rule.count.filter(|_| until.is_none()),
                ..rule
            })
        })
}
