// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A send an Exchange server turns away (Send As denied) may leave what it was given in its
//! Drafts. That copy, listed, is the message held in the Outbox, taken by its Message-ID: never a
//! second message beside it, in Drafts, that the owner finds again in Outlook as a stuck draft.

use mailcraft_model::sync::{EwsMailResult, EwsMessagePage, GraphMessage, SEND_AS_DENIED, SendDone, SendOutcome, ServerMessage};
use mailcraft_model::{Address, FolderKind, Id};
use serde_json::json;

use super::up_tests::{piece, setup, took};
use super::{apply_ews_mail, ews_mail_request};
use crate::Session;

/// A reply to `original`, queued in the Outbox and offered to a run: its id and Message-ID.
fn queued(s: &mut Session, account: Id, original: Id) -> (Id, String) {
    s.run("mail.reply", &json!({"id": original})).unwrap();
    s.run("compose.set", &json!({"body": "Here is the list."})).unwrap();
    let id = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
    assert!(ews_mail_request(s, account, false).unwrap().sends.iter().any(|send| send.message == id), "it waits in the Outbox to be sent");
    let message_id = s.mailbox.message(id).unwrap().message_id.clone();
    assert!(!message_id.is_empty());
    (id, message_id)
}

/// The run that sent `message` is answered with `outcome`.
fn answered(s: &mut Session, account: Id, message: Id, outcome: SendOutcome) {
    let done = SendDone { message, outcome, ..Default::default() };
    took(s, account, EwsMailResult { sent: vec![done], partial: true, ..piece(account) });
}

fn denied() -> SendOutcome {
    SendOutcome::Held { lost: false, why: SEND_AS_DENIED.to_string() }
}

/// What the server lists in Drafts (`F3`) for `message_id`, under `server_id`.
fn copy_in_drafts(message_id: &str, server_id: &str) -> GraphMessage {
    GraphMessage {
        server: ServerMessage { id: server_id.into(), folder: "F3".into(), change_key: "CK".into(), ..Default::default() },
        message_id: message_id.to_string(),
        subject: "RE: Kickoff".into(),
        from: Address::new("Ada", "ada@example.org"),
        to: vec![Address::new("Zoe", "zoe@example.org")],
        draft: Some(true),
        sent: 2_000,
        received: 2_000,
        ..Default::default()
    }
}

/// A run lists those copies in Drafts, afresh.
fn drafts_listing(s: &mut Session, account: Id, copies: Vec<GraphMessage>) {
    let page = EwsMessagePage { folder: "F3".into(), messages: copies, afresh: true, last: true, state: "S3".into(), ..Default::default() };
    apply_ews_mail(s, EwsMailResult { pages: vec![page], partial: true, ..piece(account) }).unwrap();
}

/// Every message of this mailbox with `message_id`.
fn with_id<'a>(s: &'a Session, message_id: &str) -> Vec<&'a mailcraft_model::Message> {
    s.mailbox.messages.values().map(AsRef::as_ref).filter(|m| m.message_id == message_id).collect()
}

fn in_drafts(s: &Session, account: Id) -> usize {
    let drafts = s.mailbox.folder_of_kind(account, FolderKind::Drafts).unwrap();
    s.mailbox.messages_in(drafts).count()
}

#[test]
fn the_copy_a_server_keeps_in_drafts_of_a_send_it_refused_is_the_message_held_not_a_second_one() {
    let (mut s, account, original, _) = setup();
    let (id, message_id) = queued(&mut s, account, original);
    answered(&mut s, account, id, denied());
    let outbox = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
    assert!(!s.mailbox.message(id).unwrap().held.is_empty(), "held, with what the server said");

    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1")]);

    let same = with_id(&s, &message_id);
    assert_eq!(same.len(), 1, "one message, not the held one and a draft beside it");
    let m = same[0];
    assert_eq!((m.id, m.folder, m.draft), (id, outbox, false), "the one held in the Outbox");
    assert!(!m.held.is_empty(), "still held");
    assert_eq!(m.server.as_ref().map(|server| server.id.as_str()), Some("D1"), "it knows the server's copy by its id");
    assert_eq!(in_drafts(&s, account), 0, "nothing in Drafts here");

    // Listed afresh again (a listing begun over, which marks what was there gone first): the same
    // message, still in the Outbox, not moved to Drafts where Send Again could not reach it.
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1")]);
    let same = with_id(&s, &message_id);
    assert_eq!(same.len(), 1);
    assert_eq!((same[0].id, same[0].folder), (id, outbox), "still in the Outbox");
    assert!(!same[0].held.is_empty(), "still held");
    assert_eq!(in_drafts(&s, account), 0);
    // And it is still offered when the owner sends it again.
    s.run("mail.sendAgain", &json!({"id": id})).unwrap();
    assert!(ews_mail_request(&s, account, false).unwrap().sends.iter().any(|send| send.message == id));
}

#[test]
fn sent_again_it_goes_naming_the_servers_copy_to_take_away_once_it_has_gone() {
    let (mut s, account, original, _) = setup();
    let (id, message_id) = queued(&mut s, account, original);
    answered(&mut s, account, id, denied());
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1")]);

    // Held, nothing is offered; Send Again puts it back, and it goes as the owner's message (not as
    // mail the server put in the Outbox), naming the copy to take away.
    assert!(ews_mail_request(&s, account, false).unwrap().sends.is_empty());
    s.run("mail.sendAgain", &json!({"id": id})).unwrap();
    let sends = ews_mail_request(&s, account, false).unwrap().sends;
    let send = sends.iter().find(|send| send.message == id).expect("offered again");
    assert_eq!(send.draft.as_ref().map(|draft| draft.id.as_str()), Some("D1"), "the copy in Drafts goes once the send is clear");
    assert!(send.mime.is_some(), "as its MIME, as every message of an Exchange account");
}

#[test]
fn a_second_refused_send_and_its_second_copy_are_still_the_one_message() {
    let (mut s, account, original, _) = setup();
    let (id, message_id) = queued(&mut s, account, original);
    answered(&mut s, account, id, denied());
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1")]);

    // Sent again, refused again: the server keeps another copy, under another id.
    s.run("mail.sendAgain", &json!({"id": id})).unwrap();
    assert!(ews_mail_request(&s, account, false).unwrap().sends.iter().any(|send| send.message == id));
    answered(&mut s, account, id, denied());
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1"), copy_in_drafts(&message_id, "D2")]);

    let same = with_id(&s, &message_id);
    assert_eq!(same.len(), 1, "one message however many copies the server kept");
    assert_eq!(same[0].id, id);
    assert_eq!(same[0].server.as_ref().map(|server| server.id.as_str()), Some("D1"), "the copy it knows");
    assert_eq!(in_drafts(&s, account), 0);
    // Listed once more, the same.
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1"), copy_in_drafts(&message_id, "D2")]);
    assert_eq!(with_id(&s, &message_id).len(), 1);
}

/// The copy as the owner left it after changing it in another program: another change key.
fn edited_copy(message_id: &str, server_id: &str) -> GraphMessage {
    let mut copy = copy_in_drafts(message_id, server_id);
    copy.server.change_key = "CK2".into();
    copy.subject = "RE: Kickoff, with the right From".into();
    copy
}

fn queued_deletes(s: &Session) -> Vec<String> {
    s.mailbox
        .queued
        .iter()
        .filter_map(|q| match q {
            mailcraft_model::Queued::DeleteMessage { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_copy_the_owner_changed_in_another_program_is_let_go_and_never_named_or_taken_away_by_send_again() {
    let (mut s, account, original, _) = setup();
    let (id, message_id) = queued(&mut s, account, original);
    answered(&mut s, account, id, denied());
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1")]);
    assert_eq!(s.mailbox.message(id).unwrap().server.as_ref().map(|server| server.id.as_str()), Some("D1"), "taken for the message");

    // The owner fixes the stuck draft in Outlook: the server lists the copy with a new change key.
    drafts_listing(&mut s, account, vec![edited_copy(&message_id, "D1")]);
    let held = s.mailbox.message(id).unwrap();
    assert!(held.server.is_none() && held.server_draft.is_none(), "the message lets go of the copy");
    assert!(!held.held.is_empty(), "and stays held in the Outbox");
    assert_eq!(in_drafts(&s, account), 1, "the copy is a draft of its own, as the owner left it");

    // Send Again names no copy, and once the send goes nothing of the owner's is taken away.
    s.run("mail.sendAgain", &json!({"id": id})).unwrap();
    let sends = ews_mail_request(&s, account, false).unwrap().sends;
    assert!(sends.iter().find(|send| send.message == id).is_some_and(|send| send.draft.is_none()), "no copy is named");
    answered(&mut s, account, id, SendOutcome::Sent);
    assert!(queued_deletes(&s).is_empty(), "no delete of the copy is queued: {:?}", queued_deletes(&s));
    assert_eq!(in_drafts(&s, account), 1, "the draft is still there");
}

#[test]
fn a_further_copy_stays_out_of_drafts_after_the_message_has_gone_and_drafts_is_listed_afresh() {
    let (mut s, account, original, _) = setup();
    let (id, message_id) = queued(&mut s, account, original);
    answered(&mut s, account, id, denied());
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1")]);
    s.run("mail.sendAgain", &json!({"id": id})).unwrap();
    answered(&mut s, account, id, denied());
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1"), copy_in_drafts(&message_id, "D2")]);
    // The send goes, and the copy the message knew is taken away; the server keeps the other.
    answered(&mut s, account, id, SendOutcome::Sent);
    assert!(s.mailbox.message(id).is_none());
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D2")]);
    assert_eq!(in_drafts(&s, account), 0, "a copy a refused send left is not a draft of the owner's");
    assert!(with_id(&s, &message_id).is_empty());
}

#[test]
fn a_further_copy_listed_before_the_edited_one_does_not_hide_the_edit() {
    let (mut s, account, original, _) = setup();
    let (id, message_id) = queued(&mut s, account, original);
    answered(&mut s, account, id, denied());
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1")]);
    // Listed afresh with the further copy first, then the one the message knows, as the owner left it.
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D2"), edited_copy(&message_id, "D1")]);
    assert!(s.mailbox.message(id).unwrap().server.is_none(), "the message let go of the copy that was changed");
    assert_eq!(in_drafts(&s, account), 1, "the changed copy is a draft of its own; the further one stays hidden");
    let drafts = s.mailbox.folder_of_kind(account, FolderKind::Drafts).unwrap();
    assert!(s.mailbox.messages_in(drafts).all(|m| m.server.as_ref().is_some_and(|server| server.id == "D1")));
}

#[test]
fn a_further_copy_the_owner_changed_is_a_draft_again_and_what_is_set_aside_is_kept_in_the_file() {
    let (mut s, account, original, _) = setup();
    let (id, message_id) = queued(&mut s, account, original);
    answered(&mut s, account, id, denied());
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1"), copy_in_drafts(&message_id, "D2")]);
    assert_eq!(in_drafts(&s, account), 0);
    assert_eq!(s.mailbox.refused_copies.len(), 1, "D2 is set aside");
    // It goes through the file and back: still set aside.
    let file = serde_json::to_string(&s.mailbox).unwrap();
    let back: mailcraft_model::Mailbox = serde_json::from_str(&file).unwrap();
    assert_eq!(back.refused_copies, s.mailbox.refused_copies, "kept across a reopen");
    // Unchanged, it stays hidden; changed in another program, it is a draft of the owner's.
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1"), copy_in_drafts(&message_id, "D2")]);
    assert_eq!(in_drafts(&s, account), 0);
    drafts_listing(&mut s, account, vec![copy_in_drafts(&message_id, "D1"), edited_copy(&message_id, "D2")]);
    assert_eq!(in_drafts(&s, account), 1, "the changed further copy comes down as a draft");
    assert!(s.mailbox.refused_copies.is_empty());
    assert_eq!(s.mailbox.message(id).unwrap().server.as_ref().map(|server| server.id.as_str()), Some("D1"), "the message keeps its copy");
}
