// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The mailboxes of a server as the folders of the engine: roles, names, ids, the tree and its limits.

use serde_json::json;

use super::*;

fn answer(list: Vec<Value>) -> Value {
    json!({"accountId": "A1", "state": "1", "list": list, "notFound": []})
}

fn mailbox(id: &str, name: &str, parent: Option<&str>, role: Option<&str>) -> Value {
    json!({"id": id, "name": name, "parentId": parent, "role": role, "totalEmails": 4, "unreadEmails": 1})
}

#[test]
fn a_role_gives_the_folder_its_kind_and_a_view_is_left_out() {
    let list = vec![
        mailbox("a", "Inbox", None, Some("inbox")),
        mailbox("b", "Sent Mail", None, Some("sent")),
        mailbox("c", "Notes", None, Some("drafts")),
        mailbox("d", "Bin", None, Some("trash")),
        mailbox("e", "Spam", None, Some("junk")),
        mailbox("f", "Old", None, Some("archive")),
        mailbox("g", "Mine", None, None),
        mailbox("h", "Odd", None, Some("snoozed")),
        mailbox("i", "Shouting", None, Some("INBOX")),
        mailbox("j", "Every message", None, Some("all")),
        mailbox("k", "Starred", None, Some("flagged")),
        mailbox("l", "Worth reading", None, Some("important")),
        mailbox("m", "Followed", None, Some("subscribed")),
        mailbox("n", "Empty role", None, Some("")),
        json!({"id": "o", "name": "No role at all"}),
    ];
    let listing = listing(&answer(list)).unwrap();
    let kinds: Vec<(&str, FolderKind)> = listing.folders.iter().map(|f| (f.id.as_str(), f.kind)).collect();
    assert_eq!(
        kinds,
        [
            ("a", FolderKind::Inbox),
            ("b", FolderKind::Sent),
            ("c", FolderKind::Drafts),
            ("d", FolderKind::Deleted),
            ("e", FolderKind::Junk),
            ("f", FolderKind::Archive),
            ("g", FolderKind::Custom),
            ("h", FolderKind::Custom),
            // (Roles are lower case in the standard; a server that shouts is understood, and one Inbox is enough.)
            ("i", FolderKind::Custom),
            ("n", FolderKind::Custom),
            ("o", FolderKind::Custom),
        ]
    );
    assert!(listing.complete, "views are not mailboxes the server is missing from the list");
    assert_eq!(listing.folders.iter().map(|f| (f.total, f.unread)).next(), Some((4, 1)));
}
