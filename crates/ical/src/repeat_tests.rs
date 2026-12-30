// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The days a repeating event falls on are the ones RFC 5545 gives its rule (section 3.3.10), also
//! once MailCraft has written it again; and a rule whose days can't be kept puts it on no others.

use mailcraft_model::{Event, Recurrence};
use mailcraft_time::{Date, Timestamp, Weekday, Zone};
use proptest::prelude::*;

use crate::{IcsFile, WriteOptions, parse, write_in};

fn d(y: i32, m: u8, day: u8) -> Date {
    Date::new(y, m, day).unwrap()
}

fn read(lines: &str, offset: i32) -> IcsFile {
    parse(&format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:rent@example.org\nSUMMARY:Rent\n{lines}\nEND:VEVENT\nEND:VCALENDAR\n"), &|_| offset)
}

/// The days everything in the file starts on, to the end of 2040, the first few of them.
fn days(file: &IcsFile, offset: i32) -> Vec<String> {
    let mut all: Vec<Date> =
        file.events.iter().flat_map(|e| e.occurrences_in(d(1990, 1, 1), d(2040, 12, 31), &|_| offset)).map(|o| o.start.date).collect();
    all.sort();
    all.into_iter().take(8).map(Date::iso).collect()
}

/// A day that is changed or left out is taken out of its series, whichever days those are.
#[test]
fn changed_and_deleted_days_leave_no_other_beside_them() {
    let changed = |start: &str, rule: &str, id: &str, to: &str| {
        let more = format!(
            "DTSTART:{start}\nRRULE:{rule}\nEND:VEVENT\nBEGIN:VEVENT\nUID:rent@example.org\nSUMMARY:Rent, moved\nRECURRENCE-ID:{id}\nDTSTART:{to}"
        );
        days(&read(&more, 0), 0)
    };
    // The 31st of March left out, the one of May moved to June 1st.
    let rule = "FREQ=MONTHLY;COUNT=5\nEXDATE:20270331T090000";
    assert_eq!(changed("20270131T090000", rule, "20270531T090000", "20270601T090000"), ["2027-01-31", "2027-06-01", "2027-07-31", "2027-08-31"]);
    // Sunday the 17th moved to Monday, Sunday the 31st left out.
    let rule = "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=SU\nEXDATE:19970831T090000";
    assert_eq!(changed("19970805T090000", rule, "19970817T090000", "19970818T090000"), ["1997-08-05", "1997-08-18", "1997-08-19"]);
    // The start, which the rule doesn't name, moved to the day after.
    let rule = "FREQ=WEEKLY;BYDAY=MO;COUNT=3";
    assert_eq!(changed("20270105T090000", rule, "20270105T090000", "20270106T090000"), ["2027-01-06", "2027-01-11", "2027-01-18"]);
}

#[test]
fn a_rule_that_cannot_be_kept_puts_the_event_on_no_other_day() {
    for rule in [
        "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
        "FREQ=MONTHLY;BYDAY=2TU,3TU",
        "FREQ=MONTHLY;BYDAY=-2TU",
        "FREQ=MONTHLY;BYMONTHDAY=1,15",
        "FREQ=MONTHLY;BYMONTHDAY=15",
        "FREQ=MONTHLY;BYMONTHDAY=-1",
        "FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13",
        "FREQ=MONTHLY;INTERVAL=2;BYDAY=TU",
        "FREQ=MONTHLY;BYMONTH=1,2",
        "FREQ=YEARLY;BYMONTH=2,7",
        "FREQ=YEARLY;BYMONTH=3;BYDAY=1TU",
        "FREQ=YEARLY;BYDAY=20MO",
        "FREQ=YEARLY;BYMONTHDAY=6",
        "FREQ=YEARLY;BYYEARDAY=5,100",
        "FREQ=YEARLY;BYWEEKNO=20;BYDAY=MO",
        "FREQ=DAILY;BYMONTH=1",
        "FREQ=WEEKLY;BYDAY=TU,TH;BYSETPOS=1",
        "FREQ=DAILY;BYHOUR=9,15",
        "FREQ=DAILY;INTERVAL=1001",
        "FREQ=HOURLY",
    ] {
        let file = read(&format!("DTSTART:20270105T090000\nRRULE:{rule}"), 0);
        assert_eq!(days(&file, 0), ["2027-01-05"], "{rule}");
        assert!(file.notes.len() == 1 && file.notes[0].contains("\"Rent\""), "{rule}: {:?}", file.notes);
        assert!(file.events[0].first_only, "{rule}");
    }
    // A month has one last day, and no second one; February one 29th.
    for (start, rule) in [("20270131", "FREQ=MONTHLY;BYMONTHDAY=-1;BYSETPOS=2"), ("20280229", "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-1;BYSETPOS=2")] {
        let file = read(&format!("DTSTART:{start}T090000\nRRULE:{rule}"), 0);
        assert!(file.events[0].first_only && file.notes.len() == 1 && days(&file, 0).len() == 1, "{rule}: {:?}", days(&file, 0));
    }
    // What only says again what the start says is kept, and nothing is said of it.
    for rule in [
        "FREQ=MONTHLY;BYMONTHDAY=5",
        "FREQ=MONTHLY;BYMONTH=1,2,3,4,5,6,7,8,9,10,11,12",
        "FREQ=YEARLY;BYMONTH=1;BYMONTHDAY=5",
        "FREQ=YEARLY;BYDAY=1TU",
        "FREQ=YEARLY;BYMONTH=1;BYDAY=TU;BYSETPOS=1",
        "FREQ=WEEKLY;BYDAY=TU;BYSETPOS=1;BYHOUR=9;BYMINUTE=0;BYSECOND=0",
    ] {
        let file = read(&format!("DTSTART:20270105T090000\nRRULE:{rule}"), 0);
        assert!(file.events[0].recurrence.is_some() && file.notes.is_empty() && !file.events[0].first_only, "{rule}: {:?}", file.notes);
    }
}

/// The parts of a rule, as the property below puts them together.
#[derive(Clone, Debug)]
struct Parts {
    freq: &'static str,
    interval: i64,
    count: usize,
    days: Vec<(Option<i64>, Weekday)>,
    months: Vec<u8>,
    month_days: Vec<i64>,
    positions: Vec<i64>,
    week_start: Weekday,
}

impl Parts {
    fn text(&self) -> String {
        let mut out = format!("FREQ={};INTERVAL={};COUNT={};WKST={}", self.freq, self.interval, self.count, self.week_start.ical());
        let mut list = |name: &str, values: Vec<String>| {
            if !values.is_empty() {
                out.push_str(&format!(";{name}={}", values.join(",")));
            }
        };
        list("BYDAY", self.days.iter().map(|(n, day)| format!("{}{}", n.map(|n| n.to_string()).unwrap_or_default(), day.ical())).collect());
        list("BYMONTH", self.months.iter().map(u8::to_string).collect());
        list("BYMONTHDAY", self.month_days.iter().map(i64::to_string).collect());
        list("BYSETPOS", self.positions.iter().map(i64::to_string).collect());
        out
    }

    /// The days of the series, found the long way: every day of each period, asked of the rule.
    fn days(&self, start: Date) -> Vec<Date> {
        let mut out = vec![start];
        for p in 0..200 {
            let n = p * self.interval;
            let months = i32::try_from(n).unwrap();
            let (from, to) = match self.freq {
                "DAILY" => (start.add_days(n), start.add_days(n)),
                "WEEKLY" => (start.start_of_week(self.week_start).add_days(7 * n), start.start_of_week(self.week_start).add_days(7 * n + 6)),
                "MONTHLY" => (start.start_of_month().add_months(months), start.start_of_month().add_months(months).end_of_month()),
                _ => (d(start.year + months, 1, 1), d(start.year + months, 12, 31)),
            };
            let set: Vec<Date> = (0..=from.days_until(to)).map(|k| from.add_days(k)).filter(|day| self.picks(*day, start)).collect();
            let last = i64::try_from(set.len()).unwrap();
            let placed = |k: i64| self.positions.is_empty() || self.positions.contains(&(k + 1)) || self.positions.contains(&(k - last));
            out.extend((0i64..).zip(&set).filter(|(k, day)| placed(*k) && **day > start).map(|(_, day)| *day));
            if out.len() >= self.count {
                break;
            }
        }
        out.truncate(self.count);
        out
    }

    fn picks(&self, day: Date, start: Date) -> bool {
        let (number, length) = (i64::from(day.day), i64::from(day.end_of_month().day));
        let (year, whole) = (d(day.year, 1, 1).days_until(day), d(day.year, 1, 1).days_until(d(day.year, 12, 31)));
        let of_year = self.freq == "YEARLY" && self.months.is_empty();
        let (before, after) = if of_year { (year, whole - year) } else { (number - 1, length - number) };
        let on_weekday = self
            .days
            .iter()
            .any(|(n, weekday)| *weekday == day.weekday() && n.is_none_or(|n| if n > 0 { before / 7 + 1 == n } else { after / 7 + 1 == -n }));
        let on_day = self.month_days.contains(&number) || self.month_days.contains(&(number - length - 1));
        let free = self.days.is_empty() && self.month_days.is_empty();
        (self.months.is_empty() || self.months.contains(&day.month))
            && (self.days.is_empty() || on_weekday)
            && (self.month_days.is_empty() || on_day)
            && match self.freq {
                "WEEKLY" => !self.days.is_empty() || day.weekday() == start.weekday(),
                "MONTHLY" => !free || day.day == start.day,
                "YEARLY" => !free || (day.day == start.day && (!self.months.is_empty() || day.month == start.month)),
                _ => true,
            }
    }
}

fn parts() -> impl Strategy<Value = Parts> {
    let freq = proptest::sample::select(vec!["DAILY", "WEEKLY", "MONTHLY", "YEARLY"]);
    let weekdays = proptest::sample::subsequence(Weekday::ALL.to_vec(), 0..=3);
    let ordinals = proptest::option::weighted(0.6, proptest::sample::select(vec![1i64, 2, 3, 4, 5, -1, -2]));
    let few = |values: Vec<i64>| prop_oneof![4 => Just(Vec::new()), 2 => proptest::sample::subsequence(values.clone(), 1), 1 => proptest::sample::subsequence(values, 2..=3)];
    let month_days = prop_oneof![5 => few(vec![1, 15, 28, 29, 30, 31, -1, -2]), 1 => Just(vec![28, 29, 30]), 1 => Just(vec![28, 29])];
    let week_start = proptest::sample::select(Weekday::ALL.to_vec());
    (freq, 1i64..4, 1usize..12, weekdays, ordinals, few(vec![1, 2, 3, 12]), month_days, few(vec![1, 2, -1]), week_start).prop_map(
        |(freq, interval, count, days, ordinal, months, month_days, positions, week_start)| {
            let ordinal = ordinal.filter(|_| matches!(freq, "MONTHLY" | "YEARLY"));
            let days = days.into_iter().map(|day| (ordinal, day)).collect();
            let months = months.into_iter().map(|m| u8::try_from(m).unwrap()).collect();
            Parts { freq, interval, count, days, months, month_days, positions, week_start }
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]
    /// Whatever a rule says, the event is on the days it says, or on some of them (the first at
    /// least), and that is told; and written again it is on the same.
    #[test]
    fn an_event_is_on_the_days_of_its_rule_or_says_that_it_is_not(
        parts in parts(), month in prop_oneof![2 => Just(1u8), 2 => Just(2u8), 1 => 1u8..=12], day in prop_oneof![1 => 1u8..=31, 2 => 27u8..=31], year in 2023i32..2029,
    ) {
        let first = d(year, month, 1);
        let start = Date { day: day.min(first.end_of_month().day), ..first };
        let lines = format!("DTSTART:{}T090000\nRRULE:{}", start.iso().replace('-', ""), parts.text());
        let file = read(&lines, 0);
        let event = &file.events[0];
        // (A rule for a day that hardly any year has goes on past that, and past what `days` looks at.)
        let end = d(2200, 1, 1);
        let all = |event: &Event| -> Vec<Date> {
            event.occurrences(d(2000, 1, 1), end).into_iter().map(|o| o.start.date).collect()
        };
        let partly = event.recurrence.as_ref().is_some_and(|rule| rule.partly);
        prop_assert_eq!(file.notes.is_empty(), event.recurrence.is_some() && !partly);
        prop_assert_eq!(event.first_only, event.recurrence.is_none());
        let mut want = if event.recurrence.is_some() { parts.days(start) } else { vec![start] };
        want.retain(|day| *day < end);
        if partly {
            let here = all(event);
            prop_assert_eq!(here.first(), Some(&start), "{}", lines);
            want.retain(|day| here.contains(day));
        }
        prop_assert_eq!(all(event), want, "{}", lines);
        let zone = Zone::named("Europe/Berlin").unwrap();
        let text = write_in(&[event], &[], &WriteOptions::default(), Some(zone));
        let back = parse(&text, &|instant: Timestamp| zone.offset_at(instant));
        prop_assert_eq!(all(&back.events[0]), all(event), "{}", text);
        // (What is written is a rule of its own, all of whose days are kept.)
        let written = event.recurrence.clone().map(|rule| Recurrence { partly: false, ..rule });
        prop_assert_eq!(&back.events[0].recurrence, &written, "{}", text);
    }
}
