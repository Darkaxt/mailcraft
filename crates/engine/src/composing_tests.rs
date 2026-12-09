// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Several messages being written at once (#286): each has an id, commands name it (`compose`)
//! or act on the current one, an agent names it once more than one is open, and each keeps its
//! own text undo, its "the owner changed this" mark (#577) and is saved first by itself (#470).

use mailcraft_model::FolderKind;
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::{CmdError, Session, sample};

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// Open a new message with `subject` and its text, as the owner: its id.
fn open(s: &mut Session, subject: &str) -> u64 {
    let id = run(s, "mail.new", json!({}))["compose"].as_u64().expect("mail.new answers the id of the message it opened");
    run(s, "compose.set", json!({"compose": id, "to": "ada@example.org", "subject": subject, "body": subject}));
    id
}

fn text(s: &Session, id: u64) -> String {
    s.composing_by_id(id).map(|c| c.body.text().to_plain()).unwrap_or_default()
}

fn drafts_with(s: &Session, subject: &str) -> usize {
    s.mailbox.messages.values().filter(|m| m.draft && m.subject == subject).count()
}

#[test]
fn two_are_open_at_once_and_the_last_opened_is_current() {
    let mut s = session();
    let first = open(&mut s, "First");
    let second = open(&mut s, "Second");
    assert_ne!(first, second);
    assert_eq!(s.composing_count(), 2);
    assert_eq!(s.compose_id(), Some(second));
    assert_eq!(s.compose.as_ref().unwrap().subject, "Second");
    // The first is still open as it was, and was saved to Drafts first, unasked, so that what
    // the owner wrote isn't only in memory while they write the other.
    let c = s.composing_by_id(first).unwrap();
    assert!(!c.dirty && c.subject == "First" && text(&s, first).contains("First"));
    assert_eq!(drafts_with(&s, "First"), 1);
    // Saved once: opening another while it has no new changes saves nothing again.
    assert!(s.show_compose(first));
    let steps = s.history.len();
    run(&mut s, "mail.new", json!({}));
    assert_eq!((drafts_with(&s, "First"), s.history.len()), (1, steps));
    run(&mut s, "compose.close", json!({"discard": true}));
    assert!(s.show_compose(second));
    // Replies, forwards and opened drafts open beside them too, each with an id of its own.
    let inbox = s.mailbox.folder_of_kind(s.mailbox.default_account().unwrap().id, FolderKind::Inbox).unwrap();
    let received = s.mailbox.messages.values().find(|m| m.folder == inbox && !m.draft && !m.unfetched && !m.incomplete).unwrap().id;
    let mut ids = vec![first, second];
    for (command, params) in
        [("mail.reply", json!({"id": received})), ("mail.replyAll", json!({"id": received})), ("mail.forward", json!({"id": received}))]
    {
        let id = run(&mut s, command, params)["compose"].as_u64().unwrap();
        assert!(!ids.contains(&id), "{command}");
        assert_eq!(s.compose_id(), Some(id), "{command}");
        ids.push(id);
    }
    assert_eq!(s.composing_count(), 5);
}

#[test]
fn a_command_acts_on_the_message_it_names_and_the_current_one_stays_current() {
    let mut s = session();
    let first = open(&mut s, "First");
    let second = open(&mut s, "Second");
    run(&mut s, "compose.set", json!({"compose": first, "subject": "First, again"}));
    run(&mut s, "compose.type", json!({"compose": first, "text": " typed"}));
    run(&mut s, "format.bold", json!({"compose": first, "from": 0, "to": 3}));
    run(&mut s, "compose.highImportance", json!({"compose": first}));
    assert_eq!(s.compose_id(), Some(second), "the named one isn't made current");
    let c = s.composing_by_id(first).unwrap();
    assert_eq!(c.subject, "First, again");
    assert!(text(&s, first).contains("typed"));
    assert_eq!(c.importance, mailcraft_model::Importance::High);
    let c = s.composing_by_id(second).unwrap();
    assert_eq!(c.subject, "Second");
    assert!(!text(&s, second).contains("typed"));
    assert_eq!(c.importance, mailcraft_model::Importance::Normal);
    // Without one, the current one.
    run(&mut s, "compose.set", json!({"subject": "Second, again"}));
    assert_eq!(s.compose.as_ref().unwrap().subject, "Second, again");
    assert_eq!(s.composing_by_id(first).unwrap().subject, "First, again");
    // The host makes another current (the reading pane's, or the window in front).
    assert!(s.show_compose(first));
    assert_eq!(s.compose.as_ref().unwrap().subject, "First, again");
    assert!(!s.show_compose(999));
}

#[test]
fn a_message_named_wrongly_is_refused_and_nothing_changes() {
    let mut s = session();
    let first = open(&mut s, "First");
    let second = open(&mut s, "Second");
    let before = (s.compose.clone(), s.composing.clone());
    for junk in [json!(null), json!("1"), json!(0), json!(-1), json!(1.5), json!([first]), json!({"id": first})] {
        let r = s.run("compose.set", &json!({"compose": junk, "subject": "Wrong"}));
        assert!(matches!(r, Err(CmdError::Params(_))), "{junk}: {r:?}");
    }
    let r = s.run("compose.set", &json!({"compose": 999, "subject": "Wrong"}));
    assert!(r.unwrap_err().to_string().contains("no message being written has the id 999"));
    assert_eq!((s.compose.clone(), s.composing.clone()), before);
    // A closed one is no longer there to name.
    run(&mut s, "compose.close", json!({"compose": first, "discard": true}));
    assert!(s.run("compose.set", &json!({"compose": first, "subject": "Gone"})).is_err());
    assert_eq!(s.compose_id(), Some(second));
}
