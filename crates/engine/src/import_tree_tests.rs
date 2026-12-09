// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! `file.importFolderTree` (#420): a tree of mbox files comes in as subfolders, found by their
//! bytes, within caps, and nothing in a name or a file can climb out or crash it.

use mailcraft_model::{AccountKind, FolderKind, Id};
use mailcraft_time::{Date, DateTime, Timestamp};
use serde_json::{Value, json};

use crate::Session;

fn now() -> Timestamp {
    DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0)
}

fn session() -> Session {
    Session::at(crate::sample::mailbox(now(), 0), now(), 0)
}

fn mbox(n: usize, tag: &str) -> Vec<u8> {
    let mut out = String::new();
    for i in 0..n {
        out.push_str(&format!(
            "From a@example.org Mon Oct 12 10:00:00 2026\nFrom: a@example.org\nTo: b@example.org\nSubject: {tag} {i}\nMessage-ID: <{tag}-{i}@example.org>\nDate: Mon, 12 Oct 2026 10:00:00 +0000\n\nBody {i}\n\n"
        ));
    }
    out.into_bytes()
}

fn b64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, sh) in [18u32, 12, 6, 0].into_iter().enumerate() {
            out.push(if i <= c.len() { T[((n >> sh) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn entry(path: &str, data: &[u8]) -> Value {
    json!({"path": path, "data": b64(data)})
}

fn tree() -> Vec<Value> {
    vec![
        entry("Mail/Inbox", &mbox(3, "in")),
        entry("Mail/Inbox.msf", b"// <!-- <mdb:mork:z v=\"1.4\"/> -->"),
        entry("Mail/Inbox.sbd/Receipts", &mbox(2, "rc")),
        entry("Mail/Inbox.sbd/Receipts.msf", b"junk"),
        entry("Mail/Sent.mbox", &mbox(1, "se")),
        entry("Mail/.lock", b""),
        entry("Mail/notes.txt", b"hello"),
    ]
}

fn folder_named(s: &Session, parent: Option<Id>, name: &str) -> Option<Id> {
    s.mailbox.folders.iter().find(|f| f.parent == parent && f.name == name && f.kind == FolderKind::Custom).map(|f| f.id)
}

#[test]
fn a_tree_comes_in_as_subfolders_under_one_new_folder() {
    let mut s = session();
    let before = s.mailbox.messages.len();
    let r = s.run("file.importFolderTree", &json!({"entries": tree(), "name": "Old mail"})).unwrap();
    assert_eq!(r["messages"], 6, "{r}");
    assert_eq!(r["skippedCount"], 4, "{r}");
    assert_eq!(s.mailbox.messages.len(), before + 6);
    let top = folder_named(&s, None, "Old mail").unwrap();
    let local = s.mailbox.folder(top).unwrap().account;
    assert_eq!(s.mailbox.account(local).unwrap().kind, AccountKind::Local);
    let mail = folder_named(&s, Some(top), "Mail").unwrap();
    let inbox = folder_named(&s, Some(mail), "Inbox").unwrap();
    assert_eq!(s.mailbox.count(inbox), 3);
    assert_eq!(s.mailbox.count(folder_named(&s, Some(inbox), "Receipts").unwrap()), 2);
    assert_eq!(s.mailbox.count(folder_named(&s, Some(mail), "Sent").unwrap()), 1);
    assert!(!s.mailbox.is_send_queue(top));
    // One undo step takes it all back.
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.mailbox.messages.len(), before);
    assert!(folder_named(&s, None, "Old mail").is_none());
}

#[test]
fn a_dry_run_changes_nothing_and_says_what_would_come() {
    let mut s = session();
    let before = s.mailbox.clone();
    let steps = s.history.len();
    let r = s.run("file.importFolderTree", &json!({"entries": tree(), "dryRun": true, "name": "X"})).unwrap();
    assert_eq!(r["dryRun"], true);
    assert_eq!(r["messages"], 6);
    assert_eq!(r["folders"].as_array().unwrap().len(), 3);
    assert!(s.mailbox == before);
    assert_eq!(s.history.len(), steps);
}

#[test]
fn a_second_import_adds_nothing_already_here() {
    let mut s = session();
    s.run("file.importFolderTree", &json!({"entries": tree(), "name": "Old mail"})).unwrap();
    let n = s.mailbox.messages.len();
    let r = s.run("file.importFolderTree", &json!({"entries": tree(), "name": "Old mail"})).unwrap();
    assert_eq!(r["messages"], 0);
    assert_eq!(r["duplicates"], 6);
    assert_eq!(s.mailbox.messages.len(), n);
    assert_eq!(s.mailbox.folders.iter().filter(|f| f.name == "Old mail").count(), 1);
}
