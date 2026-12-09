// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Mail moved between accounts (#451): out of an IMAP account into a Microsoft account or onto
//! this computer, and between two Microsoft accounts. The servers' side of each run is written
//! out by hand, as `mailcraft-net` answers it. (Against the fake IMAP server and the Graph
//! stand-in: `apps/mailcraft-cli/tests/moves_between_accounts.rs`.)

use mailcraft_model::sync::{
    Deleted, FolderDelta, FolderListing, GraphFolder, GraphMailResult, GraphMessage, MessageChange, MessageOutcome, MessagePage, PlaceDone, Placed,
    RemoteFlags, RemoteOp, ServerMessage, SyncRequest, SyncResult,
};
use mailcraft_model::{Address, Body, FolderKind, Id, KeptBody, Message, Pending, Queued};
use serde_json::json;

use crate::Session;
use crate::cmd::account::{apply_sync, sync_request};
use crate::cmd::graph_mail::{apply_graph_mail, graph_mail_request};

/// A message as it comes down from an IMAP server.
fn from_server(uid: u32, subject: &str) -> Message {
    Message {
        uid,
        subject: subject.into(),
        message_id: format!("{}@mail.example", subject.to_lowercase()),
        from: Address::new("", "x@example.org"),
        date: 100 + i64::from(uid),
        body: Body { text: format!("{subject}, the whole of it."), html: None },
        ..Default::default()
    }
}

/// A session with a local account and an IMAP account whose Inbox follows "INBOX", with "One",
/// "Two" and "Three" (UIDs 1 to 3) in it, "Big" (UID 4), of which only the headers are here, and
/// an Archive: the session, the IMAP account and the local account's Inbox.
fn imap() -> (Session, Id, Id) {
    let mut s = Session::empty();
    let local = s.run("account.add", &json!({"email": "ada@example.org"})).unwrap()["id"].as_u64().unwrap();
    let servers = json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}, "outgoing": {"host": "smtp.mail.example"}});
    let a = s.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    let big = Message { not_downloaded: 90_000_000, body: Body::default(), ..from_server(4, "Big") };
    let new = vec![from_server(1, "One"), from_server(2, "Two"), from_server(3, "Three"), big];
    let delta = |remote: &str, kind, uid_validity, new: Vec<Message>| {
        let uid_seen = new.iter().map(|m| m.uid).max().unwrap_or(0);
        FolderDelta { remote: remote.into(), kind, uid_validity, uid_seen, new, ..Default::default() }
    };
    let first = SyncResult {
        account: a,
        folders: vec![delta("INBOX", FolderKind::Inbox, 7, new), delta("Archive", FolderKind::Archive, 8, vec![])],
        ..Default::default()
    };
    apply_sync(&mut s, first).unwrap();
    let kept = s.mailbox.folder_of_kind(local, FolderKind::Inbox).unwrap();
    (s, a, kept)
}

fn titled(s: &Session, subject: &str) -> Id {
    s.mailbox.messages.values().find(|m| m.subject == subject).unwrap().id
}

fn ops(s: &Session, account: Id) -> Vec<RemoteOp> {
    sync_request(s, account).unwrap().ops
}

fn delete(uid: u32) -> RemoteOp {
    RemoteOp::Delete { from: "INBOX".into(), uid }
}

/// The UIDs a request says the mailbox has of the account's Inbox: what doesn't come down again.
fn known(s: &Session, account: Id) -> Vec<u32> {
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let mut uids = sync_request(s, account).unwrap().folders.into_iter().find(|f| f.id == inbox).unwrap().known_uids;
    uids.sort_unstable();
    uids
}

/// The IMAP server deleted these from its Inbox.
fn deleted(s: &mut Session, account: Id, uids: &[u32]) {
    let deleted = uids.iter().map(|uid| Deleted { from: "INBOX".into(), uid: *uid }).collect();
    apply_sync(s, SyncResult { account, deleted, ..Default::default() }).unwrap();
}

/// Where a message is, and what it is to its IMAP server there.
fn at(s: &Session, id: Id) -> (Id, Id, u32) {
    let m = s.mailbox.message(id).unwrap();
    (m.account, m.folder, m.uid)
}

#[test]
fn moved_from_an_imap_account_to_this_computer_it_goes_from_the_server_once_it_is_whole_in_the_file() {
    let (mut s, a, kept) = imap();
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    let local = s.mailbox.folder(kept).unwrap().account;
    let (one, two, three, big) = (titled(&s, "One"), titled(&s, "Two"), titled(&s, "Three"), titled(&s, "Big"));
    s.run("mail.move", &json!({"ids": [two, big], "folder": kept})).unwrap();
    assert_eq!(at(&s, two), (local, kept, 0));
    // Not in the mailbox file yet: the server keeps it, and it doesn't come down again meanwhile.
    assert_eq!(ops(&s, a), []);
    assert_eq!(known(&s, a), [1, 2, 3]);
    let dir = std::env::temp_dir().join(format!("mailcraft-451-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("moved.mailcraft");
    s.run("file.save", &json!({"path": path})).unwrap();
    // Saved whole: the server's goes. Of "Big", only the headers are here: the server's is all
    // there is of it, and it stays.
    assert_eq!(ops(&s, a), [delete(2)]);
    deleted(&mut s, a, &[2]);
    assert_eq!((ops(&s, a), at(&s, two)), (vec![], (local, kept, 0)));
    assert!(s.mailbox.pending.is_empty(), "{:?}", s.mailbox.pending);

    // A host that saves by other means says so: what changes after that doesn't hold it up.
    s.run("mail.move", &json!({"ids": [one], "folder": kept})).unwrap();
    s.note_saved();
    s.run("mail.markRead", &json!({"ids": [three]})).unwrap();
    assert!(s.dirty);
    assert!(ops(&s, a).contains(&delete(1)), "{:?}", ops(&s, a));

    // Moved back before it went: it is the server's message again, and nothing is deleted.
    s.run("mail.move", &json!({"ids": [one], "folder": inbox})).unwrap();
    assert_eq!(at(&s, one), (a, inbox, 1));
    assert!(!ops(&s, a).iter().any(|op| matches!(op, RemoteOp::Delete { .. })), "{:?}", ops(&s, a));
    let _ = std::fs::remove_dir_all(dir);
}

const OWNER: &str = "owner@example.org";

/// A Microsoft account whose server lists an Inbox ("in") and an Archive ("ar").
fn microsoft(s: &mut Session, email: &str) -> Id {
    let account = s.run("account.add", &json!({"email": email, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let folder = |id: &str, name: &str, kind| GraphFolder { id: id.into(), name: name.into(), kind, ..Default::default() };
    let folders = vec![folder("in", "Inbox", FolderKind::Inbox), folder("ar", "Archive", FolderKind::Archive)];
    let listing = GraphMailResult { account, email: email.into(), listing: Some(FolderListing { folders, complete: true }), ..Default::default() };
    apply_graph_mail(s, listing).unwrap();
    account
}

/// What became of the copies the Microsoft account `account` was asked to make, one outcome each.
fn placed(s: &mut Session, account: Id, email: &str, outcomes: &[MessageOutcome]) {
    let asked = graph_mail_request(s, account).unwrap();
    assert_eq!(asked.places.len(), outcomes.len(), "{:?}", asked.places);
    let placed = asked.places.iter().zip(outcomes).map(|(p, outcome)| PlaceDone { change: p.without_data(), outcome: outcome.clone() }).collect();
    apply_graph_mail(s, GraphMailResult { account, email: email.into(), placed, ..Default::default() }).unwrap();
}

fn made(id: &str) -> MessageOutcome {
    MessageOutcome::Done { categories: None, flag: None, folder: "in".into(), id: id.into() }
}

#[test]
fn moved_from_an_imap_account_into_a_microsoft_account_the_original_goes_once_the_copy_is_made() {
    let (mut s, a, _) = imap();
    let ms = microsoft(&mut s, OWNER);
    let (theirs, archive) = (s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap(), s.mailbox.folder_of_kind(ms, FolderKind::Archive).unwrap());
    let (one, two) = (titled(&s, "One"), titled(&s, "Two"));
    s.mailbox.message_mut(two).unwrap().read = true;
    s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    assert_eq!(at(&s, two), (ms, theirs, 0));
    assert_eq!(s.mailbox.message(two).unwrap().filing_source_account, a);
    let before_inspection = serde_json::to_value(&s.mailbox).unwrap();
    let pending = s.run("mail.filingStatus", &json!({"id":two})).unwrap();
    assert_eq!(pending["filingSourceAccount"], a);
    assert!(pending["recordedServer"].is_null());
    assert_eq!(pending["pendingDestination"].as_array().unwrap().len(), 1);
    assert_eq!(pending["pendingImapSource"][0]["account"], a);
    assert_eq!(pending["serverLookupPerformed"], false);
    assert_eq!(serde_json::to_value(&s.mailbox).unwrap(), before_inspection);
    let asked = graph_mail_request(&s, ms).unwrap();
    assert!(matches!(asked.places.as_slice(), [p] if p.message == two && p.moved && p.to == "in"), "{:?}", asked.places);
    // Nothing goes from the IMAP server until the copy is there, however saved this is.
    s.note_saved();
    assert_eq!((ops(&s, a), known(&s, a)), (vec![], vec![1, 2, 3, 4]));
    placed(&mut s, ms, OWNER, &[made("AAkA2")]);
    assert_eq!(s.mailbox.message(two).and_then(|m| m.server.as_ref()).map(|x| x.id.as_str()), Some("AAkA2"));
    let destination = s.run("mail.filingStatus", &json!({"id":two})).unwrap();
    assert_eq!(destination["recordedServer"]["id"], "AAkA2");
    assert_eq!(destination["recordedServer"]["folder"], "in");
    assert_eq!(destination["pendingDestination"], json!([]));
    assert_eq!(destination["pendingImapSource"][0]["uid"], 2);
    assert_eq!(ops(&s, a), [delete(2)]);
    deleted(&mut s, a, &[2]);
    assert!(s.mailbox.pending.is_empty() && ops(&s, a).is_empty(), "{:?}", s.mailbox.pending);
    assert_eq!(s.run("mail.get", &json!({"id":two})).unwrap()["filingSourceAccount"], a, "source acknowledgement must not erase filing origin");
    let finished = s.run("mail.filingStatus", &json!({"id":two})).unwrap();
    assert_eq!(finished["pendingImapSource"], json!([]));
    assert_eq!(finished["filingSourceAccount"], a);
    assert_eq!(finished["recordedServer"]["id"], "AAkA2");
    for params in [json!({}), json!({"id":null}), json!({"id":"two"}), json!({"id":0}), json!({"id":0.5})] {
        assert!(s.run("mail.filingStatus", &params).is_err());
    }

    // Moved on in the Microsoft account before it was made: the copy is made where it is now, and
    // the original still goes only once it is.
    s.run("mail.move", &json!({"ids": [one], "folder": theirs})).unwrap();
    s.run("mail.move", &json!({"ids": [one], "folder": archive})).unwrap();
    let asked = graph_mail_request(&s, ms).unwrap();
    assert!(matches!(asked.places.as_slice(), [p] if p.message == one && p.to == "ar"), "{:?}", asked.places);
    assert!(matches!(s.mailbox.pending.as_slice(), [Pending::Move { account, uid: 1, .. }] if *account == a), "{:?}", s.mailbox.pending);
    assert_eq!(ops(&s, a), []);
    // And moved back: the IMAP server's message again, with nothing made and nothing deleted.
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    s.run("mail.move", &json!({"ids": [one], "folder": inbox})).unwrap();
    assert_eq!(at(&s, one), (a, inbox, 1));
    assert!(s.mailbox.pending.is_empty() && graph_mail_request(&s, ms).unwrap().places.is_empty());
    assert_eq!(ops(&s, a), []);
}

#[test]
fn a_move_from_an_imap_account_that_microsoft_refuses_goes_back_as_the_servers_message() {
    let (mut s, a, _) = imap();
    let ms = microsoft(&mut s, OWNER);
    let theirs = s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap();
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    let three = titled(&s, "Three");
    let synced = s.mailbox.message(three).unwrap().synced;
    assert!(synced.is_some());
    s.run("mail.move", &json!({"ids": [three], "folder": theirs})).unwrap();
    placed(&mut s, ms, OWNER, &[MessageOutcome::Refused { status: 403 }]);
    // Back in the folder that still has it, as UID 3 there, and nothing was deleted.
    let m = s.mailbox.message(three).unwrap();
    assert_eq!((m.account, m.folder, m.uid, m.synced), (a, inbox, 3, synced));
    assert!(s.mailbox.pending.is_empty() && ops(&s, a).is_empty(), "{:?}", s.mailbox.pending);
    assert!(s.sync_status.contains("Couldn't move"), "{}", s.sync_status);
}

#[test]
fn a_copy_from_an_imap_account_into_a_microsoft_account_leaves_the_original_alone() {
    let (mut s, a, _) = imap();
    let ms = microsoft(&mut s, OWNER);
    let theirs = s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap();
    let one = titled(&s, "One");
    let copy = s.run("mail.copy", &json!({"ids": [one], "folder": theirs})).unwrap()["copies"][0].as_u64().unwrap();
    assert!(
        s.mailbox.queued.iter().any(|q| matches!(q, Queued::PlaceMessage { message, copy: true, .. } if *message == copy)),
        "{:?}",
        s.mailbox.queued
    );
    placed(&mut s, ms, OWNER, &[made("AAkA1")]);
    s.note_saved();
    assert!(s.mailbox.pending.is_empty() && ops(&s, a).is_empty());
    assert_eq!(at(&s, one), (a, s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap(), 1));
}

#[test]
fn a_selection_with_a_message_that_cant_go_to_microsoft_moves_and_copies_none_of_it() {
    let (mut s, a, _) = imap();
    let ms = microsoft(&mut s, OWNER);
    let theirs = s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap();
    // "Big" last: "One" and "Two" are on their way before it is refused.
    let ids = [titled(&s, "One"), titled(&s, "Two"), titled(&s, "Big")];
    let before = s.mailbox.clone();
    for command in ["mail.move", "mail.copy"] {
        let e = s.run(command, &json!({"ids": ids, "folder": theirs})).unwrap_err().to_string();
        assert!(e.contains("Only the headers of \"Big\" are here"), "{command}: {e}");
        assert!(s.mailbox == before, "{command}: the mailbox is as it was");
    }
    assert!(ops(&s, a).is_empty() && graph_mail_request(&s, ms).unwrap().places.is_empty());
}

#[test]
fn mail_moves_between_two_microsoft_accounts_of_ones_own() {
    let mut s = Session::empty();
    let mine = microsoft(&mut s, OWNER);
    let other = microsoft(&mut s, "owner@outlook.example");
    let inbox = s.mailbox.folder_of_kind(mine, FolderKind::Inbox).unwrap();
    let theirs = s.mailbox.folder_of_kind(other, FolderKind::Inbox).unwrap();
    let server = mailcraft_model::sync::ServerMessage { id: "AAkA7".into(), folder: "in".into(), ..Default::default() };
    let m = s.mailbox.add_message(Message { folder: inbox, subject: "Receipt".into(), server: Some(server), ..Default::default() }).unwrap();
    s.run("mail.move", &json!({"ids": [m], "folder": theirs})).unwrap();
    let moved = s.mailbox.message(m).unwrap();
    assert_eq!((moved.account, moved.moving_out.as_ref().map(|o| (o.account, o.id.as_str()))), (other, Some((mine, "AAkA7"))));
    // Made by the other's run; the first's request takes the original away only then.
    assert!(graph_mail_request(&s, mine).unwrap().messages.is_empty());
    placed(&mut s, other, "owner@outlook.example", &[made("AAkB1")]);
    let asked = graph_mail_request(&s, mine).unwrap().messages;
    assert!(matches!(asked.as_slice(), [mailcraft_model::sync::MessageChange::MovedOut { id, .. }] if id == "AAkA7"), "{asked:?}");
}

#[test]
fn a_refused_move_from_this_computer_goes_back_to_its_folder() {
    let (mut s, _, kept) = imap();
    let ms = microsoft(&mut s, OWNER);
    let theirs = s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap();
    let local = s.mailbox.folder(kept).unwrap().account;
    let notes = s.mailbox.add_folder(local, None, "Notes").unwrap();
    let m = s
        .mailbox
        .add_message(Message { folder: notes, subject: "Plans".into(), body: Body { text: "All of it.".into(), html: None }, ..Default::default() })
        .unwrap();
    s.run("mail.move", &json!({"ids": [m], "folder": theirs})).unwrap();
    placed(&mut s, ms, OWNER, &[MessageOutcome::Refused { status: 400 }]);
    assert_eq!(at(&s, m), (local, notes, 0));
}

#[test]
fn a_move_out_of_an_imap_account_is_kept_when_the_mailbox_is_opened_again() {
    let (mut s, _, kept) = imap();
    let ms = microsoft(&mut s, OWNER);
    let theirs = s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap();
    s.run("mail.move", &json!({"ids": [titled(&s, "Two")], "folder": kept})).unwrap();
    s.run("mail.move", &json!({"ids": [titled(&s, "Three")], "folder": theirs})).unwrap();
    assert_eq!(s.mailbox.pending.len(), 2);
    // What opening the file does to it: the moves waiting are what they were.
    let mut opened: mailcraft_model::Mailbox = serde_json::from_value(serde_json::to_value(&s.mailbox).unwrap()).unwrap();
    assert_eq!(opened.repair(), Vec::<String>::new());
    assert_eq!(opened.pending, s.mailbox.pending);
}

#[test]
fn local_regex_rule_filing_waits_for_destination_persistence_and_survives_reopen() {
    let (mut s, source, _) = imap();
    let target = microsoft(&mut s, OWNER);
    let inbox = s.mailbox.folder_of_kind(source, FolderKind::Inbox).unwrap();
    let destination = s.mailbox.folder_of_kind(target, FolderKind::Inbox).unwrap();
    let one = titled(&s, "One");
    let rule = s
        .run(
            "rules.add",
            &json!({"name": "File one", "account": source, "server": false,
        "conditions": [{"type": "text", "value": {"field": "subject", "pattern": "^One$", "regex": true, "caseSensitive": true}}],
        "actions": [{"type": "moveTo", "value": destination}]}),
        )
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let snapshot = serde_json::to_value(&s.mailbox).unwrap();
    assert_eq!(s.run("rules.preview", &json!({"folder": inbox, "id": rule})).unwrap()["matched"], 1);
    assert_eq!(serde_json::to_value(&s.mailbox).unwrap(), snapshot);
    assert_eq!(s.run("rules.run", &json!({"folder": inbox, "id": rule})).unwrap()["matched"], 1);
    assert_eq!(at(&s, one), (target, destination, 0));
    s.note_saved();
    assert!(ops(&s, source).is_empty(), "saving alone never authorizes source deletion");
    let mut reopened: mailcraft_model::Mailbox = serde_json::from_value(serde_json::to_value(&s.mailbox).unwrap()).unwrap();
    assert!(reopened.repair().is_empty());
    s = Session::new(reopened);
    assert_eq!(s.mailbox.message(one).unwrap().filing_source_account, source);
    assert_eq!(graph_mail_request(&s, target).unwrap().places.len(), 1);
    placed(&mut s, target, OWNER, &[made("AAkA-rule-one")]);
    assert_eq!(ops(&s, source), [delete(1)]);
    assert_eq!(s.run("rules.run", &json!({"folder": inbox, "id": rule})).unwrap()["matched"], 0);
    assert!(graph_mail_request(&s, target).unwrap().places.is_empty(), "already placed mail is not duplicated");
    deleted(&mut s, source, &[1]);
    let third = s.run("account.add", &json!({"email":"another-local@example.org"})).unwrap()["id"].as_u64().unwrap();
    let third_inbox = s.mailbox.folder_of_kind(third, FolderKind::Inbox).unwrap();
    s.run("mail.move", &json!({"id":one,"folder":third_inbox})).unwrap();
    assert_eq!(
        s.mailbox.message(one).unwrap().filing_source_account,
        source,
        "later filing does not recolor the original source as the last storage account"
    );
}

/// A second IMAP account, whose Inbox follows its server's "INBOX".
fn second_imap(s: &mut Session) -> Id {
    let servers = json!({"email": "blake@other.example", "incoming": {"host": "imap.other.example"}, "outgoing": {"host": "smtp.other.example"}});
    let b = s.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    let inbox = FolderDelta { remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 9, ..Default::default() };
    apply_sync(s, SyncResult { account: b, folders: vec![inbox], ..Default::default() }).unwrap();
    b
}

#[test]
fn a_message_whose_text_couldnt_be_read_here_leaves_no_server() {
    let unreadable =
        |s: &mut Session, id: Id| s.mailbox.message_mut(id).unwrap().kept = Some(Box::new(KeptBody { failed: true, ..Default::default() }));
    let (mut s, _, _) = imap();
    let ms = microsoft(&mut s, OWNER);
    let theirs = s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap();
    // Not into another account.
    let one = titled(&s, "One");
    unreadable(&mut s, one);
    let refused = s.run("mail.move", &json!({"ids": [one], "folder": theirs})).unwrap_err();
    assert!(refused.to_string().contains("The text of \"One\" couldn't be read on this computer"), "{refused}");
    // Not put on a server while it waits to go there.
    let two = titled(&s, "Two");
    s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    unreadable(&mut s, two);
    assert!(graph_mail_request(&s, ms).unwrap().places.is_empty());
    let (mut s, a, kept) = imap();
    let b = second_imap(&mut s);
    let two = titled(&s, "Two");
    s.run("mail.move", &json!({"ids": [two], "folder": s.mailbox.folder_of_kind(b, FolderKind::Inbox).unwrap()})).unwrap();
    unreadable(&mut s, two);
    assert!(sync_request(&s, b).unwrap().places.is_empty());
    assert!(ops(&s, a).is_empty(), "{:?}", ops(&s, a));
    // Onto this computer: its original stays on the server, saved or not.
    let three = titled(&s, "Three");
    s.run("mail.move", &json!({"ids": [three], "folder": kept})).unwrap();
    unreadable(&mut s, three);
    s.note_saved();
    assert!(ops(&s, a).is_empty(), "{:?}", ops(&s, a));
}

/// Microsoft's message "Two" (AAkA2, in its Inbox), moved into the IMAP account's Inbox, and what
/// Microsoft's delta then says of its folders (`pages`) before the IMAP server refuses the copy:
/// the session, the Microsoft account and the message.
fn refused_after(pages: Vec<MessagePage>) -> (Session, Id, Id) {
    let (mut s, a, ms, two) = moved_out_of_microsoft(pages);
    apply_sync(&mut s, SyncResult { account: a, unplaced: vec![two], ..Default::default() }).unwrap();
    (s, ms, two)
}

/// [`refused_after`] up to the refusal: the session, the IMAP account, the Microsoft account and
/// the message.
fn moved_out_of_microsoft(pages: Vec<MessagePage>) -> (Session, Id, Id, Id) {
    let (mut s, a, _) = imap();
    let ms = microsoft(&mut s, OWNER);
    let (theirs, inbox) = (s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap(), s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap());
    let two = titled(&s, "Two");
    s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    placed(&mut s, ms, OWNER, &[made("AAkA2")]);
    deleted(&mut s, a, &[2]);
    s.run("mail.move", &json!({"ids": [two], "folder": inbox})).unwrap();
    apply_graph_mail(&mut s, GraphMailResult { account: ms, email: OWNER.into(), pages, ..Default::default() }).unwrap();
    (s, a, ms, two)
}

#[test]
fn a_refused_move_out_of_microsoft_goes_back_only_where_the_original_still_is() {
    let removed = || MessagePage { folder: "in".into(), removed: vec!["AAkA2".into()], ..Default::default() };
    // Deleted on a phone meanwhile: kept on this computer.
    let (s, _, two) = refused_after(vec![removed()]);
    let m = s.mailbox.message(two).unwrap();
    assert_eq!((m.server.as_ref(), s.mailbox.folder(m.folder).unwrap().name.as_str()), (None, "Imported"));
    assert!(s.mailbox.pending.is_empty() && s.mailbox.queued.is_empty(), "{:?} {:?}", s.mailbox.pending, s.mailbox.queued);
    // Moved back into Microsoft instead: made there again, from the whole message here.
    let (mut s, _, ms, two) = moved_out_of_microsoft(vec![removed()]);
    s.run("mail.move", &json!({"ids": [two], "folder": s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap()})).unwrap();
    assert!(s.mailbox.message(two).unwrap().server.is_none());
    assert_eq!(graph_mail_request(&s, ms).unwrap().places.iter().map(|p| p.message).collect::<Vec<_>>(), [two]);
    // Moved into the Archive in Outlook meanwhile (its folders read in either order): back there.
    let archived = || {
        let there = GraphMessage { server: ServerMessage { id: "AAkA2".into(), folder: "ar".into(), ..Default::default() }, ..Default::default() };
        MessagePage { folder: "ar".into(), messages: vec![there], ..Default::default() }
    };
    for pages in [vec![removed(), archived()], vec![archived(), removed()]] {
        let (s, ms, two) = refused_after(pages);
        let m = s.mailbox.message(two).unwrap();
        assert_eq!(m.folder, s.mailbox.folder_of_kind(ms, FolderKind::Archive).unwrap());
        assert_eq!(m.server.as_ref().map(|x| (x.id.as_str(), x.folder.as_str())), Some(("AAkA2", "ar")));
    }
}

/// A message on this computer, whole, in `folder`.
fn kept_here(s: &mut Session, folder: Id, subject: &str) -> Id {
    let m = Message { folder, uid: 0, read: true, ..from_server(0, subject) };
    s.mailbox.add_message(m).unwrap()
}

/// The IMAP server took the message as `asked` gave it, and said where (`uid`, `uid_validity`; 0
/// when it didn't).
fn put(asked: &SyncRequest, message: Id, uid: u32, uid_validity: u32) -> Placed {
    let place = asked.places.iter().find(|p| p.message.id == message).unwrap();
    let flags = RemoteFlags { draft: false, ..RemoteFlags::of(&place.message, 0) };
    Placed { message, to_folder: place.to_folder, uid, uid_validity, flags, original: place.message.original.is_some() }
}

#[test]
fn moved_back_while_its_original_was_being_deleted_it_goes_on_its_server_again() {
    let (mut s, a, _) = imap();
    let ms = microsoft(&mut s, OWNER);
    let (theirs, inbox) = (s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap(), s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap());
    let two = titled(&s, "Two");
    s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    placed(&mut s, ms, OWNER, &[made("AAkA2")]);
    assert_eq!(ops(&s, a), [delete(2)]);
    // While the IMAP server deletes it, it is moved back there.
    s.run("mail.move", &json!({"ids": [two], "folder": inbox})).unwrap();
    assert_eq!(at(&s, two), (a, inbox, 2));
    deleted(&mut s, a, &[2]);
    // Only here now: put on the IMAP server again from the whole message. Microsoft's copy goes
    // only once it is there.
    assert_eq!(at(&s, two), (a, inbox, 0));
    let asked = sync_request(&s, a).unwrap();
    assert_eq!(asked.places.iter().map(|p| p.message.id).collect::<Vec<_>>(), [two]);
    let moved_out =
        |s: &Session| graph_mail_request(s, ms).unwrap().messages.iter().any(|c| matches!(c, MessageChange::MovedOut { id, .. } if id == "AAkA2"));
    assert!(!moved_out(&s) && !s.mailbox.queued.iter().any(|q| matches!(q, Queued::DeleteMessage { .. })), "{:?}", s.mailbox.queued);
    apply_sync(&mut s, SyncResult { account: a, placed: vec![put(&asked, two, 60, 7)], ..Default::default() }).unwrap();
    assert_eq!(at(&s, two), (a, inbox, 60));
    assert!(moved_out(&s));
}

#[test]
fn a_run_takes_so_much_mail_to_put_on_a_server_and_the_rest_waits() {
    let (mut s, a, kept) = imap();
    let ms = microsoft(&mut s, OWNER);
    let (inbox, theirs) = (s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap(), s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap());
    let big = |s: &mut Session, subject: &str| {
        let m = kept_here(s, kept, subject);
        s.mailbox.message_mut(m).unwrap().body.text = "x".repeat(usize::try_from(mailcraft_model::sync::PLACE_BYTES / 2).unwrap());
        m
    };
    let imap_ones: Vec<Id> = (0..3).map(|n| big(&mut s, &format!("Big {n}"))).collect();
    let graph_ones: Vec<Id> = (3..6).map(|n| big(&mut s, &format!("Big {n}"))).collect();
    s.run("mail.move", &json!({"ids": imap_ones, "folder": inbox})).unwrap();
    s.run("mail.move", &json!({"ids": graph_ones, "folder": theirs})).unwrap();
    // Two halves fill a run; the third waits for the next.
    assert_eq!((sync_request(&s, a).unwrap().places.len(), crate::cmd::account::unpushed(&s, a)), (2, 3));
    assert_eq!(graph_mail_request(&s, ms).unwrap().places.len(), 2);
}

#[test]
fn removing_an_account_puts_back_the_mail_its_server_wasnt_given_yet() {
    let (mut s, a, kept) = imap();
    let ms = microsoft(&mut s, OWNER);
    let (theirs, inbox) = (s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap(), s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap());
    let local = s.mailbox.folder(kept).unwrap().account;
    let (here, copied) = (kept_here(&mut s, kept, "From here"), kept_here(&mut s, kept, "Copied"));
    s.run("mail.move", &json!({"ids": [here], "folder": inbox})).unwrap();
    s.run("mail.copy", &json!({"ids": [copied], "folder": inbox})).unwrap();
    let two = titled(&s, "Two");
    s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    // The Microsoft account goes: "Two" is the IMAP server's message again.
    s.run("account.remove", &json!({"id": ms})).unwrap();
    assert_eq!(at(&s, two), (a, inbox, 2));
    // The IMAP account goes: what was moved in from this computer is back there; the copy goes
    // with the account, and its source stays.
    s.run("account.remove", &json!({"id": a})).unwrap();
    assert_eq!(at(&s, here), (local, kept, 0));
    assert_eq!(s.mailbox.messages.values().filter(|m| m.subject == "Copied").map(|m| m.folder).collect::<Vec<_>>(), [kept]);
    assert!(s.mailbox.queued.is_empty() && s.mailbox.pending.is_empty(), "{:?} {:?}", s.mailbox.queued, s.mailbox.pending);
}

#[test]
fn moved_back_while_its_original_was_deleted_and_the_answer_lost_it_is_kept_here() {
    let in_folder = |s: &Session, id: Id| s.mailbox.message(id).and_then(|m| s.mailbox.folder(m.folder)).map(|f| f.name.clone());
    // From an IMAP account to this computer and back while the server deletes the original;
    // the answer is lost, and the next listing hasn't got it.
    let (mut s, a, kept) = imap();
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    let two = titled(&s, "Two");
    s.run("mail.move", &json!({"ids": [two], "folder": kept})).unwrap();
    s.note_saved();
    assert_eq!(ops(&s, a), [delete(2)]);
    s.run("mail.move", &json!({"ids": [two], "folder": inbox})).unwrap();
    assert_eq!(at(&s, two), (a, inbox, 2));
    let listing =
        FolderDelta { remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 7, uid_seen: 4, removed: vec![2], ..Default::default() };
    apply_sync(&mut s, SyncResult { account: a, folders: vec![listing], ..Default::default() }).unwrap();
    assert_eq!(in_folder(&s, two).as_deref(), Some("Imported"));

    // From a Microsoft account and back while its run removes the server's copy, likewise.
    let (mut s, _, kept) = imap();
    let ms = microsoft(&mut s, OWNER);
    let theirs = s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap();
    let server = mailcraft_model::sync::ServerMessage { id: "AAkA7".into(), folder: "in".into(), ..Default::default() };
    let body = Body { text: "All of it.".into(), html: None };
    let m = s.mailbox.add_message(Message { folder: theirs, subject: "Receipt".into(), server: Some(server), body, ..Default::default() }).unwrap();
    s.run("mail.move", &json!({"ids": [m], "folder": kept})).unwrap();
    s.note_saved();
    assert!(!graph_mail_request(&s, ms).unwrap().messages.is_empty());
    s.run("mail.move", &json!({"ids": [m], "folder": theirs})).unwrap();
    let removed = MessagePage { folder: "in".into(), removed: vec!["AAkA7".into()], ..Default::default() };
    apply_graph_mail(&mut s, GraphMailResult { account: ms, email: OWNER.into(), pages: vec![removed], whole: true, ..Default::default() }).unwrap();
    assert_eq!(in_folder(&s, m).as_deref(), Some("Imported"));
}

#[test]
fn mail_from_another_mailbox_doesnt_go_into_an_outbox_where_it_would_be_sent() {
    let (mut s, a, kept) = imap();
    let ms = microsoft(&mut s, OWNER);
    let b = second_imap(&mut s);
    let local = s.mailbox.folder(kept).unwrap().account;
    let notes = s.mailbox.add_folder(local, None, "Notes").unwrap();
    let mine = s
        .mailbox
        .add_message(Message { folder: notes, subject: "Mine".into(), body: Body { text: "Mine.".into(), html: None }, ..Default::default() })
        .unwrap();
    let two = titled(&s, "Two");
    // A Microsoft account's Outbox sends what lies in it: refused.
    let ms_outbox = s.mailbox.folder_of_kind(ms, FolderKind::Outbox).unwrap();
    for command in ["mail.move", "mail.copy"] {
        for id in [two, mine] {
            let refused = s.run(command, &json!({"ids": [id], "folder": ms_outbox})).unwrap_err();
            assert_eq!(refused.to_string(), mailcraft_model::INTO_OUTBOX);
        }
    }
    assert!(s.mailbox.queued.is_empty() && s.mailbox.pending.is_empty());
    assert_eq!((at(&s, two).0, at(&s, mine).1), (a, notes));
    // An IMAP account's holds it, as it does what is moved there within the account (#607).
    let b_outbox = s.mailbox.folder_of_kind(b, FolderKind::Outbox).unwrap();
    s.run("mail.copy", &json!({"ids": [two], "folder": b_outbox})).unwrap();
    s.run("mail.move", &json!({"ids": [mine], "folder": b_outbox})).unwrap();
    assert_eq!(s.mailbox.messages_in(b_outbox).count(), 2);
    assert!(s.mailbox.messages_in(b_outbox).all(|m| m.held == mailcraft_model::MOVED_INTO_OUTBOX));
    assert!(sync_request(&s, b).unwrap().outbox.is_empty());
    // Back into the Outbox of the account it came from, while its original there waits to go:
    // out of Gmail into Microsoft and back, held; out of Microsoft to this computer and back,
    // refused.
    let (theirs, own) = (s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap(), s.mailbox.folder_of_kind(a, FolderKind::Outbox).unwrap());
    s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    let server = mailcraft_model::sync::ServerMessage { id: "AAkA7".into(), folder: "in".into(), ..Default::default() };
    let body = Body { text: "All of it.".into(), html: None };
    let receipt =
        s.mailbox.add_message(Message { folder: theirs, subject: "Receipt".into(), server: Some(server), body, ..Default::default() }).unwrap();
    s.run("mail.move", &json!({"ids": [receipt], "folder": kept})).unwrap();
    for command in ["mail.move", "mail.copy"] {
        let refused = s.run(command, &json!({"ids": [receipt], "folder": ms_outbox})).unwrap_err();
        assert_eq!(refused.to_string(), mailcraft_model::INTO_OUTBOX);
    }
    s.run("mail.move", &json!({"ids": [two], "folder": own})).unwrap();
    assert_eq!((at(&s, two).1, at(&s, receipt).1), (own, kept));
    assert_eq!(s.mailbox.message(two).unwrap().held, mailcraft_model::MOVED_INTO_OUTBOX);
    assert!(sync_request(&s, a).unwrap().outbox.is_empty());
}

#[test]
fn a_message_refused_after_leaving_an_outbox_comes_back_held_and_isnt_sent() {
    let (mut s, a, _) = imap();
    let b = second_imap(&mut s);
    let (outbox, theirs) = (s.mailbox.folder_of_kind(a, FolderKind::Outbox).unwrap(), s.mailbox.folder_of_kind(b, FolderKind::Inbox).unwrap());
    // A copy: no server has it, so the Outbox is all it can go back to.
    let two = titled(&s, "Two");
    let copy = s.run("mail.copy", &json!({"ids": [two], "folder": outbox})).unwrap()["copies"][0].as_u64().unwrap();
    s.run("mail.move", &json!({"ids": [copy], "folder": theirs})).unwrap();
    assert!(s.mailbox.message(copy).unwrap().held.is_empty());
    apply_sync(&mut s, SyncResult { account: b, unplaced: vec![copy], ..Default::default() }).unwrap();
    assert_eq!(at(&s, copy), (a, outbox, 0));
    assert_eq!(s.mailbox.message(copy).unwrap().held, mailcraft_model::MOVED_INTO_OUTBOX);
    assert!(sync_request(&s, a).unwrap().outbox.is_empty(), "it would go to everybody it names");
}

fn marker(s: &Session, id: Id) -> String {
    s.mailbox.message(id).unwrap().placed.clone()
}

/// Delete `folder` for good: into Deleted Items first when it isn't there yet. An IMAP account's
/// folder goes at once and its mail into Deleted Items (v0.12.14): that mail is deleted for good
/// from there.
fn delete_for_good(s: &mut Session, folder: Id) {
    let tree = s.mailbox.subtree(folder);
    let held: Vec<Id> = s.mailbox.messages.values().filter(|m| tree.contains(&m.folder)).map(|m| m.id).collect();
    while s.mailbox.folder(folder).is_some() {
        s.run("folder.delete", &json!({"id": folder})).unwrap();
    }
    let left: Vec<Id> = held.into_iter().filter(|id| s.mailbox.message(*id).is_some()).collect();
    if !left.is_empty() {
        s.run("mail.deletePermanently", &json!({"ids": left})).unwrap();
    }
}

#[test]
fn a_folder_deleted_for_good_with_mail_moved_into_it_takes_its_original_along() {
    // Into a folder of another IMAP account, not put there yet: deleted on the first server, as
    // a message deleted for good is, and nothing is put on the second.
    let (mut s, a, _) = imap();
    let b = second_imap(&mut s);
    let parent = s.mailbox.folder_of_kind(b, FolderKind::Inbox).unwrap();
    let projects = s.run("folder.new", &json!({"parent": parent, "name": "Projects"})).unwrap()["id"].as_u64().unwrap();
    let two = titled(&s, "Two");
    s.run("mail.move", &json!({"ids": [two], "folder": projects})).unwrap();
    delete_for_good(&mut s, projects);
    assert_eq!(ops(&s, a), [delete(2)]);
    assert!(sync_request(&s, b).unwrap().places.is_empty() && s.mailbox.queued.is_empty(), "{:?}", s.mailbox.queued);
    // Within the IMAP account, the same.
    let (mut s, a, _) = imap();
    let projects = FolderDelta { remote: "Projects".into(), kind: FolderKind::Custom, uid_validity: 12, ..Default::default() };
    apply_sync(&mut s, SyncResult { account: a, folders: vec![projects], ..Default::default() }).unwrap();
    let projects = s.mailbox.folders.iter().find(|f| f.remote == "Projects").unwrap().id;
    let one = titled(&s, "One");
    s.run("mail.move", &json!({"ids": [one], "folder": projects})).unwrap();
    delete_for_good(&mut s, projects);
    assert!(ops(&s, a).contains(&delete(1)), "{:?}", ops(&s, a));
    // Out of Microsoft into the IMAP account: deleted on Microsoft's server.
    let (mut s, a, ms) = {
        let (mut s, a, _) = imap();
        let ms = microsoft(&mut s, OWNER);
        let two = titled(&s, "Two");
        s.run("mail.move", &json!({"ids": [two], "folder": s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap()})).unwrap();
        placed(&mut s, ms, OWNER, &[made("AAkA2")]);
        deleted(&mut s, a, &[2]);
        (s, a, ms)
    };
    let projects = FolderDelta { remote: "Projects".into(), kind: FolderKind::Custom, uid_validity: 12, ..Default::default() };
    apply_sync(&mut s, SyncResult { account: a, folders: vec![projects], ..Default::default() }).unwrap();
    let projects = s.mailbox.folders.iter().find(|f| f.remote == "Projects").unwrap().id;
    s.run("mail.move", &json!({"ids": [titled(&s, "Two")], "folder": projects})).unwrap();
    delete_for_good(&mut s, projects);
    let asked = graph_mail_request(&s, ms).unwrap().messages;
    assert!(asked.iter().any(|c| matches!(c, MessageChange::Delete { id } if id == "AAkA2")), "{asked:?}");
    assert!(sync_request(&s, a).unwrap().places.is_empty());
    // Within the Microsoft account, not moved on its server yet: deleted where the server has
    // it. What the server has in the folder goes with the folder there.
    let mut s = Session::empty();
    let ms = microsoft(&mut s, OWNER);
    let folder = |id: &str, name: &str, kind| GraphFolder { id: id.into(), name: name.into(), kind, ..Default::default() };
    let folders = vec![
        folder("in", "Inbox", FolderKind::Inbox),
        folder("pr", "Projects", FolderKind::Custom),
        folder("de", "Deleted Items", FolderKind::Deleted),
    ];
    let listing =
        GraphMailResult { account: ms, email: OWNER.into(), listing: Some(FolderListing { folders, complete: true }), ..Default::default() };
    apply_graph_mail(&mut s, listing).unwrap();
    let (inbox, projects) = (s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap(), s.mailbox.folder_by_server(ms, "pr").unwrap());
    let on_server = |id: &str, folder: &str| Some(ServerMessage { id: id.into(), folder: folder.into(), ..Default::default() });
    let receipt =
        s.mailbox.add_message(Message { folder: inbox, subject: "Receipt".into(), server: on_server("AAkA7", "in"), ..Default::default() }).unwrap();
    s.mailbox.add_message(Message { folder: projects, subject: "Notes".into(), server: on_server("AAkA8", "pr"), ..Default::default() }).unwrap();
    s.run("mail.move", &json!({"ids": [receipt], "folder": projects})).unwrap();
    delete_for_good(&mut s, projects);
    let asked = graph_mail_request(&s, ms).unwrap().messages;
    let deletes: Vec<&str> = asked.iter().filter_map(|c| if let MessageChange::Delete { id } = c { Some(id.as_str()) } else { None }).collect();
    assert_eq!(deletes, ["AAkA7"], "{asked:?}");
}

#[test]
fn moving_many_at_once_does_what_moving_each_in_turn_does() {
    // Mail in every state a move meets: a move waiting on its server, a copy waiting to be put on
    // one, a message being moved out of Microsoft, and plain server mail.
    let (mut s, a, kept) = imap();
    let ms = microsoft(&mut s, OWNER);
    let b = second_imap(&mut s);
    let (archive, theirs) = (s.mailbox.folder_of_kind(a, FolderKind::Archive).unwrap(), s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap());
    let (one, two, three) = (titled(&s, "One"), titled(&s, "Two"), titled(&s, "Three"));
    s.run("mail.move", &json!({"ids": [one], "folder": archive})).unwrap();
    s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    let here = kept_here(&mut s, kept, "From here");
    s.run("mail.move", &json!({"ids": [here], "folder": theirs})).unwrap();
    let server = ServerMessage { id: "AAkA7".into(), folder: "in".into(), ..Default::default() };
    let body = Body { text: "All of it.".into(), html: None };
    let out = s.mailbox.add_message(Message { folder: theirs, subject: "Receipt".into(), server: Some(server), body, ..Default::default() }).unwrap();
    s.run("mail.move", &json!({"ids": [out], "folder": kept})).unwrap();
    let ids = [one, two, three, here, out];
    let folders =
        [kept, archive, s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap(), theirs, s.mailbox.folder_of_kind(b, FolderKind::Inbox).unwrap()];
    // All but the part of a copy's marker that nobody knows.
    let known = |mut mb: mailcraft_model::Mailbox| {
        for q in &mut mb.queued {
            if let Queued::PlaceMessage { marker, .. } = q {
                *marker = marker.rsplit_once('-').map(|(known, _)| known.to_string()).unwrap_or_default();
            }
        }
        serde_json::to_value(&mb).unwrap()
    };
    for folder in folders {
        let (mut together, mut each) = (s.mailbox.clone(), s.mailbox.clone());
        let moved = together.move_messages(&ids, folder).unwrap();
        for id in ids {
            each.move_message(id, folder).unwrap();
        }
        assert_eq!(known(together), known(each), "into {folder}");
        assert_eq!(moved.len(), ids.iter().filter(|id| s.mailbox.message(**id).is_some_and(|m| m.folder != folder)).count());
    }
}

#[test]
fn ids_named_wrongly_never_move_or_copy_the_selected_message_onto_another_server() {
    let (mut s, a, _) = imap();
    let ms = microsoft(&mut s, OWNER);
    let theirs = s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap();
    let (one, two) = (titled(&s, "One"), titled(&s, "Two"));
    s.run("mail.select", &json!({"ids": [one]})).unwrap();
    // What a look-up that found nothing gives, an id as text, zero, a fraction, a list with a
    // wrong entry, or both at once names no message: the selected one isn't taken instead.
    let wrong = [
        json!({"id": null}),
        json!({"id": "2"}),
        json!({"id": 0}),
        json!({"id": 2.5}),
        json!({"ids": null}),
        json!({"ids": "2"}),
        json!({"ids": []}),
        json!({"ids": [two, "x"]}),
        json!({"id": two, "ids": [two]}),
    ];
    for command in ["mail.move", "mail.copy"] {
        for params in &wrong {
            let mut params = params.clone();
            params["folder"] = json!(theirs);
            assert!(s.run(command, &params).is_err(), "{command} {params}");
            // An agent's are refused before the owner is asked about the selected one.
            assert!(matches!(crate::agent::check(&s, command, &params, &[]), crate::agent::Verdict::Refuse(_)), "{command} {params}");
        }
    }
    assert!(s.mailbox.queued.is_empty() && s.mailbox.pending.is_empty());
    assert_eq!((at(&s, one).0, at(&s, two).0, s.mailbox.messages.len()), (a, a, 4));
    // Left out, they mean the selection, as ever; one id, the message it names.
    s.run("mail.copy", &json!({"id": two, "folder": theirs})).unwrap();
    assert_eq!(s.sel.messages, [one]);
    s.run("mail.move", &json!({"folder": theirs})).unwrap();
    assert_eq!((at(&s, one).0, at(&s, two).0, s.mailbox.messages.len()), (ms, a, 5));
}

#[test]
fn an_agents_private_cross_account_filing_needs_no_send_grant() {
    use crate::agent::{Access, Verdict, check, classify, describe};
    let (mut s, a, kept) = imap();
    let ms = microsoft(&mut s, OWNER);
    let b = second_imap(&mut s);
    let (theirs, other) = (s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap(), s.mailbox.folder_of_kind(b, FolderKind::Inbox).unwrap());
    let archive = s.mailbox.folder_of_kind(a, FolderKind::Archive).unwrap();
    let two = titled(&s, "Two");
    let mine = kept_here(&mut s, kept, "Mine");
    for command in ["mail.move", "mail.copy"] {
        // Ordinary filing between private accounts is reversible, not a send.
        for (id, folder) in [(two, theirs), (two, other), (mine, theirs), (mine, other)] {
            assert_eq!(classify(&s, command, &json!({"ids": [id], "folder": folder})), Access::Safe, "{command} {id} {folder}");
        }
        // Within its account, or onto this computer: as ever.
        for (id, folder) in [(two, archive), (two, kept)] {
            assert_eq!(classify(&s, command, &json!({"ids": [id], "folder": folder})), Access::Safe, "{command} {id} {folder}");
        }
        // Agents must still name messages, rather than use the window selection.
        s.run("mail.select", &json!({"ids": [two]})).unwrap();
        assert!(matches!(check(&s, command, &json!({"folder": theirs}), &[]), Verdict::Refuse(_)), "{command}");
        assert_eq!(classify(&s, command, &json!({"id": null, "folder": theirs})), Access::Safe, "{command}");
    }
    // The question says what goes where.
    let what = describe(&s, "mail.move", &json!({"ids": [two], "folder": theirs}));
    assert!(what.starts_with("move 1 message (\u{201c}Two\u{201d}) onto the server of owner@example.org, into \u{201c}Inbox\u{201d}"), "{what}");
}

#[test]
fn filing_rules_work_without_owner_prompts_across_accounts_and_keep_precise_descriptions() {
    use crate::agent::{Access, classify, describe};
    let (mut s, a, kept) = imap();
    let b = second_imap(&mut s);
    let (inbox, other) = (s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap(), s.mailbox.folder_of_kind(b, FolderKind::Inbox).unwrap());
    let two = titled(&s, "Two");
    let rule = |folder: Id| json!({"name": "R", "account": a, "conditions": [{"type": "subjectContains", "value": "two"}], "actions": [{"type": "moveTo", "value": folder}]});
    // Filing between configured accounts is a permitted rule operation (fork consent policy:
    // only mail-deleting rules ask the owner).
    assert_eq!(classify(&s, "rules.add", &rule(other)), Access::Safe);
    assert_eq!(classify(&s, "rules.add", &rule(kept)), Access::Safe);
    assert_eq!(classify(&s, "rules.fromMessage", &json!({"id": two, "folder": other})), Access::Safe);
    assert_eq!(classify(&s, "rules.fromMessage", &json!({"id": two, "folder": kept})), Access::Safe);
    // Made from a message of the account it files into: the rule is for that account's mail
    // alone (#566), which stays on its server.
    assert_eq!(classify(&s, "rules.fromMessage", &json!({"id": two, "folder": inbox})), Access::Safe);
    let made = s.run("rules.add", &rule(other)).unwrap()["id"].as_u64().unwrap();
    assert_eq!(classify(&s, "rules.run", &json!({"folder": inbox})), Access::Safe);
    assert_eq!(classify(&s, "rules.run", &json!({"folder": other})), Access::Safe);
    s.run("rules.enable", &json!({"id": made, "value": false})).unwrap();
    assert_eq!(classify(&s, "rules.run", &json!({"folder": inbox})), Access::Safe);
    assert_eq!(classify(&s, "rules.enable", &json!({"id": made})), Access::Safe);
    assert_eq!(classify(&s, "rules.enable", &json!({"id": made, "value": false})), Access::Safe);
    // The question says where the mail goes.
    let what = describe(&s, "rules.add", &rule(other));
    assert!(what.contains("onto the server of blake@other.example, into"), "{what}");
    let what = describe(&s, "rules.fromMessage", &json!({"id": two, "folder": other}));
    assert!(what.contains("onto the server of blake@other.example, into"), "{what}");
    s.run("rules.enable", &json!({"id": made, "value": true})).unwrap();
    let what = describe(&s, "rules.run", &json!({"folder": inbox}));
    assert!(what.contains("which move mail onto the server of blake@other.example"), "{what}");
    // One rule named: "which moves".
    let what = describe(&s, "rules.run", &json!({"folder": inbox, "id": made}));
    assert!(what.contains("which moves mail onto the server of blake@other.example"), "{what}");
    // A rule for one account's mail that files it in that account's own folder puts nothing on
    // another server: switched on, or named to run over another account's folder.
    let own = json!({"name": "Own", "account": b, "conditions": [{"type": "subjectContains", "value": "two"}], "actions": [{"type": "moveTo", "value": other}]});
    let own = s.run("rules.add", &own).unwrap()["id"].as_u64().unwrap();
    s.run("rules.enable", &json!({"id": own, "value": false})).unwrap();
    assert_eq!(classify(&s, "rules.enable", &json!({"id": own})), Access::Safe);
    s.run("rules.enable", &json!({"id": own, "value": true})).unwrap();
    assert_eq!(classify(&s, "rules.run", &json!({"folder": inbox, "id": own})), Access::Safe);
    assert_eq!(classify(&s, "rules.run", &json!({"folder": inbox, "id": made})), Access::Safe);
    // The question for one rule names where that rule files, not the other rules' places: with
    // many, it would be too long to be asked.
    for n in 0..40 {
        let more = json!({"name": format!("B{n}"), "account": b, "conditions": [{"type": "hasAttachment"}], "actions": [{"type": "moveTo", "value": other}]});
        s.run("rules.add", &more).unwrap();
    }
    let what = describe(&s, "rules.run", &json!({"folder": inbox, "id": made}));
    assert_eq!(what.matches("blake@other.example").count(), 1, "{what}");
}

#[test]
fn a_rule_files_new_microsoft_mail_into_gmail_once_it_has_come_down_whole() {
    let (mut s, a, _) = imap();
    let ms = microsoft(&mut s, OWNER);
    let gmail = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    let inbox = s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap();
    // Read once already: what comes now is new mail, which the rules sort.
    s.mailbox.folder_mut(inbox).unwrap().server.as_mut().unwrap().caught_up = true;
    let rule = json!({"name": "Rota", "account": ms, "conditions": [{"type": "subjectContains", "value": "rota"}], "actions": [{"type": "moveTo", "value": gmail}]});
    s.run("rules.add", &rule).unwrap();
    let there = GraphMessage {
        server: ServerMessage { id: "R1".into(), folder: "in".into(), ..Default::default() },
        from: Address::new("", "boss@example.org"),
        subject: "Rota".into(),
        message_id: "rota@example.org".into(),
        ..Default::default()
    };
    let page = MessagePage { folder: "in".into(), messages: vec![there], ..Default::default() };
    apply_graph_mail(&mut s, GraphMailResult { account: ms, email: OWNER.into(), pages: vec![page], partial: true, ..Default::default() }).unwrap();
    // Filed at once, as only its headers and preview: Microsoft's run fetches it whole first,
    // and Gmail is given nothing of it until then.
    let rota = titled(&s, "Rota");
    assert_eq!((at(&s, rota), s.mailbox.message(rota).unwrap().unfetched), ((a, gmail, 0), true));
    let fetch = crate::cmd::graph_down::fetch_queue_passing_over(&s.mailbox, ms, 10, 1_800_000_000, &Default::default());
    assert_eq!(fetch, ["R1"]);
    assert!(sync_request(&s, a).unwrap().places.is_empty());
    let mime = b"Message-ID: <rota@example.org>\r\nFrom: boss@example.org\r\nSubject: Rota\r\nX-MS-Exchange-Organization-AuthAs: Internal\r\n\r\nThe rota, all of it.\r\n".to_vec();
    let fetched = vec![mailcraft_model::sync::GraphFetched { id: "R1".into(), mime }];
    let result = mailcraft_model::sync::GraphFetchResult { account: ms, email: OWNER.into(), fetched, ..Default::default() };
    crate::cmd::graph_mail::apply_graph_fetch(&mut s, result).unwrap();
    // Whole: Gmail is given it, and once Gmail has it, Microsoft's original goes.
    let asked = sync_request(&s, a).unwrap();
    assert_eq!(asked.places.iter().map(|p| p.message.body.text.as_str()).collect::<Vec<_>>(), ["The rota, all of it."]);
    // Microsoft's word that it came from inside the organisation stays behind (#781).
    assert!(asked.places.iter().all(|p| p.message.headers.is_empty()), "{:?}", asked.places[0].message.headers);
    apply_sync(&mut s, SyncResult { account: a, placed: vec![put(&asked, rota, 40, 7)], ..Default::default() }).unwrap();
    assert_eq!(at(&s, rota), (a, gmail, 40));
    let changes = graph_mail_request(&s, ms).unwrap().messages;
    assert!(changes.iter().any(|c| matches!(c, MessageChange::MovedOut { message, id, .. } if *message == rota && id == "R1")), "{changes:?}");
}

/// A message of the Microsoft account `ms`, whole here, that its server has as `id` in its Inbox.
fn receipt(s: &mut Session, ms: Id, id: &str) -> Id {
    let folder = s.mailbox.folder_of_kind(ms, FolderKind::Inbox).unwrap();
    let server = ServerMessage { id: id.into(), folder: "in".into(), ..Default::default() };
    let body = Body { text: "Paid.".into(), html: None };
    s.mailbox.add_message(Message { folder, subject: "Receipt".into(), body, server: Some(server), ..Default::default() }).unwrap()
}
