// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Saving to Drafts and closing needs no consent; discarding the owner's unsaved work still
//! asks (#494). A message only the agent changed goes to Drafts on close, headless too,
//! as #442 made it. A command that starts another
//! message opens it beside the owner's, which stays as it is (#286).

use mailcraft_model::{FolderKind, Id};
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::agent::{Access, Class, Verdict, answered, check, classify, describe, needs_owner};
use crate::{Session, sample};

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// Run as an agent's command runs (`Session::agent`), allowed nothing in advance.
fn as_agent(s: &mut Session, id: &str, params: Value) -> Value {
    s.agent = Some(Vec::new());
    let r = s.run(id, &params);
    s.agent = None;
    r.unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// The owner has typed in a new message and not saved it.
fn writing() -> Session {
    let mut s = session();
    run(&mut s, "mail.new", json!({}));
    run(&mut s, "compose.set", json!({"to": "ada@example.org", "subject": "Mine", "body": "Half a thought"}));
    assert!(s.compose.as_ref().unwrap().dirty);
    s
}

/// A received message of the Inbox.
fn received(s: &Session) -> Id {
    let account = s.mailbox.default_account().unwrap().id;
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    s.mailbox.messages.values().find(|m| m.folder == inbox && !m.draft && !m.incomplete && !m.unfetched).unwrap().id
}

/// A draft in Drafts.
fn a_draft(s: &Session) -> Id {
    let account = s.mailbox.default_account().unwrap().id;
    let drafts = s.mailbox.folder_of_kind(account, FolderKind::Drafts).unwrap();
    s.mailbox.messages.values().find(|m| m.folder == drafts && m.draft).unwrap().id
}

/// A contact with an address to write to.
fn a_contact(s: &Session) -> Id {
    s.mailbox.contacts.values().find(|c| c.address().is_some()).unwrap().id
}

/// The draft in Drafts with `subject`.
fn draft_with(s: &Session, subject: &str) -> Option<Id> {
    s.mailbox.messages.values().find(|m| m.draft && m.subject == subject).map(|m| m.id)
}

/// The commands that close the message being written.
fn leaving(_: &Session) -> Vec<(&'static str, Value)> {
    vec![("compose.close", json!({}))]
}

/// The commands that start another message beside it.
fn starting(s: &Session) -> Vec<(&'static str, Value)> {
    let other = received(s);
    vec![
        ("mail.new", json!({})),
        ("mail.reply", json!({"id": other})),
        ("mail.replyAll", json!({"id": other})),
        ("mail.forward", json!({"id": other})),
        ("mail.forwardAsAttachment", json!({"id": other})),
        ("mail.editDraft", json!({"id": a_draft(s)})),
        ("people.email", json!({"id": a_contact(s)})),
    ]
}

fn with_discard(mut v: Value) -> Value {
    v["discard"] = json!(true);
    v
}

#[test]
fn an_agent_that_throws_the_owners_message_away_is_asked() {
    let s = writing();
    for (id, params) in leaving(&s) {
        let params = with_discard(params);
        assert_eq!(classify(&s, id, &params), Access::Asked(Class::Delete), "{id} {params}");
    }
}

#[test]
fn an_agent_can_save_and_close_the_owners_message_without_extra_consent() {
    let s = writing();
    for (id, params) in leaving(&s) {
        assert_eq!(classify(&s, id, &params), Access::Safe, "{id} {params}: the message is retained in Drafts");
    }
}

#[test]
fn the_question_names_the_owners_message_and_what_becomes_of_it() {
    let s = writing();
    for (id, params) in leaving(&s) {
        assert_eq!(classify(&s, id, &params), Access::Safe, "{id}");
        let kept = describe(&s, id, &params);
        assert!(kept.contains("\u{201c}Mine\u{201d}") && kept.contains("goes to Drafts first"), "{id}: {kept}");
        let lost = describe(&s, id, &with_discard(params));
        assert!(lost.contains("\u{201c}Mine\u{201d}") && lost.contains("without saving what the owner wrote"), "{id}: {lost}");
    }
    assert!(describe(&s, "compose.close", &json!({})).starts_with("close the message"));
    // Starting another message takes nothing of the owner's: nobody is asked (#286).
    for (id, params) in starting(&s) {
        assert_eq!(classify(&s, id, &params), Access::Safe, "{id}");
        assert_eq!(classify(&s, id, &with_discard(params)), Access::Safe, "{id}");
    }
}

#[test]
fn what_an_agent_wrote_itself_is_its_own_to_leave() {
    let mut s = session();
    as_agent(&mut s, "mail.new", json!({}));
    as_agent(&mut s, "compose.set", json!({"subject": "The agent's", "body": "Written by the agent"}));
    let c = s.compose.as_ref().unwrap();
    assert!(c.dirty && !c.owner_changed);
    for (id, params) in leaving(&s) {
        assert_eq!(classify(&s, id, &params), Access::Safe, "{id}");
        // Throwing it away needs the owner, as it did (#442), who may allow it in advance.
        let params = with_discard(params);
        assert_eq!(classify(&s, id, &params), Access::Owner(Class::Delete), "{id}");
        assert_eq!(check(&s, id, &params, &[Class::Delete]), Verdict::Run, "{id}");
    }
    // It goes to Drafts first, as before.
    as_agent(&mut s, "compose.close", json!({}));
    assert!(draft_with(&s, "The agent's").is_some());
}

#[test]
fn the_owners_change_makes_it_theirs_until_it_is_closed() {
    let mut s = session();
    as_agent(&mut s, "mail.new", json!({}));
    as_agent(&mut s, "compose.set", json!({"subject": "Both", "body": "By the agent"}));
    // A command of the owner's that doesn't change the message leaves it the agent's.
    let other = received(&s);
    run(&mut s, "mail.select", json!({"id": other}));
    assert_eq!(classify(&s, "compose.close", &json!({})), Access::Safe);
    run(&mut s, "compose.type", json!({"text": "and the owner "}));
    assert_eq!(classify(&s, "compose.close", &json!({})), Access::Safe);
    // Saved, by the owner or by the window's own saving every few minutes, it is still theirs.
    run(&mut s, "compose.saveDraft", json!({}));
    assert_eq!(classify(&s, "compose.close", &json!({})), Access::Safe);
    // What the agent does after that doesn't make it the agent's (and it can't change what is
    // written in it, #577).
    s.agent = Some(Vec::new());
    assert!(s.run("compose.set", &json!({"body": "More by the agent"})).is_err());
    s.agent = None;
    as_agent(&mut s, "compose.saveDraft", json!({}));
    assert_eq!(classify(&s, "compose.close", &json!({})), Access::Safe);
    // Closed, the next message is nobody's until somebody writes in it.
    run(&mut s, "compose.close", json!({}));
    as_agent(&mut s, "mail.new", json!({}));
    assert_eq!(classify(&s, "compose.close", &json!({})), Access::Safe);
}

#[test]
fn a_saved_draft_can_be_closed_without_an_extra_question() {
    let mut s = writing();
    as_agent(&mut s, "compose.saveDraft", json!({}));
    assert!(!s.compose.as_ref().unwrap().dirty);
    let everything = Class::ALL.to_vec();
    for (id, params) in leaving(&s) {
        assert_eq!(check(&s, id, &params, &everything), Verdict::Run, "{id}");
        // Nothing unsaved is lost with `discard`: it stays in Drafts, and that is what is said.
        let params = with_discard(params);
        assert_eq!(check(&s, id, &params, &everything), Verdict::Run, "{id}");
        assert!(describe(&s, id, &params).contains("stays in Drafts as it was last saved"), "{id}");
    }
}

#[test]
fn discard_and_another_mailbox_ask_the_owner_whatever_is_allowed() {
    let s = writing();
    let everything = Class::ALL.to_vec();
    // Discard throws it away, and its draft.
    assert_eq!(classify(&s, "compose.discard", &json!({})), Access::Asked(Class::Delete));
    assert!(matches!(check(&s, "compose.discard", &json!({}), &everything), Verdict::Ask(Class::Delete, _)));
    assert!(describe(&s, "compose.discard", &json!({})).contains("\u{201c}Mine\u{201d} that the owner is writing"));
    assert_eq!(answered(&s, "compose.discard", &json!({}), &[], Class::Delete), Verdict::Run);
    // Another mailbox in view closes it, what isn't saved of it saved to Drafts first (#470), or
    // let go of when the agent says so.
    for (id, params) in [("file.new", json!({})), ("file.open", json!({"name": "other.mailcraft", "data": ""}))] {
        assert_eq!(classify(&s, id, &params), Access::Asked(Class::Delete), "{id}");
        match check(&s, id, &params, &everything) {
            Verdict::Ask(Class::Delete, what) => assert!(
                what.contains("\u{201c}Mine\u{201d}") && what.ends_with("all unsaved mailbox changes, including Drafts, are discarded"),
                "{id}: {what}"
            ),
            other => panic!("{id}: {other:?}"),
        }
        let mut discard = params.clone();
        discard["discard"] = json!(true);
        match check(&s, id, &discard, &everything) {
            Verdict::Ask(Class::Delete, what) => {
                assert!(
                    what.contains("\u{201c}Mine\u{201d}") && what.ends_with("all unsaved mailbox changes, including Drafts, are discarded"),
                    "{id}: {what}"
                )
            }
            other => panic!("{id}: {other:?}"),
        }
    }
    // Saved to Drafts in memory, but no durable mailbox: replacing it still loses it.
    let mut saved = writing();
    saved.run("compose.saveDraft", &json!({})).unwrap();
    match check(&saved, "file.new", &json!({}), &everything) {
        Verdict::Ask(Class::Delete, what) => {
            assert!(what.contains("\u{201c}Mine\u{201d}") && what.contains("including Drafts, are discarded"), "{what}")
        }
        other => panic!("{other:?}"),
    }
    // An appointment's window with changes that aren't saved, as the window names it.
    let unsaved = json!({"unsaved": {"form": "appointment", "title": "Lunch"}});
    assert!(
        matches!(check(&s, "ui.closeWindow", &unsaved, &everything), Verdict::Ask(Class::Delete, what) if what == "close the appointment \u{201c}Lunch\u{201d} without saving the changes made in it")
    );
    // As #442 had them, for what the owner didn't write in.
    let mut s = session();
    as_agent(&mut s, "mail.new", json!({}));
    as_agent(&mut s, "compose.set", json!({"subject": "The agent's"}));
    assert_eq!(classify(&s, "compose.discard", &json!({})), Access::Owner(Class::Delete));
    assert_eq!(check(&s, "compose.discard", &json!({}), &[Class::Delete]), Verdict::Run);
    assert_eq!(classify(&s, "file.new", &json!({})), Access::Owner(Class::Delete));
    assert_eq!(classify(&s, "ui.closeWindow", &json!({})), Access::Safe);
}

#[test]
fn saving_and_closing_needs_no_grant_but_discard_still_needs_the_owner() {
    let s = writing();
    assert_eq!(Class::parse("leave"), None);
    let everything = Class::ALL.to_vec();
    for (id, params) in leaving(&s) {
        assert_eq!(check(&s, id, &params, &everything), Verdict::Run, "{id}");
        assert_eq!(answered(&s, id, &params, &[], Class::Leave), Verdict::Run, "{id}");
        // Nor throw it away: `--allow delete` is for mail, never for what the owner wrote.
        let params = with_discard(params);
        assert!(matches!(check(&s, id, &params, &everything), Verdict::Ask(Class::Delete, _)), "{id}");
        assert_eq!(answered(&s, id, &params, &[], Class::Delete), Verdict::Run, "{id}");
        assert!(matches!(answered(&s, id, &params, &everything, Class::Leave), Verdict::Ask(Class::Delete, _)), "{id}");
    }
    // Asked every time: whatever the class, no `--allow` is offered as a way round it.
    let asked = needs_owner("compose.discard", Class::Delete, true, "throw away the message");
    assert!(asked.contains("no `--allow` lets an agent do it") && !asked.contains("--allow delete"), "{asked}");
    let refusal = needs_owner("compose.close", Class::Leave, false, "close the message");
    assert!(!refusal.contains("mcp --allow") && refusal.contains("every time"), "{refusal}");
}
