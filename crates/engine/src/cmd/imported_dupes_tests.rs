// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Mail brought in twice (#1401): an import leaves out what the folder holds already, mail meant
//! for a server's folder stays on this computer, and the clean-up removes only the local copies of
//! mail its server has.

use mailcraft_model::sync::{FolderDelta, SyncResult};
use mailcraft_model::{Address, FolderKind, Id, Mailbox, Message};
use serde_json::{Value, json};

use crate::Session;
use crate::cmd::account::sync_request;

fn mail(n: u32) -> Message {
    Message {
        message_id: format!("m{n}@example.org"),
        subject: format!("Plans {n}"),
        from: Address::new("Bo", "bo@example.org"),
        to: vec![Address::new("Cy", "cy@example.org")],
        date: 1_700_000_000 + i64::from(n) * 60,
        ..Default::default()
    }
}

/// An IMAP account whose Inbox holds three messages from its server (UIDs 1 to 3).
fn imap() -> (Session, Id, Id) {
    let mut s = Session::empty();
    let a = s.run("account.add", &json!({"email": "ada@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    let new: Vec<Message> = (1..=3).map(|n| Message { uid: n, ..mail(n) }).collect();
    let delta = FolderDelta { id: None, remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 7, uid_seen: 3, new, ..Default::default() };
    s.run("sync.apply", &json!({"result": SyncResult { account: a, folders: vec![delta], ..Default::default() }})).unwrap();
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    (s, a, inbox)
}

fn export(s: &mut Session, folder: Id) -> String {
    let r = s.run("file.exportFolder", &json!({"id": folder})).unwrap();
    r["data"].as_str().unwrap().to_string()
}

fn import(s: &mut Session, data: &str, folder: Id) -> Value {
    s.run("file.import", &json!({"name": "folder.mbox", "data": data, "folder": folder})).unwrap()
}

#[test]
fn a_folder_exported_and_imported_twice_is_not_doubled() {
    let mut s = Session::new(Mailbox::with_local_account("", ""));
    let inbox = s.mailbox.inbox().unwrap();
    for n in 1..=4 {
        s.mailbox.add_message(Message { folder: inbox, ..mail(n) }).unwrap();
    }
    let data = export(&mut s, inbox);
    let before = s.mailbox.messages.len();
    for _ in 0..2 {
        let r = import(&mut s, &data, inbox);
        assert_eq!(r["messages"], 0);
        assert_eq!(r["already"], 4);
        assert_eq!(r["local"], false);
    }
    assert_eq!(s.mailbox.messages.len(), before);
}

#[test]
fn a_message_without_a_message_id_is_always_imported() {
    let mut s = Session::new(Mailbox::with_local_account("", ""));
    let inbox = s.mailbox.inbox().unwrap();
    let eml = "From: Bo <bo@example.org>\nTo: cy@example.org\nSubject: No id\nDate: Tue, 14 Nov 2023 22:13:20 +0000\n\nHello\n";
    let data = crate::cmd::base64_encode(eml.as_bytes());
    for _ in 0..2 {
        let r = s.run("file.import", &json!({"name": "a.eml", "data": data, "folder": inbox})).unwrap();
        assert_eq!(r["messages"], 1);
        assert_eq!(r["already"], 0);
    }
    assert_eq!(s.mailbox.messages_in(inbox).count(), 2);
}

#[test]
fn the_same_message_id_with_another_subject_is_another_message() {
    let mut s = Session::new(Mailbox::with_local_account("", ""));
    let inbox = s.mailbox.inbox().unwrap();
    s.mailbox.add_message(Message { folder: inbox, ..mail(1) }).unwrap();
    let mut other = mail(1);
    other.subject = "Something else".into();
    let other = mailcraft_mime_model::write(&other, &mailcraft_mime_model::WriteOptions::default());
    let r = s.run("file.import", &json!({"name": "a.eml", "data": crate::cmd::base64_encode(&other), "folder": inbox})).unwrap();
    assert_eq!(r["messages"], 1);
}

#[test]
fn an_import_into_an_imap_folder_lands_in_imported_and_nothing_goes_to_the_server() {
    let (mut s, a, inbox) = imap();
    // The folder's own export, handed back: the server's mail is in the mailbox already, so not
    // even the first import copies it (the tester's case).
    let own = export(&mut s, inbox);
    let first = import(&mut s, &own, inbox);
    assert_eq!((first["messages"].as_u64(), first["already"].as_u64()), (Some(0), Some(3)), "{first}");
    assert_eq!(s.mailbox.messages.len(), 3);
    // Mail the mailbox hasn't got.
    let others: Vec<Message> = (4..=6).map(mail).collect();
    let refs: Vec<&Message> = others.iter().collect();
    let data = crate::cmd::base64_encode(&mailcraft_mime_model::write_mbox(&refs, &Default::default()));
    let r = import(&mut s, &data, inbox);
    assert_eq!(r["local"], true);
    assert_eq!(r["account"], "imap");
    assert_eq!(r["messages"], 3);
    let imported = r["folder"].as_u64().unwrap();
    assert_ne!(imported, inbox);
    let local = s.mailbox.local_account();
    assert_eq!(s.mailbox.folder(imported).unwrap().account, local, "a folder on this computer");
    assert_eq!(s.mailbox.messages_in(inbox).count(), 3, "the server's folder is as it was");
    // Again: nothing more.
    let again = import(&mut s, &data, inbox);
    assert_eq!(again["messages"], 0);
    assert_eq!(again["already"], 3);
    assert_eq!(s.mailbox.messages_in(imported).count(), 3);
    // Nothing for the next Send/Receive to tell the server.
    let req = sync_request(&s, a).unwrap();
    assert!(req.ops.is_empty() && req.places.is_empty() && req.outbox.is_empty(), "nothing is sent to the IMAP server");
    assert!(s.mailbox.pending.is_empty() && s.mailbox.queued.is_empty());
}
