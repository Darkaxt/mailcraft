// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Leaving a message being written (#442): nobody who calls a command is asked, so a message
//! with changes that aren't saved goes to Drafts before a command closes it; an empty one is let
//! go of; and a save that fails leaves everything as it was. (A command that starts another
//! message opens it beside this one, which stays open, saved first: #286, `composing_tests`.)

use mailcraft_model::{FolderKind, Id};
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::{Session, sample};

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn drafts(s: &Session) -> Id {
    let account = s.mailbox.default_account().unwrap().id;
    s.mailbox.folder_of_kind(account, FolderKind::Drafts).unwrap()
}

fn drafts_count(s: &Session) -> usize {
    let d = drafts(s);
    s.mailbox.messages.values().filter(|m| m.folder == d).count()
}

/// A message of the Inbox that isn't a draft.
fn received(s: &Session) -> Id {
    let account = s.mailbox.default_account().unwrap().id;
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    s.mailbox.messages.values().find(|m| m.folder == inbox && !m.draft && !m.incomplete && !m.unfetched).unwrap().id
}

/// A message the owner has typed in.
fn written(s: &mut Session, subject: &str) {
    run(s, "mail.new", json!({}));
    run(s, "compose.set", json!({"to": "ada@example.org", "subject": subject, "body": "Half a thought"}));
    assert!(s.compose.as_ref().unwrap().dirty);
}

/// The draft in Drafts with `subject`.
fn draft_with(s: &Session, subject: &str) -> Option<Id> {
    let d = drafts(s);
    s.mailbox.messages.values().find(|m| m.folder == d && m.draft && m.subject == subject).map(|m| m.id)
}

/// Every command that closes the message being written, with its params.
fn leaving(_: &Session, _: Id) -> Vec<(&'static str, Value)> {
    vec![("compose.close", json!({}))]
}

/// A draft kept in Drafts to open, and the session with nothing being written.
fn with_a_draft() -> (Session, Id) {
    let mut s = session();
    written(&mut s, "Kept draft");
    run(&mut s, "compose.saveDraft", json!({}));
    run(&mut s, "compose.close", json!({}));
    let d = draft_with(&s, "Kept draft").unwrap();
    (s, d)
}

#[test]
fn a_new_message_with_only_its_signature_is_empty_and_closes_without_a_draft() {
    let (mut s, draft) = with_a_draft();
    for (id, params) in leaving(&s, draft) {
        run(&mut s, "mail.new", json!({}));
        let c = s.compose.as_ref().unwrap();
        assert!(c.signature.is_some(), "the sample account has a signature");
        assert!(!c.dirty, "nothing typed yet");
        let before = drafts_count(&s);
        run(&mut s, id, params);
        assert_eq!(drafts_count(&s), before, "{id}: an empty message is let go of, not kept");
    }
}

#[test]
fn a_new_message_given_its_recipients_and_subject_is_empty_too() {
    let mut s = session();
    run(&mut s, "mail.new", json!({"to": "ada@example.org", "subject": "Given", "body": "Given text"}));
    assert!(!s.compose.as_ref().unwrap().dirty);
    let before = drafts_count(&s);
    run(&mut s, "compose.close", json!({}));
    assert!(s.compose.is_none());
    assert_eq!(drafts_count(&s), before);
}

#[test]
fn a_reply_or_forward_just_opened_is_empty_and_closes_without_a_draft() {
    let (mut s, draft) = with_a_draft();
    let original = received(&s);
    for start in ["mail.reply", "mail.replyAll", "mail.forward", "mail.forwardAsAttachment"] {
        for (id, params) in leaving(&s, draft) {
            run(&mut s, start, json!({"id": original}));
            assert!(!s.compose.as_ref().unwrap().dirty, "{start}: only what it started with");
            let before = drafts_count(&s);
            run(&mut s, id, params);
            assert_eq!(drafts_count(&s), before, "{start} then {id}");
        }
    }
}
