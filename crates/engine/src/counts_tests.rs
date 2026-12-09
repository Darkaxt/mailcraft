// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The folder and account counts ([`crate::counts`]) say what the mailbox's own counting says,
//! and are counted once per change.

use std::sync::Arc;

use serde_json::json;

use crate::Session;
use crate::counts::FolderCounts;

const NOW: i64 = 1_791_993_600;

#[test]
fn the_counts_are_the_mailboxs_own_for_every_folder_and_account() {
    let mb = crate::sample::mailbox(NOW, 0);
    let counts = FolderCounts::of(&mb);
    assert!(mb.folders.iter().any(|f| mb.unread_count(f.id) > 0), "the sample has unread mail");
    for f in &mb.folders {
        assert_eq!((counts.total(f.id), counts.unread(f.id)), (mb.count(f.id), mb.unread_count(f.id)), "{}", f.name);
    }
    for a in &mb.accounts {
        let own = mb.messages.values().filter(|m| m.account == a.id);
        assert_eq!(counts.account(a.id).total, own.clone().count(), "{}", a.name);
        assert_eq!(counts.account(a.id).unread, own.filter(|m| !m.read).count(), "{}", a.name);
    }
    assert_eq!(counts.messages(), mb.messages.len());
    assert_eq!(counts.folder(0), Default::default(), "a folder of no id holds nothing");
}

#[test]
fn the_counts_are_shared_until_the_mailbox_changes_and_then_counted_again() {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let inbox = s.mailbox.inbox().unwrap();
    let first = s.folder_counts();
    assert!(Arc::ptr_eq(&first, &s.folder_counts()), "nothing changed: the same counts");
    let unread = first.unread(inbox);
    assert!(unread > 0);
    let id = s.mailbox.messages_in(inbox).find(|m| !m.read).map(|m| m.id).unwrap();
    s.run("mail.markRead", &json!({"id": id})).unwrap();
    let after = s.folder_counts();
    assert!(!Arc::ptr_eq(&first, &after), "a change: counted again");
    assert_eq!(after.unread(inbox), unread - 1);
    assert_eq!(after.total(inbox), first.total(inbox));
    // A change made outside a command (mail arriving) is noted by the window; the counts follow.
    s.mailbox.message_mut(id).unwrap().read = false;
    assert!(Arc::ptr_eq(&after, &s.folder_counts()), "not noted yet");
    s.mailbox_changed();
    assert_eq!(s.folder_counts().unread(inbox), unread);
}

/// The list built from the folders' own messages ([`crate::list::listing`] with the counts) is
/// the list a walk over every message builds, whatever is in view.
#[test]
fn the_list_built_from_a_folders_own_messages_is_the_list_a_walk_over_every_message_builds() {
    let mb = crate::sample::mailbox(NOW, 0);
    let sent = mb.folders.iter().find(|f| f.kind == mailcraft_model::FolderKind::Sent).map(|f| f.id).unwrap();
    let steps = [
        ("view.filter", json!({"value": "all"})),
        ("view.conversations", json!({"value": true})),
        ("folder.select", json!({"id": sent})),
        ("view.filter", json!({"value": "unread"})),
        ("view.search", json!({"query": "the", "scope": "everywhere"})),
        ("view.search", json!({"query": "the", "scope": "mailbox"})),
        ("view.search", json!({"query": "the", "scope": "subfolders"})),
        ("view.sort", json!({"by": "from"})),
    ];
    let mut listed = 0;
    for n in 1..=steps.len() {
        // Both sessions at the same view, by the same steps; one has counted, the other never.
        let mut counted = Session::at(mb.clone(), NOW, 0);
        let mut walk = Session::at(mb.clone(), NOW, 0);
        for (cmd, params) in steps.iter().take(n) {
            counted.run(cmd, params).unwrap();
            walk.run(cmd, params).unwrap();
        }
        walk.counts_cache = None;
        let built = counted.rows();
        assert!(counted.fresh_counts().is_some(), "step {n}: the rows were built from the counts");
        let walked = crate::list::rows(&walk);
        let shape = |rows: &[crate::list::Row]| rows.iter().map(|r| (r.id, r.members.clone(), r.others.clone(), r.group.clone())).collect::<Vec<_>>();
        assert_eq!(shape(&built), shape(&walked), "step {n}: {}", steps[n - 1].0);
        listed += built.len();
    }
    assert!(listed > 0, "the steps list something");
}
