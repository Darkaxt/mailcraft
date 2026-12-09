// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The replied and forwarded marks (#154): an original is marked once its reply or forward has
//! gone (the server took it), not when Send is pressed; a reply that never went leaves no mark.

use mailcraft_model::sync::{FolderDelta, RemoteOp, SyncResult};
use mailcraft_model::{Address, FolderKind, Id, Message};
use serde_json::json;

use crate::Session;
use crate::cmd::account::sync_request;

/// A session with an IMAP account whose Inbox has one message from its server; the account's
/// and that message's ids.
fn imap() -> (Session, Id, Id) {
    let mut s = Session::empty();
    let a = s.run("account.add", &json!({"email": "ada@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    let original = Message {
        uid: 5,
        message_id: "plans@example.org".into(),
        subject: "Plans".into(),
        from: Address::new("Bo", "bo@example.org"),
        date: 100,
        ..Default::default()
    };
    let first = SyncResult {
        account: a,
        folders: vec![FolderDelta {
            id: None,
            remote: "INBOX".into(),
            kind: FolderKind::Inbox,
            uid_validity: 7,
            uid_seen: 5,
            new: vec![original],
            ..Default::default()
        }],
        ..Default::default()
    };
    s.run("sync.apply", &json!({"result": first})).unwrap();
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    let id = s.mailbox.messages_in(inbox).next().unwrap().id;
    (s, a, id)
}

/// Answers `original` (`mail.reply` or `mail.forward`) and presses Send: the queued message's id.
fn send(s: &mut Session, how: &str, original: Id) -> Id {
    s.run(how, &json!({"id": original})).unwrap();
    if how == "mail.forward" {
        s.run("compose.set", &json!({"to": "cy@example.org"})).unwrap();
    }
    let r = s.run("compose.send", &json!({})).unwrap();
    assert_eq!(r["queued"], true);
    r["id"].as_u64().unwrap()
}

fn sent(s: &mut Session, account: Id, ids: Vec<Id>) {
    s.run("sync.apply", &json!({"result": SyncResult { account, sent: ids, ..Default::default() }})).unwrap();
}

fn answered(s: &Session, id: Id) -> (bool, bool) {
    let m = s.mailbox.message(id).unwrap();
    (m.answered, m.forwarded)
}

/// Whether the next synchronisation sets `\Answered` on the server.
fn pushes_answered(s: &Session, account: Id) -> bool {
    sync_request(s, account).unwrap().ops.iter().any(|op| matches!(op, RemoteOp::Flags { uid: 5, answered: Some(true), .. }))
}

#[test]
fn an_imap_reply_marks_the_original_once_the_server_took_it_and_the_mark_goes_up_then() {
    let (mut s, a, original) = imap();
    let reply = send(&mut s, "mail.reply", original);
    assert_eq!(answered(&s, original), (false, false), "not when Send is pressed");
    assert!(!pushes_answered(&s, a), "nor is the server told yet");
    // A run that couldn't send it: it waits in the Outbox, and the original isn't marked.
    sent(&mut s, a, Vec::new());
    assert_eq!(answered(&s, original), (false, false));
    sent(&mut s, a, vec![reply]);
    assert_eq!(answered(&s, original), (true, false));
    assert!(s.mailbox.message(reply).unwrap().answers.is_none());
    assert!(pushes_answered(&s, a), "the server is told with the next run");
}

#[test]
fn an_imap_forward_marks_the_original_forwarded_once_sent() {
    let (mut s, a, original) = imap();
    let forward = send(&mut s, "mail.forward", original);
    assert_eq!(answered(&s, original), (false, false));
    sent(&mut s, a, vec![forward]);
    assert_eq!(answered(&s, original), (false, true));
}

#[test]
fn a_reply_deleted_or_moved_to_drafts_unsent_leaves_no_mark() {
    let (mut s, a, original) = imap();
    let reply = send(&mut s, "mail.reply", original);
    s.run("mail.delete", &json!({"ids": [reply]})).unwrap();
    sent(&mut s, a, Vec::new());
    assert_eq!(answered(&s, original), (false, false));
    let again = send(&mut s, "mail.reply", original);
    let drafts = s.mailbox.folder_of_kind(a, FolderKind::Drafts).unwrap();
    s.run("mail.move", &json!({"ids": [again], "folder": drafts})).unwrap();
    sent(&mut s, a, Vec::new());
    assert_eq!(answered(&s, original), (false, false));
    assert!(!pushes_answered(&s, a));
}
