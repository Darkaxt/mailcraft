// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An agent's undo or redo that takes a message away asks for Delete, as `mail.delete` does for
//! the messages it deletes for good (#473).
//! A refused undo or redo leaves the undo and redo stacks as they were (#767).

use std::sync::Arc;

use mailcraft_model::{FolderKind, Id};
use serde_json::json;

use crate::Session;
use crate::agent::*;

fn sample() -> Session {
    Session::new(crate::sample::mailbox(1_791_993_600, 0))
}

/// A message and a folder other than the one it is in, in its account.
fn message_and_other_folder(s: &Session) -> (Id, Id) {
    let m = s.mailbox.messages.values().next().unwrap();
    let other = s.mailbox.folders.iter().find(|f| f.account == m.account && f.id != m.folder && f.kind != FolderKind::Deleted).unwrap().id;
    (m.id, other)
}

fn asks_delete(s: &Session, id: &str) -> bool {
    matches!(check(s, id, &json!({}), &[]), Verdict::Ask(Class::Delete, _))
}

fn eml(subject: &str) -> String {
    format!("From: Bo <bo@example.org>\nTo: ada@example.org\nSubject: {subject}\nMessage-ID: <{subject}@example.org>\n\nHello\n")
}

/// A message that came down after the step, which the undo leaves alone.
fn arrive(s: &mut Session) -> Id {
    let mut late = (**s.mailbox.messages.values().next().unwrap()).clone();
    late.id = s.mailbox.messages.keys().max().unwrap() + 1_000;
    late.subject = "Later".into();
    let id = late.id;
    s.mailbox.messages.insert(id, Arc::new(late));
    id
}

#[test]
fn undo_of_a_copy_asks_for_delete() {
    let mut s = sample();
    let (m, other) = message_and_other_folder(&s);
    s.run("mail.copy", &json!({"ids": [m], "folder": other})).unwrap();
    assert!(asks_delete(&s, "edit.undo"));
    assert_eq!(check(&s, "edit.undo", &json!({}), &[Class::Delete]), Verdict::Run);
    assert!(describe(&s, "edit.undo", &json!({})).contains("takes away 1 message"));
}

#[test]
fn undo_of_an_import_asks_for_delete_one_message_or_more() {
    let mut s = sample();
    s.run("file.import", &json!({"name": "in.eml", "data": crate::cmd::base64_encode(eml("Single").as_bytes())})).unwrap();
    assert!(asks_delete(&s, "edit.undo"));
    let mut s = sample();
    let mbox: String = ["One", "Two", "Three"].iter().map(|t| format!("From bo@example.org Mon Jan  1 00:00:00 2026\n{}\n", eml(t))).collect();
    let before = s.mailbox.messages.len();
    s.run("file.import", &json!({"name": "in.mbox", "data": crate::cmd::base64_encode(mbox.as_bytes())})).unwrap();
    assert!(s.mailbox.messages.len() >= before + 2);
    assert!(asks_delete(&s, "edit.undo"));
}

#[test]
fn redo_of_a_delete_for_good_asks_for_delete() {
    let mut s = sample();
    let (m, _) = message_and_other_folder(&s);
    s.run("mail.deletePermanently", &json!({"ids": [m]})).unwrap();
    assert!(s.mailbox.message(m).is_none());
    assert!(s.undo());
    assert!(asks_delete(&s, "edit.redo"));
    assert_eq!(check(&s, "edit.redo", &json!({}), &[Class::Delete]), Verdict::Run);
}

#[test]
fn undo_of_a_flag_a_move_and_a_delete_into_deleted_items_stays_safe() {
    let mut s = sample();
    let (m, other) = message_and_other_folder(&s);
    s.run("mail.flag", &json!({"ids": [m]})).unwrap();
    assert_eq!(check(&s, "edit.undo", &json!({}), &[]), Verdict::Run);
    s.run("mail.move", &json!({"ids": [m], "folder": other})).unwrap();
    assert_eq!(check(&s, "edit.undo", &json!({}), &[]), Verdict::Run);
    s.run("mail.delete", &json!({"ids": [m]})).unwrap();
    assert!(s.mailbox.message(m).is_some());
    assert_eq!(check(&s, "edit.undo", &json!({}), &[]), Verdict::Run);
    assert!(s.undo());
    assert_eq!(check(&s, "edit.redo", &json!({}), &[]), Verdict::Run);
}

#[test]
fn mail_that_arrived_after_the_step_is_not_taken_away() {
    let mut s = sample();
    let (m, _) = message_and_other_folder(&s);
    s.run("mail.flag", &json!({"ids": [m]})).unwrap();
    let late = arrive(&mut s);
    assert_eq!(check(&s, "edit.undo", &json!({}), &[]), Verdict::Run);
    assert!(s.undo());
    assert!(s.mailbox.message(late).is_some());
}

#[test]
fn a_copy_is_asked_about_beside_untouched_mail_of_another_account() {
    let mut s = sample();
    let (m, other) = message_and_other_folder(&s);
    let mut elsewhere = (**s.mailbox.messages.get(&m).unwrap()).clone();
    elsewhere.id = s.mailbox.messages.keys().max().unwrap() + 1_000;
    elsewhere.account = elsewhere.account.wrapping_add(77);
    let kept = elsewhere.id;
    s.mailbox.messages.insert(kept, Arc::new(elsewhere));
    s.run("mail.copy", &json!({"ids": [m], "folder": other})).unwrap();
    assert!(asks_delete(&s, "edit.undo"));
    assert!(s.undo());
    assert!(s.mailbox.message(kept).is_some(), "the other account's message stays");
}

#[test]
fn a_step_that_takes_mail_and_reverts_account_metadata_needs_delete() {
    let mut s = sample();
    let (m, other) = message_and_other_folder(&s);
    s.run("mail.copy", &json!({"ids": [m], "folder": other})).unwrap();
    assert!(describe(&s, "edit.undo", &json!({})).contains("takes away 1 message"));
    if let Some(step) = s.history.last_mut() {
        step.mailbox.accounts.pop();
    }
    assert!(s.undo_takes_mail(false));
    assert!(matches!(check(&s, "edit.undo", &json!({}), &[]), Verdict::Ask(Class::Delete, _)));
    let d = describe(&s, "edit.undo", &json!({}));
    assert!(d.contains("takes away"), "{d}");
}

/// The accounts changed since the last step, by no step of their own: undoing it puts them back.
fn accounts_changed_since(s: &mut Session) {
    if let Some(a) = s.mailbox.accounts.first_mut() {
        a.name.push_str(" (renamed)");
    }
}

fn subject(s: &Session, id: Id) -> String {
    format!("\u{201c}{}\u{201d}", s.mailbox.message(id).unwrap().subject.trim())
}

#[test]
fn a_step_that_reverts_account_metadata_and_takes_mail_only_needs_delete() {
    // Account metadata is reversible; taking away the copied message needs Delete.
    let mut s = sample();
    let (m, other) = message_and_other_folder(&s);
    s.run("mail.copy", &json!({"ids": [m], "folder": other})).unwrap();
    accounts_changed_since(&mut s);
    assert!(matches!(check(&s, "edit.undo", &json!({}), &[]), Verdict::Ask(Class::Delete, _)));
    assert!(also(&s, "edit.undo", &json!({}), Class::Delete).is_empty());
    assert_eq!(answered(&s, "edit.undo", &json!({}), &[], Class::Delete), Verdict::Run);
    assert!(matches!(check(&s, "edit.undo", &json!({}), &[Class::Accounts]), Verdict::Ask(Class::Delete, _)));
    assert_eq!(answered(&s, "edit.undo", &json!({}), &[Class::Accounts], Class::Delete), Verdict::Run);
    assert_eq!(check(&s, "edit.undo", &json!({}), &[Class::Accounts, Class::Delete]), Verdict::Run);
    // The destructive grant alone covers the actual effect.
    let before = s.mailbox.messages.len();
    s.agent = Some(vec![Class::Delete]);
    let r = s.run("edit.undo", &json!({}));
    s.agent = None;
    r.unwrap();
    assert_eq!(s.mailbox.messages.len(), before - 1);
    assert!(!s.mailbox.accounts.iter().any(|a| a.name.ends_with(" (renamed)")));
}

#[test]
fn a_redo_that_reverts_account_metadata_and_deletes_for_good_needs_delete() {
    let mut s = sample();
    let (m, _) = message_and_other_folder(&s);
    s.run("mail.deletePermanently", &json!({"ids": [m]})).unwrap();
    assert!(s.undo());
    accounts_changed_since(&mut s);
    assert!(matches!(check(&s, "edit.redo", &json!({}), &[]), Verdict::Ask(Class::Delete, _)));
    assert!(also(&s, "edit.redo", &json!({}), Class::Delete).is_empty());
    assert!(describe(&s, "edit.redo", &json!({})).contains("takes away 1 message"));
    assert!(matches!(check(&s, "edit.redo", &json!({}), &[Class::Accounts]), Verdict::Ask(Class::Delete, _)));
}
