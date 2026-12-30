// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A reminder's Dismiss and Snooze for its server (#2860): what is kept of one, and how it is cut
//! to size.

use super::*;

const NOW: Timestamp = 1_800_000_000;

fn dismissed(remote: &str) -> ReminderAction {
    ReminderAction { account: 3, remote: remote.into(), at: NOW, ..Default::default() }
}

#[test]
fn tidy_cuts_what_came_from_outside_to_size() {
    let mut odd = ReminderAction {
        account: 3,
        action: ReminderDo::Dismiss,
        remote: "AAMk Event\r\nX-Header: 1".into(),
        series: format!("AAMk{}", "x".repeat(5_000)),
        occurrence: NOW,
        until: NOW + 99,
        at: NOW,
        error: format!("no\n{}", "x".repeat(2_000)),
        ..Default::default()
    };
    odd.tidy();
    assert!(odd.remote.is_empty() && odd.series.is_empty() && odd.occurrence == 0, "{odd:?}");
    assert_eq!(odd.until, 0, "a Dismiss has no time to come again");
    assert!(!odd.error.contains('\n') && odd.error.chars().count() <= 300);
    // A Snooze is a week at most.
    let mut long = ReminderAction { action: ReminderDo::Snooze, until: NOW + 30 * 86_400, ..dismissed("AAMkEvent=") };
    long.tidy();
    assert_eq!(long.until, NOW + MAX_SNOOZE);
    let mut negative = ReminderAction { action: ReminderDo::Snooze, until: -5, ..dismissed("AAMkEvent=") };
    negative.tidy();
    assert_eq!(negative.until, 0);
}
