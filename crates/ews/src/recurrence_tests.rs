// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A series' rule on its way to an Exchange server and back (#2415): every rule the event form
//! makes comes back as the same days; one the schema can't say as it is is refused, never sent as
//! another series; and one read that the model can't keep whole is not kept as a rule at all.

use mailcraft_model::{Freq, Recurrence};
use mailcraft_time::{Date, Weekday};

use super::*;
use crate::reply::Reply;
use crate::soap::{MESSAGES, SOAP};

/// The rule a series with `recurrence` (a `t:Recurrence` element) as its rule is read with.
fn read_back(recurrence: &str) -> Option<Recurrence> {
    let body = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"{SOAP}\" xmlns:m=\"{MESSAGES}\" xmlns:t=\"{TYPES}\"><s:Body><m:FindItemResponse>\
         <m:ResponseMessages><m:FindItemResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode>\
         <m:RootFolder IncludesLastItemInRange=\"true\" TotalItemsInView=\"1\"><t:Items>\
         <t:CalendarItem><t:ItemId Id=\"s-1\" ChangeKey=\"k\"/><t:Start>2026-10-12T13:00:00Z</t:Start><t:End>2026-10-12T14:00:00Z</t:End>\
         <t:CalendarItemType>RecurringMaster</t:CalendarItemType>{recurrence}</t:CalendarItem>\
         </t:Items></m:RootFolder></m:FindItemResponseMessage></m:ResponseMessages></m:FindItemResponse></s:Body></s:Envelope>"
    );
    let reply = Reply::parse(body.as_bytes()).unwrap();
    let page = FindItems::new("folder", 0, 10).answer(&reply).unwrap();
    page.items.into_iter().next().unwrap().recurrence
}

fn rule(freq: Freq, interval: u32, by_day: &[Weekday], nth: Option<i8>) -> Recurrence {
    Recurrence { freq, interval, by_day: by_day.to_vec(), nth, ..Recurrence::default() }
}

const WEEKDAYS: [Weekday; 5] = [Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri];

/// The rules the event form makes, each with the day it starts on (the form counts a weekday of
/// the month from that day, and a weekly rule names at least the start's own day).
fn form_rules() -> Vec<(Recurrence, Date)> {
    let monday = Date { year: 2026, month: 10, day: 12 };
    let last_friday = Date { year: 2026, month: 10, day: 30 };
    let third_tuesday = Date { year: 2026, month: 10, day: 20 };
    let thirty_first = Date { year: 2026, month: 10, day: 31 };
    let mut rules = vec![
        (rule(Freq::Daily, 1, &[], None), monday),
        (rule(Freq::Daily, 3, &[], None), monday),
        (rule(Freq::Daily, 1, &WEEKDAYS, None), monday),
        (rule(Freq::Daily, 1, &[Weekday::Mon, Weekday::Thu], None), monday),
        (rule(Freq::Weekly, 1, &[Weekday::Mon], None), monday),
        (rule(Freq::Weekly, 1, &[Weekday::Mon, Weekday::Wed, Weekday::Fri], None), monday),
        (rule(Freq::Weekly, 2, &[Weekday::Mon, Weekday::Thu], None), monday),
        (rule(Freq::Weekly, 1, &[Weekday::Mon, Weekday::Sun], None), monday),
        (rule(Freq::Weekly, 2, &[Weekday::Sun], None), Date { year: 2026, month: 10, day: 18 }),
        (rule(Freq::Monthly, 1, &[], None), monday),
        (rule(Freq::Monthly, 2, &[], None), thirty_first),
        (rule(Freq::Monthly, 1, &[Weekday::Mon], Some(2)), monday),
        (rule(Freq::Monthly, 3, &[Weekday::Tue], Some(3)), third_tuesday),
        (rule(Freq::Monthly, 1, &[Weekday::Fri], Some(-1)), last_friday),
        (rule(Freq::Monthly, 1, &[Weekday::Fri], Some(4)), Date { year: 2026, month: 10, day: 23 }),
        (rule(Freq::Monthly, 1, &[Weekday::Thu], Some(1)), Date { year: 2026, month: 10, day: 1 }),
        (rule(Freq::Yearly, 1, &[], None), monday),
        (rule(Freq::Yearly, 1, &[Weekday::Fri], Some(-1)), last_friday),
        (rule(Freq::Yearly, 1, &[Weekday::Tue], Some(3)), third_tuesday),
    ];
    // Each of them with each way of ending.
    for (rule, first) in rules.clone() {
        rules.push((Recurrence { count: Some(10), ..rule.clone() }, first));
        rules.push((Recurrence { count: Some(999), ..rule.clone() }, first));
        rules.push((Recurrence { until: Some(Date { year: 2028, month: 3, day: 1 }), ..rule }, first));
    }
    rules
}

/// The days a rule falls on in the four years from `first`.
fn days(rule: &Recurrence, first: Date) -> Vec<Date> {
    rule.dates(first, first, first.add_days(4 * 366), &[])
}

#[test]
fn every_rule_the_form_makes_comes_back_as_the_same_days() {
    for (rule, first) in form_rules() {
        let written = recurrence_element(&rule, Some(first)).unwrap_or_else(|| panic!("{rule:?} is refused")).write();
        let read = read_back(&written).unwrap_or_else(|| panic!("{rule:?} read back as no rule: {written}"));
        assert_eq!(days(&read, first), days(&rule, first), "{rule:?}: {written}");
        // "Every weekday" goes as a week with those days in it, and comes back so; the rest
        // come back as they went.
        if rule.freq == Freq::Daily && !rule.by_day.is_empty() {
            assert_eq!((read.freq, read.interval, &read.by_day), (Freq::Weekly, 1, &rule.by_day), "{written}");
        } else {
            let mut expected = rule.clone();
            if expected.freq == Freq::Weekly && expected.by_day.is_empty() {
                expected.by_day = vec![first.weekday()];
            }
            assert_eq!(read, expected, "{written}");
        }
        // And what is read is written again as it was.
        assert_eq!(recurrence_element(&read, Some(first)).unwrap().write(), written, "{rule:?}");
    }
}

#[test]
fn a_rule_the_schema_cant_say_as_it_is_is_refused() {
    let monday = Date { year: 2026, month: 10, day: 12 };
    let refused = [
        // Every other day, on weekdays only.
        rule(Freq::Daily, 2, &WEEKDAYS, None),
        // The fifth Monday (the schema's index has no fifth).
        rule(Freq::Monthly, 1, &[Weekday::Mon], Some(5)),
        rule(Freq::Yearly, 1, &[Weekday::Mon], Some(5)),
        // Every other year (the yearly patterns have no interval).
        rule(Freq::Yearly, 2, &[], None),
        rule(Freq::Yearly, 3, &[Weekday::Mon], Some(2)),
        // The second Monday and the second Wednesday (a relative pattern counts one weekday).
        rule(Freq::Monthly, 1, &[Weekday::Mon, Weekday::Wed], Some(2)),
        // Every other week on Sunday and Monday: weeks are counted from Monday here.
        rule(Freq::Weekly, 2, &[Weekday::Sun, Weekday::Mon], None),
        // More days between than a server is told.
        rule(Freq::Daily, 1_000, &[], None),
        // More occurrences than a server is told, or none.
        Recurrence { count: Some(1_000), ..rule(Freq::Daily, 1, &[], None) },
        Recurrence { count: Some(0), ..rule(Freq::Daily, 1, &[], None) },
        // Both a count and a last day (a range ends one way).
        Recurrence { count: Some(10), until: Some(Date { year: 2026, month: 10, day: 14 }), ..rule(Freq::Daily, 1, &[], None) },
        // Every other week on Sunday, from a Monday: a week from Sunday has that Sunday in the
        // first week, one from Monday not.
        rule(Freq::Weekly, 2, &[Weekday::Sun], None),
    ];
    let counted_otherwise = [
        // Every other week on Monday and Sunday, in weeks from Sunday: what comes back is read as
        // weeks from Monday.
        Recurrence { week_start: Weekday::Sun, ..rule(Freq::Weekly, 2, &[Weekday::Sun, Weekday::Mon], None) },
        // From a Monday, which counts, every Tuesday: the server leaves the Monday out.
        Recurrence { start_counts: true, ..rule(Freq::Weekly, 1, &[Weekday::Tue], None) },
    ];
    for rule in refused.into_iter().chain(counted_otherwise) {
        assert!(recurrence_element(&rule, Some(monday)).is_none(), "{rule:?}");
        assert!(!repeat_kept(&rule, Some(monday)), "{rule:?}");
        let event = RemoteEvent { recurrence: Some(rule.clone()), series_day: Some(monday), ..RemoteEvent::default() };
        assert!(calendar_item(&event, "", None).is_none(), "{rule:?}");
        let fields = mailcraft_model::remote::EventFields {
            repeat: Some(mailcraft_model::remote::EventRepeat { rule: Some(rule.clone()), first: monday }),
            ..Default::default()
        };
        assert!(update_event(&fields, "e-1", "k-1", false, "").is_none(), "{rule:?}");
    }
}
