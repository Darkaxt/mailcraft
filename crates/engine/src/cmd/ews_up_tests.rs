// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What goes up from an Exchange server account (#252, E6), as the engine works it out from the
//! difference with what the server last said and takes in what became of it, with results made by
//! hand: the changes of messages and folders and their undo, drafts, sending and a send held,
//! and the Safe and Blocked Senders lists on new mail. (Against `mailcraft-ews`'s stand-in:
//! `apps/mailcraft/src/ews_up_flow.rs`.)

use mailcraft_model::sync::{
    ChangeOutcome, DraftDone, EwsFolderDeltas, EwsMessagePage, FolderChange, FolderChangeDone, GraphFolder, GraphMessage, MessageChange,
    MessageChangeDone, MessageOutcome, SendDone, SendOutcome, ServerMessage,
};
use mailcraft_model::{Address, FolderKind, Id};
use serde_json::{Value, json};

use super::{apply_ews_mail, ews_mail_request};
use crate::Session;

const ME: &str = "ada@example.org";
const URL: &str = "https://exchange.example.org/EWS/Exchange.asmx";

fn folder(id: &str, name: &str, kind: FolderKind) -> GraphFolder {
    GraphFolder { id: id.into(), name: name.into(), kind, ..Default::default() }
}

pub(crate) fn piece(account: Id) -> mailcraft_model::sync::EwsMailResult {
    mailcraft_model::sync::EwsMailResult { account, email: ME.into(), url: URL.into(), ..Default::default() }
}

/// An Exchange server account with its folders listed and two messages in its Inbox.
pub(crate) fn setup() -> (Session, Id, Id, Id) {
    let mut s = Session::empty();
    let account = s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": URL}})).unwrap()["id"].as_u64().unwrap();
    let list = vec![
        folder("F1", "Inbox", FolderKind::Inbox),
        folder("F2", "Sent Items", FolderKind::Sent),
        folder("F3", "Drafts", FolderKind::Drafts),
        folder("F4", "Deleted Items", FolderKind::Deleted),
        folder("F6", "Junk Email", FolderKind::Junk),
        folder("F5", "Projects", FolderKind::Custom),
    ];
    let deltas = EwsFolderDeltas { changed: list, afresh: true, ..Default::default() };
    apply_ews_mail(&mut s, mailcraft_model::sync::EwsMailResult { folders: Some(deltas), hierarchy: "H".into(), partial: true, ..piece(account) })
        .unwrap();
    let message = |id: &str, from: &str, subject: &str| GraphMessage {
        server: ServerMessage { id: id.into(), folder: "F1".into(), change_key: "CK".into(), ..Default::default() },
        message_id: format!("{id}@example.org"),
        subject: subject.into(),
        from: Address::new("Zoe", from),
        to: vec![Address::new("Ada", ME)],
        sent: 900,
        received: 1_000,
        preview: subject.into(),
        ..Default::default()
    };
    let page = EwsMessagePage {
        folder: "F1".into(),
        messages: vec![message("A1", "zoe@example.org", "Kickoff"), message("A2", "zoe@example.org", "Budget")],
        afresh: true,
        last: true,
        state: "S1".into(),
        ..Default::default()
    };
    apply_ews_mail(&mut s, mailcraft_model::sync::EwsMailResult { pages: vec![page], partial: true, ..piece(account) }).unwrap();
    let id = |server: &str| s.mailbox.messages.values().find(|m| m.server.as_ref().is_some_and(|x| x.id == server)).map(|m| m.id).unwrap();
    let (a, b) = (id("A1"), id("A2"));
    (s, account, a, b)
}

fn changes(s: &Session, account: Id) -> Vec<MessageChange> {
    ews_mail_request(s, account, false).unwrap().messages
}

pub(crate) fn took(s: &mut Session, account: Id, result: mailcraft_model::sync::EwsMailResult) -> Value {
    apply_ews_mail(s, mailcraft_model::sync::EwsMailResult { account, ..result }).unwrap()
}

#[test]
fn nothing_changed_here_sends_nothing_and_the_inbox_pass_never_does() {
    let (s, account, ..) = setup();
    let request = ews_mail_request(&s, account, false).unwrap();
    assert!(request.changes.is_empty() && request.messages.is_empty() && request.drafts.is_empty() && request.sends.is_empty());
    assert_eq!(crate::cmd::account::unpushed(&s, account), 0);
}

#[test]
fn read_flag_category_importance_and_a_move_go_up_and_are_counted() {
    let (mut s, account, a, b) = setup();
    s.run("mail.markRead", &json!({"ids": [a]})).unwrap();
    s.run("mail.flag", &json!({"id": a})).unwrap();
    s.run("mail.categorize", &json!({"ids": [b], "category": "Blue category"})).unwrap();
    let projects = s.mailbox.folder_by_server(account, "F5").unwrap();
    s.run("mail.move", &json!({"ids": [b], "folder": projects})).unwrap();
    let all = changes(&s, account);
    assert!(all.iter().any(|c| matches!(c, MessageChange::Update { id, read: Some(true), flag: Some(_), .. } if id == "A1")), "{all:?}");
    assert!(all.iter().any(|c| matches!(c, MessageChange::Move { id, to, .. } if id == "A2" && to == "F5")), "{all:?}");
    assert!(all.iter().any(|c| matches!(c, MessageChange::Update { id, categories: Some(_), .. } if id == "A2")), "{all:?}");
    assert_eq!(crate::cmd::account::unpushed(&s, account), 3);
}

#[test]
fn a_move_takes_the_new_id_and_undo_is_another_change() {
    let (mut s, account, a, b) = setup();
    s.run("mail.markRead", &json!({"ids": [a]})).unwrap();
    let projects = s.mailbox.folder_by_server(account, "F5").unwrap();
    s.run("mail.move", &json!({"ids": [b], "folder": projects})).unwrap();
    let done: Vec<MessageChangeDone> = changes(&s, account)
        .into_iter()
        .map(|change| {
            let outcome = match &change {
                MessageChange::Move { .. } => MessageOutcome::Done { categories: None, flag: None, folder: "F5".into(), id: "B2-new".into() },
                _ => MessageOutcome::Done { categories: None, flag: None, folder: String::new(), id: String::new() },
            };
            MessageChangeDone { change, outcome, there: None }
        })
        .collect();
    let said = took(&mut s, account, mailcraft_model::sync::EwsMailResult { messages: done, partial: true, ..piece(account) });
    assert_eq!(said["pushed"], 2);
    let moved = s.mailbox.message(b).unwrap().server.as_ref().unwrap();
    assert_eq!((moved.id.as_str(), moved.folder.as_str()), ("B2-new", "F5"));
    assert!(changes(&s, account).is_empty());
    // Undo is a reverse change: it goes up as the next run's.
    s.run("edit.undo", &json!({})).unwrap();
    let back = changes(&s, account);
    assert!(back.iter().any(|c| matches!(c, MessageChange::Move { id, to, .. } if id == "B2-new" && to == "F1")), "{back:?}");
    s.run("edit.undo", &json!({})).unwrap();
    assert!(changes(&s, account).iter().any(|c| matches!(c, MessageChange::Update { id, read: Some(false), .. } if id == "A1")));
}

#[test]
fn a_refusal_is_put_back_and_said() {
    let (mut s, account, a, _) = setup();
    s.run("mail.markRead", &json!({"ids": [a]})).unwrap();
    let change = changes(&s, account).remove(0);
    let said = took(
        &mut s,
        account,
        mailcraft_model::sync::EwsMailResult {
            messages: vec![MessageChangeDone { change, outcome: MessageOutcome::Refused { status: 403 }, there: None }],
            ..piece(account)
        },
    );
    assert!(!s.mailbox.message(a).unwrap().read, "put back to how the server has it");
    assert!(said["errors"].to_string().contains("may not change"), "{said}");
}

#[test]
fn folders_made_renamed_and_deleted_go_up_and_come_back_as_the_servers() {
    let (mut s, account, ..) = setup();
    s.run("folder.new", &json!({"name": "Apollo", "parent": s.mailbox.folder_by_server(account, "F5")})).unwrap();
    let request = ews_mail_request(&s, account, false).unwrap();
    let [FolderChange::Create { folder, name, parent, .. }] = request.changes.as_slice() else { panic!("{:?}", request.changes) };
    assert_eq!((name.as_str(), parent.as_str()), ("Apollo", "F5"));
    let change = request.changes[0].clone();
    let there = GraphFolder { id: "F9".into(), name: "Apollo".into(), parent: "F5".into(), kind: FolderKind::Custom, ..Default::default() };
    let done = FolderChangeDone { change, outcome: mailcraft_model::sync::ChangeOutcome::Done { folder: there } };
    took(&mut s, account, mailcraft_model::sync::EwsMailResult { changes: vec![done], partial: true, ..piece(account) });
    assert_eq!(s.mailbox.folder(*folder).unwrap().server.as_ref().unwrap().id, "F9");
    s.run("folder.rename", &json!({"id": *folder, "name": "Apollo 11"})).unwrap();
    let request = ews_mail_request(&s, account, false).unwrap();
    assert!(matches!(request.changes.as_slice(), [FolderChange::Rename { id, name, .. }] if id == "F9" && name == "Apollo 11"));
}

#[test]
fn mail_moved_into_the_archive_makes_it_on_the_server_once_and_the_move_follows() {
    let (mut s, account, a, _) = setup();
    let archive = s.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
    // An empty Archive is not made on the server: nothing asked for it.
    assert!(ews_mail_request(&s, account, false).unwrap().changes.is_empty());
    s.run("mail.move", &json!({"ids": [a], "folder": archive})).unwrap();
    let request = ews_mail_request(&s, account, false).unwrap();
    let [FolderChange::Create { folder, name, parent, parent_folder }] = request.changes.as_slice() else { panic!("{:?}", request.changes) };
    // At the top of the mail, named Archive; the Outbox is never made.
    assert_eq!((*folder, name.as_str(), parent.as_str(), *parent_folder), (archive, "Archive", "", None));
    // The move waits on the folder made in the same run.
    assert!(
        request
            .messages
            .iter()
            .any(|c| matches!(c, MessageChange::Move { id, to, to_folder, .. } if id == "A1" && to.is_empty() && *to_folder == Some(archive))),
        "{:?}",
        request.messages
    );
    let there = GraphFolder { id: "FA".into(), name: "Archive".into(), parent: String::new(), kind: FolderKind::Custom, ..Default::default() };
    let made = FolderChangeDone { change: request.changes[0].clone(), outcome: mailcraft_model::sync::ChangeOutcome::Done { folder: there } };
    let moved = MessageChangeDone {
        change: request.messages[0].clone(),
        outcome: MessageOutcome::Done { categories: None, flag: None, folder: "FA".into(), id: "A1-moved".into() },
        there: None,
    };
    took(&mut s, account, mailcraft_model::sync::EwsMailResult { changes: vec![made], messages: vec![moved], partial: true, ..piece(account) });
    let f = s.mailbox.folder(archive).unwrap();
    assert_eq!((f.kind, f.server.as_ref().map(|server| server.id.as_str())), (FolderKind::Archive, Some("FA")));
    assert_eq!(s.mailbox.message(a).unwrap().server.as_ref().unwrap().folder, "FA");
    // The next run asks for nothing: the folder is not made twice.
    let next = ews_mail_request(&s, account, false).unwrap();
    assert!(next.changes.is_empty() && next.messages.is_empty(), "{:?} {:?}", next.changes, next.messages);
    // And the server's listing of it, as a folder like another, is the same folder.
    let deltas = EwsFolderDeltas { changed: vec![folder_at("FA", "Archive")], ..Default::default() };
    took(&mut s, account, mailcraft_model::sync::EwsMailResult { folders: Some(deltas), hierarchy: "H2".into(), partial: true, ..piece(account) });
    assert_eq!(s.mailbox.folders.iter().filter(|f| f.account == account && f.name == "Archive").count(), 1);
    assert!(ews_mail_request(&s, account, false).unwrap().changes.is_empty());
}

pub(crate) fn folder_at(id: &str, name: &str) -> GraphFolder {
    folder(id, name, FolderKind::Custom)
}

#[test]
fn an_archive_the_server_has_already_is_the_archive_and_is_not_made() {
    let (mut s, account, a, _) = setup();
    let deltas = EwsFolderDeltas { changed: vec![folder_at("FA", "Archive")], ..Default::default() };
    took(&mut s, account, mailcraft_model::sync::EwsMailResult { folders: Some(deltas), hierarchy: "H2".into(), partial: true, ..piece(account) });
    let archive = s.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
    assert_eq!(s.mailbox.folder(archive).unwrap().server.as_ref().map(|server| server.id.as_str()), Some("FA"));
    assert_eq!(s.mailbox.folders.iter().filter(|f| f.account == account && f.name == "Archive").count(), 1);
    s.run("mail.move", &json!({"ids": [a], "folder": archive})).unwrap();
    let request = ews_mail_request(&s, account, false).unwrap();
    assert!(request.changes.is_empty(), "{:?}", request.changes);
    assert!(request.messages.iter().any(|c| matches!(c, MessageChange::Move { id, to, .. } if id == "A1" && to == "FA")), "{:?}", request.messages);
}

#[test]
fn a_draft_saved_goes_up_is_taken_in_and_a_send_is_held_when_its_answer_was_lost() {
    let (mut s, account, ..) = setup();
    s.run("mail.new", &json!({"account": account, "to": "kit@example.org", "subject": "Hello"})).unwrap();
    let draft = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().unwrap();
    assert!(s.mailbox.message(draft).unwrap().server_draft.as_ref().is_some_and(|d| d.pending && !d.marker.is_empty()));
    let request = ews_mail_request(&s, account, false).unwrap();
    assert_eq!(request.drafts.len(), 1);
    assert_eq!(crate::cmd::account::unpushed(&s, account), 1);
    let up = request.drafts[0].clone();
    let done = DraftDone {
        change: up,
        id: "D1".into(),
        folder: "F3".into(),
        change_key: "CK2".into(),
        fields: true,
        attachments: Some(vec![]),
        ..Default::default()
    };
    took(&mut s, account, mailcraft_model::sync::EwsMailResult { drafts: vec![done], partial: true, ..piece(account) });
    let m = s.mailbox.message(draft).unwrap();
    assert_eq!((m.server.as_ref().unwrap().id.as_str(), m.server_draft.as_ref().unwrap().pending), ("D1", false));
    assert_eq!(crate::cmd::account::unpushed(&s, account), 0);
    // Written and sent: it waits in the Outbox, and goes as the draft the server has.
    s.run("compose.send", &json!({})).unwrap();
    s.run("mail.new", &json!({"account": account, "to": "kit@example.org", "subject": "Second"})).unwrap();
    s.run("compose.send", &json!({})).unwrap();
    let request = ews_mail_request(&s, account, false).unwrap();
    // (Recorded as the run asked for records how each goes.)
    crate::cmd::graph_send::note_sends(&mut s, &request.sends);
    assert_eq!(request.sends.len(), 2);
    // The answer to one was lost: held, said so, not sent again by itself.
    let lost = request.sends[1].message;
    let sent = SendDone {
        message: lost,
        outcome: SendOutcome::Held { lost: true, why: String::new() },
        draft: None,
        draft_left: String::new(),
        blind_sent: Vec::new(),
        filed_as: String::new(),
    };
    let said = took(&mut s, account, mailcraft_model::sync::EwsMailResult { sent: vec![sent], partial: true, ..piece(account) });
    let held = &s.mailbox.message(lost).unwrap().held;
    assert!(held.contains("may have been sent") && held.contains("from the server") && !held.contains("Microsoft"), "{held}");
    assert!(said["errors"].to_string().contains("may have been sent"), "{said}");
    let next = ews_mail_request(&s, account, false).unwrap();
    assert!(next.sends.iter().all(|send| send.message != lost), "a held message is not offered again");
    // The other went: it leaves the Outbox for Sent Items here, where the server's copy is taken
    // for it when it comes down.
    let went = request.sends[0].message;
    let sent = SendDone {
        message: went,
        outcome: SendOutcome::Sent,
        draft: None,
        draft_left: String::new(),
        blind_sent: Vec::new(),
        filed_as: String::new(),
    };
    let said = took(&mut s, account, mailcraft_model::sync::EwsMailResult { sent: vec![sent], ..piece(account) });
    let sent_items = s.mailbox.folder_of_kind(account, FolderKind::Sent).unwrap();
    assert!(s.mailbox.message(went).is_some_and(|m| m.folder == sent_items) && said["errors"].as_array().is_some());
    // Send Again puts the held one back.
    s.run("mail.sendAgain", &json!({"id": lost})).unwrap();
    assert!(ews_mail_request(&s, account, false).unwrap().sends.iter().any(|send| send.message == lost));
}

/// The server's Outbox is listed (as a folder of its own) while mail is in it, and 0.10.0 listed it
/// always: put into `s` as the folder `FO`, with its local copy returned.
pub(super) fn with_listed_outbox(s: &mut Session, account: Id) -> Id {
    let listed = EwsFolderDeltas { changed: vec![folder("FO", "Outbox", FolderKind::Custom)], ..Default::default() };
    took(s, account, mailcraft_model::sync::EwsMailResult { folders: Some(listed), partial: true, ..piece(account) });
    s.mailbox.folder_by_server(account, "FO").unwrap()
}

pub(super) fn outbox_left_out() -> mailcraft_model::sync::EwsMailResult {
    let left_out = EwsFolderDeltas { deleted: vec!["FO".into()], left_out: vec!["FO".into()], ..Default::default() };
    mailcraft_model::sync::EwsMailResult { folders: Some(left_out), partial: true, ..Default::default() }
}
