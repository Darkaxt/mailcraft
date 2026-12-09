// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use mailcraft_model::Id;
use serde_json::json;

use super::Busy;
use super::auto_replies::*;
use crate::Session;

const NOW: i64 = 1_790_000_000;
const MINUTE: f64 = 60_000.0;

fn session() -> (Session, Id) {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let added = s.run("account.add", &json!({"email": "ada@example.org", "kind": "microsoft"})).unwrap();
    let id = added["id"].as_u64().unwrap();
    (s, id)
}

fn facts() -> RepliesFacts {
    RepliesFacts { reachable: true, running: false, busy: Busy::default() }
}

fn tokens(_: Id) -> Option<String> {
    Some("refresh".into())
}

#[test]
fn a_read_is_due_at_first_then_every_quarter_of_an_hour() {
    let (mut s, a) = session();
    assert_eq!(s.auto_replies_due(&facts(), tokens, 0.0).plans, vec![RepliesPlan { account: a, change: None }]);
    s.auto_replies_started(a, 0.0);
    assert!(s.auto_replies_due(&facts(), tokens, 14.0 * MINUTE).plans.is_empty());
    assert_eq!(s.auto_replies_due(&facts(), tokens, 15.0 * MINUTE).plans.len(), 1);
}

#[test]
fn nothing_is_due_while_the_host_cannot_or_something_else_goes_first() {
    let (mut s, a) = session();
    assert!(s.auto_replies_due(&RepliesFacts { reachable: false, ..facts() }, tokens, 0.0).plans.is_empty());
    assert!(s.auto_replies_due(&RepliesFacts { running: true, ..facts() }, tokens, 0.0).plans.is_empty());
    for busy in [
        Busy { signing_in: Some(a), ..Default::default() },
        Busy { mail_run: true, ..Default::default() },
        Busy { graph: true, ..Default::default() },
        Busy { calendar: true, ..Default::default() },
        Busy { tasks: true, ..Default::default() },
        Busy { rules: true, ..Default::default() },
    ] {
        assert!(s.auto_replies_due(&RepliesFacts { busy, ..facts() }, tokens, 0.0).plans.is_empty(), "{busy:?}");
    }
    // A Send/Receive that is only waiting its turn doesn't hold it back, nor another account's
    // sign-in (#1557).
    assert_eq!(s.auto_replies_due(&RepliesFacts { busy: Busy { queued: true, ..Default::default() }, ..facts() }, tokens, 0.0).plans.len(), 1);
    let other = Busy { signing_in: Some(a + 1), ..Default::default() };
    assert_eq!(s.auto_replies_due(&RepliesFacts { busy: other, ..facts() }, tokens, 0.0).plans.len(), 1);
}
