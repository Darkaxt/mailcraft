// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use mailcraft_model::Mailbox;

use super::*;
use crate::Session;

fn facts(busy: Busy) -> CalendarFacts {
    CalendarFacts { focused: true, backstage: false, reachable: true, busy }
}

#[test]
fn a_session_with_no_account_to_ask_has_nothing_due_and_the_wish_to_ask_ends_with_the_look() {
    let mut s = Session::new(Mailbox::with_local_account("", ""));
    s.driver.calendar.due = true;
    let look = s.calendar_due(&facts(Busy::default()), 0.0);
    assert!(look.plans.is_empty() && look.dropped.is_empty() && look.may_ask);
    s.calendar_none_started(&look);
    assert!(!s.driver.calendar.due);
}

#[test]
fn a_look_that_is_not_enabled_or_that_waits_for_another_job_asks_for_nothing_and_does_not_ask_the_owner() {
    let mut s = Session::new(Mailbox::with_local_account("", ""));
    let off = CalendarFacts { reachable: false, ..facts(Busy::default()) };
    assert!(!s.calendar_due(&off, 0.0).may_ask);
    let busy = Busy { mail_run: true, ..Busy::default() };
    assert!(!s.calendar_due(&facts(busy), 0.0).may_ask);
}
