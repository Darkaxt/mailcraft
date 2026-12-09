// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use mailcraft_model::sync::{FolderDelta, SyncResult};
use mailcraft_model::{Address, FolderKind, Id, Message};
use serde_json::json;

use super::*;
use crate::Session;

/// A session with an IMAP account; its id and its Inbox's.
fn session() -> (Session, Id, Id) {
    let mut s = Session::empty();
    let servers = json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}, "outgoing": {"host": "smtp.mail.example"}});
    let account = s.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    (s, account, inbox)
}

fn message(uid: u32, from: &str, subject: &str) -> Message {
    Message {
        uid,
        from: Address::new(from, "someone@sender.example"),
        subject: subject.into(),
        message_id: format!("{uid}.{from}@sender.example"),
        date: 1_700_000_000,
        ..Default::default()
    }
}

/// What the server says of its Inbox: these messages are new, and it has been read up to the last
/// and whole, as a run that ends well says.
fn inbox_delta(inbox: Id, messages: Vec<Message>) -> FolderDelta {
    let uid_seen = messages.iter().map(|m| m.uid).max().unwrap_or(0);
    FolderDelta {
        id: Some(inbox),
        remote: "INBOX".into(),
        kind: FolderKind::Inbox,
        uid_validity: 7,
        uid_seen,
        new: messages,
        complete: true,
        ..Default::default()
    }
}

fn apply(s: &mut Session, account: Id, folders: Vec<FolderDelta>) {
    s.run("sync.apply", &json!({"result": SyncResult { account, folders, ..Default::default() }})).unwrap();
}

fn subjects(found: &[Arrival]) -> Vec<&str> {
    found.iter().map(|a| a.subject.as_str()).collect()
}

/// An account whose Inbox has been read once: what the next run brings is new mail.
fn read_once() -> (Session, Id, Id) {
    let (mut s, account, inbox) = session();
    apply(&mut s, account, vec![inbox_delta(inbox, vec![message(1, "Old", "Already here")])]);
    (s, account, inbox)
}

#[test]
fn new_mail_in_an_inbox_read_before_arrives_with_its_sender_and_subject() {
    let (mut s, account, inbox) = read_once();
    let before = mark(&s.mailbox);
    apply(&mut s, account, vec![inbox_delta(inbox, vec![message(2, "Rowan Pike", "Lunch?"), message(3, "", "No name")])]);
    let found = arrivals(&s.mailbox, &before);
    assert_eq!(subjects(&found), ["Lunch?", "No name"]);
    assert_eq!(found[0].sender, "Rowan Pike");
    assert_eq!(found[1].sender, "someone@sender.example", "no name: the address");
    assert!(found.iter().all(|a| a.account == account && a.folder == inbox));
    // Asked again, with a mark taken after the run: nothing.
    assert!(arrivals(&s.mailbox, &mark(&s.mailbox)).is_empty());
}

#[test]
fn an_accounts_first_download_is_not_new_mail() {
    let (mut s, account, inbox) = session();
    let before = mark(&s.mailbox);
    apply(&mut s, account, vec![inbox_delta(inbox, vec![message(1, "A", "One"), message(2, "B", "Two")])]);
    assert!(arrivals(&s.mailbox, &before).is_empty());
    // Even when the first download comes in pieces: the mark is taken before the run.
    apply(&mut s, account, vec![inbox_delta(inbox, vec![message(3, "C", "Three")])]);
    assert!(arrivals(&s.mailbox, &before).is_empty());
}

#[test]
fn mail_a_rule_moves_out_of_the_inbox_is_not_new_mail() {
    let (mut s, account, inbox) = read_once();
    let receipts = s.mailbox.add_folder(account, None, "Receipts").unwrap();
    let rule = json!({"name": "Receipts", "conditions": [{"type": "subjectContains", "value": "receipt"}], "actions": [{"type": "moveTo", "value": receipts}]});
    s.run("rules.add", &rule).unwrap();
    let before = mark(&s.mailbox);
    apply(&mut s, account, vec![inbox_delta(inbox, vec![message(2, "Shop", "Your receipt"), message(3, "Rowan", "Hello")])]);
    assert_eq!(subjects(&arrivals(&s.mailbox, &before)), ["Hello"]);
}

#[test]
fn junk_and_other_folders_are_not_new_mail() {
    let (mut s, account, inbox) = read_once();
    let junk = s.mailbox.folder_of_kind(account, FolderKind::Junk).unwrap();
    let projects = s.mailbox.add_folder(account, None, "Projects").unwrap();
    // Both read from the server before.
    let other = |id: Id, remote: &str, kind: FolderKind, uid: u32, subject: &str| FolderDelta {
        id: Some(id),
        remote: remote.into(),
        kind,
        uid_validity: 3,
        uid_seen: uid,
        new: vec![message(uid, "X", subject)],
        ..Default::default()
    };
    apply(&mut s, account, vec![other(junk, "Junk", FolderKind::Junk, 1, "old junk"), other(projects, "Projects", FolderKind::Custom, 1, "old")]);
    let before = mark(&s.mailbox);
    apply(
        &mut s,
        account,
        vec![
            other(junk, "Junk", FolderKind::Junk, 2, "Win a prize"),
            other(projects, "Projects", FolderKind::Custom, 2, "Filed by the server"),
            inbox_delta(inbox, vec![message(5, "Rowan", "In the Inbox")]),
        ],
    );
    assert_eq!(subjects(&arrivals(&s.mailbox, &before)), ["In the Inbox"]);
    // A message moved by hand into Junk after it arrived is not new mail either.
    let before = mark(&s.mailbox);
    apply(&mut s, account, vec![inbox_delta(inbox, vec![message(6, "Spammer", "Moved away")])]);
    let id = s.mailbox.messages.values().find(|m| m.subject == "Moved away").unwrap().id;
    s.mailbox.move_message(id, junk).unwrap();
    assert!(arrivals(&s.mailbox, &before).is_empty());
}

#[test]
fn read_mail_drafts_and_mail_already_here_are_not_new_mail() {
    let (mut s, account, inbox) = read_once();
    let before = mark(&s.mailbox);
    let read = Message { read: true, ..message(2, "Seen", "Read on the phone") };
    apply(&mut s, account, vec![inbox_delta(inbox, vec![read])]);
    // A message moved into the Inbox by hand was here before the run.
    let local = s.mailbox.folder_of_kind(account, FolderKind::Drafts).unwrap();
    let draft = s.mailbox.add_message(Message { folder: local, subject: "draft".into(), draft: true, ..Default::default() }).unwrap();
    let before_move = mark(&s.mailbox);
    s.mailbox.move_message(draft, inbox).unwrap();
    assert!(arrivals(&s.mailbox, &before).iter().all(|a| a.subject != "Read on the phone"));
    assert!(arrivals(&s.mailbox, &before_move).is_empty());
}
