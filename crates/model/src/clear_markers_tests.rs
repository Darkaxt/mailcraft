// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The markers of clear copies a mailbox file keeps looking for (#1116), as a file read in and an
//! account removed leave them (#2432). Every name is invented.

use crate::sync::{ClearMarker, MAX_CLEAR_MARKERS};
use crate::*;

fn marker(n: usize) -> String {
    format!("mailcraft-draft-ab12cd34ef567890-7-{n:x}")
}

fn kept(account: Id, n: usize) -> ClearMarker {
    ClearMarker { account, marker: marker(n), until: 1_900_000_000, told: false }
}

/// A mailbox with two accounts: the mailbox and both ids.
fn two_accounts() -> (Mailbox, Id, Id) {
    let mut mb = Mailbox::with_local_account("Ada Lovelace", "ada@example.org");
    let ada = mb.accounts[0].id;
    let bob = mb.add_account(Account { email: "bob@example.org".into(), ..Default::default() });
    (mb, ada, bob)
}

fn read_back(mb: &Mailbox) -> Mailbox {
    crate::load_limit::from_json(&serde_json::to_vec(mb).unwrap(), usize::MAX).unwrap()
}

/// A file holding many more markers than adding one ever leaves keeps the newest, as adding them
/// would have, and says it tidied them.
#[test]
fn a_file_with_more_markers_than_the_cap_keeps_the_newest() {
    let (mut mb, ada, _) = two_accounts();
    mb.clear_markers = (0..10_000).map(|n| kept(ada, n)).collect();
    let mut mb = read_back(&mb);
    let fixed = mb.repair();
    assert_eq!(mb.clear_markers.len(), MAX_CLEAR_MARKERS);
    let newest: Vec<String> = (10_000 - MAX_CLEAR_MARKERS..10_000).map(marker).collect();
    assert_eq!(mb.clear_markers.iter().map(|c| c.marker.clone()).collect::<Vec<_>>(), newest);
    assert!(fixed.iter().any(|f| f.contains("clear copies")), "{fixed:?}");
    // (Once tidied, nothing more to say.)
    assert!(!mb.repair().iter().any(|f| f.contains("clear copies")));
}

/// Removing an account takes its markers, and those of a shared mailbox opened with it: nothing
/// looks for them again, and they would hold places another account's markers need.
#[test]
fn removing_an_account_takes_its_markers() {
    let (mut mb, ada, bob) = two_accounts();
    let shared = mb.add_account(Account { email: "team@example.org".into(), shared_of: Some(bob), ..Default::default() });
    mb.clear_markers = vec![kept(bob, 1), kept(ada, 1), kept(shared, 1), kept(bob, 2)];
    mb.remove_account(bob).unwrap();
    assert_eq!(mb.clear_markers, vec![kept(ada, 1)]);
}
