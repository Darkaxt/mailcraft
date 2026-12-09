// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Snooze (#949) as each kind of account's server hears of it: the folder and the move go up as
//! any new folder and any move do, and the return is a move back. IMAP is looked at in the
//! operations of a Send/Receive request, Microsoft Graph and an Exchange server in their
//! requests with answers made by hand; a JMAP account's server, which isn't told of moves yet,
//! refuses it. (Against the stand-ins themselves: the apps' flow tests.)

use mailcraft_model::sync::{FolderDelta, RemoteOp, SyncResult};
use mailcraft_model::{FolderKind, Id, Message};
use serde_json::json;

use super::account::{apply_sync, sync_request};
use super::graph_up::tests::NOW;
use crate::{Clock, Session};

fn at(s: &mut Session, now: i64) {
    s.clock = Clock { now: Some(now), offset: Some(0), zone: None };
}

/// An IMAP account whose Inbox follows "INBOX" and holds "Kickoff" (UID 5), the server having
/// listed it: the session, the account, the Inbox and the message.
fn imap() -> (Session, Id, Id, Id) {
    let mut s = Session::empty();
    let servers = json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}, "outgoing": {"host": "smtp.mail.example"}});
    let account = s.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    let kickoff = Message { uid: 5, subject: "Kickoff".into(), message_id: "kickoff@mail.example".into(), date: 100, ..Default::default() };
    let folder =
        FolderDelta { remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 7, uid_seen: 5, new: vec![kickoff], ..Default::default() };
    apply_sync(&mut s, SyncResult { account, folders: vec![folder], ..Default::default() }).unwrap();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let message = s.mailbox.messages_in(inbox).next().map(|m| m.id).unwrap();
    at(&mut s, NOW);
    (s, account, inbox, message)
}

fn imap_ops(s: &Session, account: Id) -> Vec<RemoteOp> {
    sync_request(s, account).unwrap().ops
}

#[test]
fn an_imap_server_is_told_to_make_the_folder_and_move_the_message_and_then_to_move_it_back() {
    let (mut s, account, inbox, m) = imap();
    s.run("mail.snooze", &json!({"ids": [m], "until": NOW + 600})).unwrap();
    let snoozed = s.mailbox.snoozed_folder(account).unwrap();
    assert_eq!(
        imap_ops(&s, account),
        [RemoteOp::Move {
            message: m,
            from: "INBOX".into(),
            uid: 5,
            to: String::new(),
            to_folder: snoozed,
            create: vec!["Snoozed".into()],
            message_id: "kickoff@mail.example".into()
        }]
    );
    // The server did it: the folder is its mailbox now, and the message has a UID there.
    s.mailbox.pending.clear();
    s.mailbox.folder_mut(snoozed).unwrap().remote = "Snoozed".into();
    s.mailbox.folder_mut(snoozed).unwrap().uid_validity = 3;
    s.mailbox.message_mut(m).unwrap().uid = 1;
    // Return at the time: a move back, to the folder it came from.
    at(&mut s, NOW + 600);
    assert_eq!(s.run("mail.returnDue", &json!({})).unwrap()["returned"], json!([m]));
    assert_eq!(
        imap_ops(&s, account),
        [RemoteOp::Move {
            message: m,
            from: "Snoozed".into(),
            uid: 1,
            to: "INBOX".into(),
            to_folder: inbox,
            create: vec![],
            message_id: String::new()
        }]
    );
}

#[test]
fn snoozed_and_returned_before_the_server_heard_nothing_goes_up() {
    let (mut s, account, inbox, m) = imap();
    s.run("mail.snooze", &json!({"ids": [m], "until": NOW + 600})).unwrap();
    s.run("mail.unsnooze", &json!({"ids": [m]})).unwrap();
    assert_eq!(s.mailbox.message(m).unwrap().folder, inbox);
    assert_eq!(imap_ops(&s, account), []);
}
