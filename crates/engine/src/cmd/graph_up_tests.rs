// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Changes of messages of a Microsoft account, as the engine works them out and takes in what
//! became of them. (Against the Graph stand-in itself: `apps/mailcraft-cli/tests/graph_changes.rs`.)

use mailcraft_model::sync::{GraphMailResult, MessageChangeDone, MessagePage, MovingOut};
use mailcraft_model::{Account, Folder, Importance, ServerFolder};
use serde_json::json;

use super::*;
use crate::cmd::graph_mail::{apply_graph_mail, graph_mail_request};

/// Friday 2027-01-15 08:00 UTC.
pub(crate) const NOW: i64 = 1_800_000_000;

/// A session with a Microsoft account whose Inbox, Archive and Deleted Items the server has, a
/// message in its Inbox the server has said things of, and a local account: the session, the
/// account, the message and the local account's folder.
pub(crate) fn setup() -> (Session, Id, Id, Id) {
    let mut s = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
    let account = s.run("account.add", &json!({"email": "owner@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    for (kind, id) in [(FolderKind::Inbox, "F-in"), (FolderKind::Archive, "F-ar"), (FolderKind::Deleted, "F-de")] {
        let folder = match s.mailbox.folder_of_kind(account, kind) {
            Some(folder) => folder,
            None => {
                let folder = s.mailbox.alloc_id();
                s.mailbox.folders.push(Folder { id: folder, account, name: kind.default_name().into(), kind, ..Default::default() });
                folder
            }
        };
        s.mailbox.folder_mut(folder).unwrap().server = Some(ServerFolder { id: id.into(), name: kind.default_name().into(), ..Default::default() });
    }
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let server = ServerMessage { id: "M-1".into(), folder: "F-in".into(), categories: vec!["Red category".into()], ..Default::default() };
    let m = s
        .mailbox
        .add_message(Message {
            folder: inbox,
            subject: "Invoice 42".into(),
            categories: vec!["Red category".into()],
            server: Some(server),
            ..Default::default()
        })
        .unwrap();
    let local = s.mailbox.add_account(Account { name: "On this computer".into(), ..Default::default() });
    let kept = s.mailbox.add_folder(local, None, "Kept").unwrap();
    (s, account, m, kept)
}

fn changes(s: &Session, account: Id) -> Vec<MessageChange> {
    message_changes(s, account, 100).0
}

#[test]
fn nothing_changed_here_sends_nothing() {
    let (s, account, _, _) = setup();
    assert_eq!(changes(&s, account), []);
    // Categories in another order or case are the same categories.
    let (mut s, account, m, _) = setup();
    s.mailbox.message_mut(m).unwrap().categories = vec!["RED CATEGORY".into()];
    assert_eq!(changes(&s, account), []);
}

#[test]
fn read_flag_categories_and_importance_go_as_one_change_and_a_folder_as_a_move() {
    let (mut s, account, m, _) = setup();
    let archive = s.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
    s.run("mail.markRead", &json!({"ids": [m]})).unwrap();
    s.run("mail.flag", &json!({"ids": [m], "due": "2027-01-10"})).unwrap();
    s.run("mail.categorize", &json!({"ids": [m], "category": "Blue category"})).unwrap();
    s.mailbox.message_mut(m).unwrap().importance = Importance::Low;
    s.run("mail.move", &json!({"ids": [m], "folder": archive})).unwrap();
    let due = s.mailbox.message(m).unwrap().flag_due.unwrap();
    let all = changes(&s, account);
    assert_eq!(all.len(), 2, "{all:?}");
    let MessageChange::Update { read, flag, categories, importance, .. } = &all[0] else { panic!("{all:?}") };
    assert_eq!((*read, *importance), (Some(true), Some(Importance::Low)));
    // Due before today: it started then too.
    assert_eq!(flag.clone().unwrap(), FlagUp { status: FlagStatus::Flagged, start: Some(due), due: Some(due), completed: None });
    assert_eq!(
        categories.clone().unwrap(),
        CategoriesUp { synced: vec!["Red category".into()], here: vec!["Red category".into(), "Blue category".into()] }
    );
    assert_eq!(all[1], MessageChange::Move { message: m, id: "M-1".into(), to: "F-ar".into(), to_folder: None });
    // A flag due later starts today; one that the server had started keeps that day.
    s.run("mail.flag", &json!({"ids": [m], "due": "2027-02-01"})).unwrap();
    let today = NOW - NOW % 86_400;
    let flag_of = |s: &Session| match &changes(s, account)[0] {
        MessageChange::Update { flag, .. } => flag.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(flag_of(&s).unwrap().start, Some(today));
    if let Some(server) = s.mailbox.message_mut(m).unwrap().server.as_mut() {
        (server.flag, server.flag_start) = (FlagStatus::Flagged, Some(today - 86_400));
    }
    assert_eq!(flag_of(&s).unwrap().start, Some(today - 86_400));
    // Complete: when.
    s.run("mail.complete", &json!({"ids": [m]})).unwrap();
    assert_eq!(flag_of(&s).unwrap(), FlagUp { status: FlagStatus::Complete, completed: Some(NOW), ..Default::default() });
}

#[test]
fn copies_and_deletes_for_good_wait_in_the_queue() {
    let (mut s, account, m, _) = setup();
    let archive = s.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
    let copy = s.run("mail.copy", &json!({"ids": [m], "folder": archive})).unwrap()["copies"][0].as_u64().unwrap();
    let all = changes(&s, account);
    let [MessageChange::Copy { copy: c, id, to, marker, .. }] = all.as_slice() else { panic!("{all:?}") };
    assert_eq!((*c, id.as_str(), to.as_str()), (copy, "M-1", "F-ar"));
    assert!(marker.starts_with("mailcraft-") && marker.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'), "{marker}");
    // Another copy of the same message has another marker.
    let other = s.run("mail.copy", &json!({"ids": [m], "folder": archive})).unwrap()["copies"][0].as_u64().unwrap();
    let markers: Vec<String> =
        s.mailbox.queued.iter().filter_map(|q| if let Queued::CopyMessage { marker, .. } = q { Some(marker.clone()) } else { None }).collect();
    assert_eq!(markers.len(), 2);
    assert_ne!(markers[0], markers[1]);
    // A copy deleted here before the server made it isn't made.
    s.run("mail.deletePermanently", &json!({"ids": [other]})).unwrap();
    assert_eq!(s.mailbox.queued.len(), 1);
    // Delete for good: Graph's delete.
    s.run("mail.deletePermanently", &json!({"ids": [m]})).unwrap();
    assert!(changes(&s, account).contains(&MessageChange::Delete { id: "M-1".into() }));
    // Delete: a move into Deleted Items.
    let (mut s, account, m, _) = setup();
    s.run("mail.delete", &json!({"ids": [m]})).unwrap();
    assert_eq!(changes(&s, account), [MessageChange::Move { message: m, id: "M-1".into(), to: "F-de".into(), to_folder: None }]);
}

#[test]
fn a_move_out_of_the_account_waits_for_the_whole_message_and_the_save() {
    let (mut s, account, m, kept) = setup();
    s.mailbox.message_mut(m).unwrap().unfetched = true;
    s.run("mail.move", &json!({"ids": [m], "folder": kept})).unwrap();
    let moved = s.mailbox.message(m).unwrap();
    let marks = moved.moving_out.as_ref().and_then(|out| out.marks.clone());
    assert!(marks.is_some(), "as the server last said them");
    assert_eq!(moved.moving_out, Some(MovingOut { account, id: "M-1".into(), folder: "F-in".into(), marks, ..Default::default() }));
    assert!(moved.server.is_none() && moved.folder == kept);
    // Fetched first of all, whatever its size.
    assert_eq!(super::super::graph_down::fetch_queue(&s.mailbox, account, 5, s.now()), ["M-1"]);
    assert_eq!(changes(&s, account), []);
    // Whole, but not saved.
    s.mailbox.message_mut(m).unwrap().unfetched = false;
    s.mailbox_changed();
    assert_eq!(changes(&s, account), []);
    // Saved (as the host's own saver says, or a file that holds it as it is).
    s.note_saved();
    assert_eq!(changes(&s, account), [MessageChange::MovedOut { message: m, id: "M-1".into(), purge: false }]);
    // Moved back before that went: it is the server's message again, where the server still has it.
    // (Back into the folder it came from: nothing goes up at all.)
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    s.run("mail.move", &json!({"ids": [m], "folder": inbox})).unwrap();
    let back = s.mailbox.message(m).unwrap();
    assert!(back.moving_out.is_none() && back.server.as_ref().is_some_and(|server| server.id == "M-1"));
    assert_eq!(changes(&s, account), []);
    // Gone from the server before it was fetched: kept as it is, incomplete.
    let (mut s, account, m, kept) = setup();
    s.mailbox.message_mut(m).unwrap().unfetched = true;
    s.run("mail.move", &json!({"ids": [m], "folder": kept})).unwrap();
    assert_eq!(missing(&mut s.mailbox, account, &["M-1".to_string()]), 1);
    let kept_here = s.mailbox.message(m).unwrap();
    assert!(kept_here.incomplete && kept_here.moving_out.is_none() && kept_here.unfetched);
    assert!(super::super::graph_down::fetch_queue(&s.mailbox, account, 5, s.now()).is_empty());
}

/// Moved back after the run that removes the server's copy took it: the copy goes all the same,
/// and the message, whole here, is made on the server again rather than swept away with it (#451).
#[test]
fn moved_back_while_the_servers_copy_was_removed_it_is_made_there_again() {
    let (mut s, account, m, kept) = setup();
    s.run("mail.move", &json!({"ids": [m], "folder": kept})).unwrap();
    s.note_saved();
    let run = graph_mail_request(&s, account).unwrap();
    assert_eq!(run.messages, [MessageChange::MovedOut { message: m, id: "M-1".into(), purge: false }]);
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    s.run("mail.move", &json!({"ids": [m], "folder": inbox})).unwrap();
    let outcome = MessageOutcome::Done { categories: None, flag: None, folder: String::new(), id: String::new() };
    let messages = run.messages.into_iter().map(|change| MessageChangeDone { change, outcome: outcome.clone(), there: None }).collect();
    let pages = vec![MessagePage { folder: "F-in".into(), removed: vec!["M-1".into()], ..Default::default() }];
    apply_graph_mail(&mut s, GraphMailResult { account, email: "owner@example.org".into(), messages, pages, whole: true, ..Default::default() })
        .unwrap();
    let here = s.mailbox.message(m).unwrap();
    assert!(here.folder == inbox && here.server.is_none());
    assert_eq!(graph_mail_request(&s, account).unwrap().places.iter().map(|p| p.message).collect::<Vec<_>>(), [m]);
}

/// A message whose text or one of whose files couldn't be read here, moved out of the account:
/// the server's copy is all there is of it, and stays (#451).
#[test]
fn a_message_whose_text_or_a_file_couldnt_be_read_keeps_its_server_copy_when_moved_out() {
    let (mut s, account, m, kept) = setup();
    s.run("mail.move", &json!({"ids": [m], "folder": kept})).unwrap();
    s.note_saved();
    // Whole here, and saved so: the server's copy goes.
    assert_eq!(changes(&s, account), [MessageChange::MovedOut { message: m, id: "M-1".into(), purge: false }]);
    s.mailbox.message_mut(m).unwrap().kept = Some(Box::new(mailcraft_model::KeptBody { failed: true, ..Default::default() }));
    assert_eq!(changes(&s, account), []);
    // A file kept outside memory that can't be read back (this mailbox has no file to read it from).
    let mut file = mailcraft_model::Attachment::new("plan.pdf", "application/pdf", Vec::new());
    file.kept = Some(mailcraft_model::ContentRef { sha256: [7; 32], len: 4096 });
    let here = s.mailbox.message_mut(m).unwrap();
    (here.kept, here.attachments) = (None, vec![file]);
    assert_eq!(changes(&s, account), []);
    // Counted as waiting without its files being read (a host asks every few seconds).
    assert_eq!(message_changes(&s, account, 0).1, 1);
}

/// #451: what waits past a request's limit isn't read back for it: every part of all the mail
/// moved to this computer would be read at the start of each run.
#[test]
fn mail_moved_to_this_computer_past_a_requests_limit_isnt_read_back_for_it() {
    let (mut s, account, m, kept) = setup();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let server = ServerMessage { id: "M-2".into(), folder: "F-in".into(), ..Default::default() };
    let other = s.mailbox.add_message(Message { folder: inbox, subject: "Plan".into(), server: Some(server), ..Default::default() }).unwrap();
    s.run("mail.move", &json!({"ids": [m, other], "folder": kept})).unwrap();
    s.note_saved();
    // A file of the second that can't be read back (this mailbox has no file to read it from).
    let mut file = mailcraft_model::Attachment::new("plan.pdf", "application/pdf", Vec::new());
    file.kept = Some(mailcraft_model::ContentRef { sha256: [7; 32], len: 4096 });
    s.mailbox.message_mut(other).unwrap().attachments = vec![file];
    let first = [MessageChange::MovedOut { message: m, id: "M-1".into(), purge: false }];
    // Past the limit it is counted, not read.
    assert_eq!(message_changes(&s, account, 1), (first.to_vec(), 2));
    // With room for it, it is read back, and stays.
    assert_eq!(message_changes(&s, account, 10).0, first);
}

/// #451: received mail in a local folder goes into a Microsoft account by its server's own run
/// (made there from the whole message, as received mail); a draft stays out.
#[test]
fn local_mail_waits_to_be_made_in_a_microsoft_account_and_an_unfetched_message_isnt_copied_out() {
    let (mut s, account, m, kept) = setup();
    let local = s.mailbox.add_message(Message { folder: kept, subject: "Here only".into(), draft: true, ..Default::default() }).unwrap();
    let received = s.mailbox.add_message(Message { folder: kept, subject: "Received".into(), ..Default::default() }).unwrap();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    for command in ["mail.move", "mail.copy"] {
        let refused = s.run(command, &json!({"ids": [local], "folder": inbox})).unwrap_err();
        assert!(refused.to_string().contains("The draft \"Here only\" stays in its own mailbox"), "{refused}");
    }
    let copy = s.run("mail.copy", &json!({"ids": [received], "folder": inbox})).unwrap()["copies"][0].as_u64().unwrap();
    assert!(
        matches!(s.mailbox.queued.as_slice(), [Queued::PlaceMessage { account: a, message, copy: true, from: None, .. }] if *a == account && *message == copy)
    );
    s.run("mail.move", &json!({"ids": [received], "folder": inbox})).unwrap();
    let moved = s.mailbox.message(received).unwrap();
    assert_eq!((moved.account, moved.folder, moved.server.is_none()), (account, inbox, true));
    // Where it lay, for a refused one to go back to.
    let waits =
        |q: &Queued| matches!(q, Queued::PlaceMessage { message, copy: false, from: Some(from), .. } if *message == received && *from == kept);
    assert!(s.mailbox.queued.iter().any(waits), "{:?}", s.mailbox.queued);
    s.mailbox.message_mut(m).unwrap().unfetched = true;
    let refused = s.run("mail.copy", &json!({"ids": [m], "folder": kept})).unwrap_err();
    assert!(refused.to_string().contains("\"Invoice 42\" isn't downloaded yet"), "{refused}");
    // Whole, it is copied out as any message is: a copy of its own, not on a server.
    s.mailbox.message_mut(m).unwrap().unfetched = false;
    let queued = s.mailbox.queued.len();
    let copy = s.run("mail.copy", &json!({"ids": [m], "folder": kept})).unwrap()["copies"][0].as_u64().unwrap();
    let c = s.mailbox.message(copy).unwrap();
    assert!(c.server.is_none() && c.moving_out.is_none() && s.mailbox.queued.len() == queued);
}
