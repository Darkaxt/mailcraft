// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use mailcraft_i18n::Lang;
use mailcraft_model::Id;
use serde_json::json;

use super::tasks::*;
use super::{Busy, Permission, fingerprint};
use crate::Session;

const NOW: i64 = 1_790_000_000;

fn session() -> (Session, Id) {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let added = s.run("account.add", &json!({"email": "ada@example.org", "kind": "microsoft"})).unwrap();
    let id = added["id"].as_u64().unwrap();
    (s, id)
}

fn facts() -> TasksFacts {
    TasksFacts { reachable: true, running: false, busy: Busy::default() }
}

fn tokens(_: Id) -> Option<String> {
    Some("refresh".into())
}

fn answered(s: &mut Session, account: Id, came: &TasksCame<'_>) {
    let ran_for = s.mailbox.account(account).unwrap().clone();
    s.tasks_answered(account, 1_000.0, fingerprint("refresh"), &ran_for, Lang::English, came);
}

#[test]
fn nothing_is_due_while_the_host_cannot_or_something_else_goes_first() {
    let (mut s, a) = session();
    assert_eq!(s.tasks_due(&facts(), tokens, 1e6), vec![a]);
    assert!(s.tasks_due(&TasksFacts { reachable: false, ..facts() }, tokens, 1e6).is_empty());
    assert!(s.tasks_due(&TasksFacts { running: true, ..facts() }, tokens, 1e6).is_empty());
    let busy = Busy { signing_in: Some(a), ..Default::default() };
    assert!(s.tasks_due(&TasksFacts { busy, ..facts() }, tokens, 1e6).is_empty());
    // Another account's sign-in doesn't hold this one's to-dos (#1557).
    let busy = Busy { signing_in: Some(a + 1), ..Default::default() };
    assert_eq!(s.tasks_due(&TasksFacts { busy, ..facts() }, tokens, 1e6), vec![a]);
    // Asked for: not again until the refresh time.
    s.tasks_started(a, 1e6);
    assert!(s.tasks_due(&facts(), tokens, 1e6 + 1_000.0).is_empty());
}

#[test]
fn a_sign_in_that_does_not_cover_to_dos_asks_the_owner_and_holds_the_job() {
    let (mut s, a) = session();
    answered(&mut s, a, &TasksCame { consent_needed: true, ..Default::default() });
    assert_eq!(s.driver.tasks.perm.get(&a), Some(&Permission::Needed));
    assert_eq!(s.driver.tasks.to_ask(), Some(a));
    assert!(s.tasks_blocked(a, Some("refresh")) && s.tasks_held(a));
    assert!(s.tasks_due(&facts(), tokens, 1e9).is_empty());
    s.driver.tasks.asking(a);
    s.driver.tasks.unanswered(false);
    assert_eq!(s.driver.tasks.perm.get(&a), Some(&Permission::Declined), "not asked again by itself");
}
