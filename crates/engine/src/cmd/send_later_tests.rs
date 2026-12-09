// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Send later and Undo Send (#950). Invented people and servers.

use mailcraft_model::{FolderKind, Id, Mailbox};
use serde_json::json;

use super::*;
use crate::cmd::account::sync_request;

const T0: i64 = 1_800_000_000;

/// An IMAP account in a session whose clock stands at `T0`.
fn imap() -> (Session, Id) {
    let mut s = Session::at(Mailbox::with_local_account("", ""), T0, 0);
    let a = s
        .run("account.add", &json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}, "outgoing": {"host": "smtp.mail.example", "port": 587, "security": "starttls"}}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    (s, a)
}

fn write(s: &mut Session, a: Id, subject: &str) {
    s.run("mail.new", &json!({"to": "maya@lumen.example", "subject": subject, "body": "Hello", "account": a})).unwrap();
}

/// Writes and sends `subject` to be delivered `after` seconds from now: its id.
fn send_after(s: &mut Session, a: Id, subject: &str, after: i64) -> Id {
    write(s, a, subject);
    s.run("compose.sendLater", &json!({"at": T0 + after})).unwrap()["id"].as_u64().unwrap()
}

fn to_send(s: &Session, a: Id) -> Vec<Id> {
    sync_request(s, a).unwrap().outbox.iter().map(|m| m.id).collect()
}

fn at(s: &mut Session, now: i64) {
    s.clock.now = Some(now);
}

#[test]
fn a_delayed_message_waits_in_the_outbox_until_its_time() {
    let (mut s, a) = imap();
    let id = send_after(&mut s, a, "Later", 3600);
    let outbox = s.mailbox.folder_of_kind(a, FolderKind::Outbox).unwrap();
    assert_eq!(s.mailbox.message(id).unwrap().folder, outbox);
    assert_eq!(s.mailbox.message(id).unwrap().send_at, Some(T0 + 3600));
    assert_eq!(s.mailbox.message(id).unwrap().date, T0 + 3600, "dated the time it goes, so the same octets go at every run");
    assert!(to_send(&s, a).is_empty(), "not before its time");
    assert_eq!(crate::sync_driver::round::waiting_to_go(&s, a), 0, "and it doesn't ask for a run");
    at(&mut s, T0 + 3599);
    assert!(to_send(&s, a).is_empty());
    at(&mut s, T0 + 3600);
    assert_eq!(to_send(&s, a), vec![id], "due at its time");
    assert_eq!(crate::sync_driver::round::waiting_to_go(&s, a), 1);
}

#[test]
fn a_message_sent_without_a_time_goes_at_the_next_run() {
    let (mut s, a) = imap();
    write(&mut s, a, "Now");
    let id = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(s.mailbox.message(id).unwrap().send_at, None);
    assert_eq!(to_send(&s, a), vec![id]);
}

#[test]
fn delay_delivery_is_kept_on_the_message_being_written_and_sends_with_it() {
    let (mut s, a) = imap();
    write(&mut s, a, "Delayed");
    assert_eq!(s.run("compose.delay", &json!({"at": T0 + 600})).unwrap()["sendAt"], T0 + 600);
    assert_eq!(s.compose.as_ref().unwrap().send_at, Some(T0 + 600));
    // Kept with its draft, and read back from it.
    s.run("compose.saveDraft", &json!({})).unwrap();
    let draft = s.compose.as_ref().unwrap().draft.unwrap();
    assert_eq!(s.mailbox.message(draft).unwrap().send_at, Some(T0 + 600));
    s.run("compose.close", &json!({})).unwrap();
    s.run("mail.editDraft", &json!({"id": draft})).unwrap();
    assert_eq!(s.compose.as_ref().unwrap().send_at, Some(T0 + 600));
    let id = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(s.mailbox.message(id).unwrap().send_at, Some(T0 + 600));
    assert!(to_send(&s, a).is_empty());
    // Taking the delay off.
    write(&mut s, a, "Again");
    s.run("compose.delay", &json!({"at": T0 + 600})).unwrap();
    s.run("compose.delay", &json!({"at": null})).unwrap();
    assert_eq!(s.compose.as_ref().unwrap().send_at, None);
}

#[test]
fn a_time_that_has_passed_by_the_time_of_send_is_no_delay() {
    let (mut s, a) = imap();
    write(&mut s, a, "Stale");
    s.run("compose.delay", &json!({"at": T0 + 60})).unwrap();
    at(&mut s, T0 + 120);
    let id = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(s.mailbox.message(id).unwrap().send_at, None);
    assert_eq!(to_send(&s, a), vec![id]);
}

#[test]
fn a_cancelled_message_goes_back_to_drafts_and_never_goes() {
    let (mut s, a) = imap();
    let id = send_after(&mut s, a, "Cancel me", 600);
    let drafts = s.mailbox.folder_of_kind(a, FolderKind::Drafts).unwrap();
    assert_eq!(s.run("mail.cancelSend", &json!({"id": id})).unwrap()["draft"], true);
    let m = s.mailbox.message(id).unwrap();
    assert_eq!((m.folder, m.draft), (drafts, true));
    at(&mut s, T0 + 10_000);
    assert!(to_send(&s, a).is_empty(), "long past its time, nothing goes");
    // It isn't in the Outbox any more, so it can't be cancelled or changed again.
    assert!(s.run("mail.cancelSend", &json!({"id": id})).is_err());
    assert!(s.run("mail.setSendTime", &json!({"id": id, "at": T0 + 20_000})).is_err());
}

#[test]
fn changing_the_send_time_moves_it_and_null_lets_it_go() {
    let (mut s, a) = imap();
    let id = send_after(&mut s, a, "Move me", 600);
    s.run("mail.setSendTime", &json!({"id": id, "at": T0 + 7200})).unwrap();
    at(&mut s, T0 + 600);
    assert!(to_send(&s, a).is_empty(), "the old time no longer counts");
    assert_eq!(s.mailbox.message(id).unwrap().date, T0 + 7200);
    s.run("mail.setSendTime", &json!({"id": id, "at": null})).unwrap();
    assert_eq!(to_send(&s, a), vec![id]);
}

#[test]
fn changing_and_cancelling_are_undo_steps() {
    let (mut s, a) = imap();
    let id = send_after(&mut s, a, "Undo me", 600);
    s.run("mail.setSendTime", &json!({"id": id, "at": T0 + 900})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.mailbox.message(id).unwrap().send_at, Some(T0 + 600));
    s.run("mail.cancelSend", &json!({"id": id})).unwrap();
    let outbox = s.mailbox.folder_of_kind(a, FolderKind::Outbox).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    let m = s.mailbox.message(id).unwrap();
    assert_eq!((m.folder, m.send_at), (outbox, Some(T0 + 600)), "back in the Outbox with its time");
    s.run("edit.redo", &json!({})).unwrap();
    assert_ne!(s.mailbox.message(id).unwrap().folder, outbox);
}
