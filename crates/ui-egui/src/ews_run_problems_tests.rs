// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a Send/Receive of an Exchange server account said went wrong (a folder that came back, say)
//! stays in its problems once the run is over, until a whole run that has nothing to say (#3303):
//! for the first run and for one beside it. A run that only goes up says nothing of an online
//! archive's reads (#3486). Every name and id is invented.

use mailcraft_model::sync::{ChangeOutcome, EwsMailResult, FolderChange, FolderChangeDone, Shown};
use serde_json::json;

use crate::MailApp;
use crate::ews_push_lane_tests::{Pipes, account, app, piece, two_together};

const ADA: &str = "ada@example.org";
const BO: &str = "bo@example.org";

/// The piece that says the server kept the folder Clients, for the new item in it.
fn kept(account: u64, email: &str) -> EwsMailResult {
    let change = FolderChange::Delete { id: "F9".into(), shown: Shown::of("Clients", ["F9"], []) };
    EwsMailResult { changes: vec![FolderChangeDone { change, outcome: ChangeOutcome::NotShown { items: 1 } }], ..piece(account, email) }
}

fn whole(account: u64, email: &str) -> EwsMailResult {
    EwsMailResult { whole: true, partial: false, ..piece(account, email) }
}

fn bring(a: &mut MailApp, pipes: &Pipes, account: u64, pieces: Vec<EwsMailResult>) {
    for piece in pieces {
        pipes.lock().unwrap()[&account].send(piece).unwrap();
    }
    a.poll_sync();
}

fn says_it(a: &MailApp, account: u64) -> usize {
    a.account_problem_lines(account).iter().filter(|line| line.contains("The folder \"Clients\" wasn't deleted")).count()
}

#[test]
fn what_a_whole_run_said_stays_after_it_and_goes_with_the_next_silent_one() {
    let (mut a, _, pipes) = app();
    let ada = account(&mut a, ADA, "M1");
    // (Said by two runs one after the other, it is there once.)
    for _ in 0..2 {
        a.execute("ui.sync", json!({"account": ada})).unwrap();
        bring(&mut a, &pipes, ada, vec![kept(ada, ADA), whole(ada, ADA)]);
        assert!(!a.syncing());
        assert_eq!(says_it(&a, ada), 1, "{:?}", a.account_problem_lines(ada));
        assert!(a.has_sync_problems());
        assert!(a.session.sync_status.contains("wasn't deleted"), "{}", a.session.sync_status);
    }
    a.execute("ui.sync", json!({"account": ada})).unwrap();
    bring(&mut a, &pipes, ada, vec![whole(ada, ADA)]);
    assert_eq!(a.account_problem_lines(ada), [""; 0]);
    assert!(a.session.sync_status.starts_with("Up to date"), "{}", a.session.sync_status);
}

#[test]
fn what_a_run_beside_the_first_said_stays_after_it_too() {
    let (mut a, _, pipes, first, second) = two_together();
    bring(&mut a, &pipes, second, vec![kept(second, BO), whole(second, BO)]);
    assert!(a.extra_runs.is_empty());
    assert_eq!((says_it(&a, second), says_it(&a, first)), (1, 0));
}

/// A run that ends after its account was removed leaves nothing carried for it.
#[test]
fn a_run_that_ends_after_its_account_was_removed_carries_nothing() {
    let (mut a, jobs, pipes) = app();
    let ada = account(&mut a, ADA, "M1");
    a.session.driver.round.queue.push_back((ada, true));
    a.session.driver.round.push_only_next.insert(ada);
    a.auto_sync();
    assert_eq!(*jobs.lock().unwrap(), [(ada, true)]);
    bring(&mut a, &pipes, ada, vec![kept(ada, ADA)]);
    a.execute("account.remove", json!({"id": ada})).unwrap();
    bring(&mut a, &pipes, ada, vec![EwsMailResult { partial: false, ..piece(ada, ADA) }]);
    assert!(a.ews_carried.is_empty(), "{:?}", a.ews_carried);
}

/// Another mailbox opening leaves nothing carried (its account ids are other accounts).
#[test]
fn another_mailbox_opening_leaves_nothing_carried() {
    let (mut a, _, _) = app();
    let ada = account(&mut a, ADA, "M1");
    a.ews_carried.insert(ada, vec!["A carried line".into()]);
    a.forget_mail_runs();
    assert!(a.ews_carried.is_empty());
}
