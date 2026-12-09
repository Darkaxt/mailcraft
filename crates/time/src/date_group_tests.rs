// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Older mail by month and year (#929): what Outlook calls Older is split into the months of this
//! year before last month and then the years before.

use super::*;

fn d(y: i32, m: u8, day: u8) -> Date {
    Date::new(y, m, day).unwrap()
}

#[test]
fn older_mail_goes_by_month_this_year_and_by_year_before() {
    let today = d(2026, 11, 12);
    let by_month = |day| DateGroup::of_by_month(day, today, Weekday::Mon);
    // What isn't Older is as it was.
    for day in [today, d(2026, 11, 11), d(2026, 11, 2), d(2026, 10, 3)] {
        assert_eq!(by_month(day), DateGroup::of(day, today, Weekday::Mon), "{day:?}");
    }
    assert_eq!(by_month(d(2026, 9, 30)), DateGroup::Month(9));
    assert_eq!(by_month(d(2026, 1, 1)), DateGroup::Month(1));
    assert_eq!(by_month(d(2025, 12, 31)), DateGroup::Year(2025));
    assert_eq!(by_month(d(1999, 6, 1)), DateGroup::Year(1999));
    // In January, last month is last year's December, and what is older is a year.
    let january = d(2027, 1, 20);
    assert_eq!(DateGroup::of_by_month(d(2026, 12, 2), january, Weekday::Mon), DateGroup::LastMonth);
    assert_eq!(DateGroup::of_by_month(d(2026, 11, 2), january, Weekday::Mon), DateGroup::Year(2026));
}
