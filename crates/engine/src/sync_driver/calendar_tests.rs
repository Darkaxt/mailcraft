// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use mailcraft_model::remote::{EventOp, EventsUpload};

use super::Pacing;
use super::calendar::*;

fn upload(n: usize) -> EventsUpload {
    EventsUpload { ops: (0..n).map(|_| EventOp::default()).collect(), ..Default::default() }
}

#[test]
fn coming_back_to_the_calendar_in_a_focused_window_asks_at_once() {
    let mut d = CalendarDriver::default();
    d.looked(true, false);
    assert!(!d.due, "not in front");
    d.looked(true, true);
    assert!(d.due, "switched to the calendar");
    d.due = false;
    d.looked(true, true);
    assert!(!d.due, "nothing came back");
    d.looked(false, true);
    d.looked(true, true);
    assert!(d.due, "the window came back to the front");
}

#[test]
fn a_change_goes_at_once_but_the_very_same_one_not_again_within_the_wait() {
    let mut d = CalendarDriver::default();
    assert!(d.quiet_over(1, 1, 0.0), "no quiet time");
    assert!(!d.quiet_over(1, 0, 1.0), "nothing waits");
    let up = upload(1);
    assert!(d.push_wanted(1, Some(&up), 0.0));
    assert!(!d.push_wanted(1, None, 0.0));
    d.sent_changes(1, &up, 0.0);
    assert!(!d.push_wanted(1, Some(&up), Pacing::CALENDAR.first_retry_ms - 1.0));
    assert!(d.push_wanted(1, Some(&up), Pacing::CALENDAR.first_retry_ms));
    assert!(d.push_wanted(1, Some(&upload(2)), 1.0), "another change is not the same");
    d.connected(1);
    assert!(d.push_wanted(1, Some(&up), 1.0), "Connect forgets what was sent");
}
