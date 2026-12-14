// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Folders made here whose mail a run put on an IMAP server, and whose answer was never kept (the
//! program closed): the next runs, taken in piece by piece as the app takes them, find the
//! mailboxes that run made and tie the waiting folders to them (#2036). Never a second folder for
//! the same mailbox, with the mail here twice and the first folder waiting for good. Against the
//! in-process fake IMAP server; every message is invented and nothing leaves this machine.
#![cfg(not(target_arch = "wasm32"))]
#![allow(dead_code)]

#[path = "../../../crates/net/src/fake.rs"]
mod fake;

use std::sync::atomic::AtomicBool;

use fake::{Fake, FakeImap, FakeMailbox, FakeMessage, ImapWorld};
use mailcraft_engine::Session;
use mailcraft_engine::cmd::account::{SyncTotals, apply_sync_part, sync_request};
use mailcraft_model::{Address, Body, FolderKind, Id, Mailbox, Message};
use serde_json::{Value, json};

const PASSWORD: &str = "hunter2";
/// Friday 2027-01-15 08:00 UTC.
const NOW: i64 = 1_800_000_000;

fn mailbox(raw: &str, flags: &str, uid_validity: u32) -> FakeMailbox {
    FakeMailbox { raw: raw.into(), flags: flags.into(), uid_validity, messages: Vec::new(), refuse_open: false, next_uid: 0 }
}

/// A message on the server.
fn on_server(uid: u32, subject: &str) -> FakeMessage {
    let body = format!(
        "From: Bob <bob@example.org>\r\nTo: Ada <ada@example.org>\r\nSubject: {subject}\r\nDate: Tue, 01 Jul 2003 10:52:37 +0200\r\n\
         Message-ID: <{}@example.org>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nThe body of {subject}.\r\n",
        subject.to_lowercase()
    );
    FakeMessage { uid, flags: "\\Seen".into(), internal_date: " 1-Jul-2003 09:52:37 +0000".into(), body: body.into_bytes(), claimed_size: None }
}

fn world() -> ImapWorld {
    ImapWorld {
        user: "ada@example.org".into(),
        password: PASSWORD.into(),
        can_move: true,
        uidplus: true,
        mailboxes: vec![mailbox("INBOX", "\\HasNoChildren", 11), mailbox("Trash", "\\HasNoChildren \\Trash", 12)],
        ..Default::default()
    }
}

fn servers(imap: &FakeImap) -> Value {
    json!({
        "email": "ada@example.org", "displayName": "Ada",
        "incoming": {"host": "127.0.0.1", "port": imap.port, "security": "none"},
        "outgoing": {"host": "127.0.0.1", "port": 1, "security": "none"},
    })
}

/// One Send/Receive taken in as the app takes it: piece by piece, in the order they come. The
/// problems it said.
fn run_in_pieces(s: &mut Session, account: Id) -> Vec<String> {
    let mut request = sync_request(s, account).unwrap();
    request.password = PASSWORD.into();
    let mut pieces = Vec::new();
    mailcraft_net::sync_with(&request, &AtomicBool::new(false), &mut |piece| pieces.push(piece));
    let mut totals = SyncTotals::default();
    let mut said = Vec::new();
    for piece in pieces {
        said.extend(piece.errors.clone());
        apply_sync_part(s, &mut totals, piece).unwrap();
    }
    assert!(s.mailbox.clone().repair().is_empty(), "{:?}", s.mailbox.clone().repair());
    said
}

/// A message on this computer, in folder `folder` of the local account.
fn local(s: &mut Session, folder: Id, subject: &str) -> Id {
    let m = Message {
        folder,
        subject: subject.into(),
        message_id: format!("{}@example.org", subject.to_lowercase()),
        from: Address::new("Bob", "bob@example.org"),
        read: true,
        date: NOW - 7_200,
        received: NOW - 7_000,
        body: Body { text: format!("All of {subject}."), html: None },
        ..Default::default()
    };
    s.mailbox.add_message(m).unwrap()
}

struct Rig {
    imap: FakeImap,
    s: Session,
    account: Id,
    /// The folder of the local account mail is moved from.
    kept: Id,
}

impl Rig {
    /// The IMAP account read once, and a folder of the local account.
    fn new() -> Rig {
        Rig::with(world())
    }

    /// The same, against a server of its own.
    fn with(world: ImapWorld) -> Rig {
        let imap = Fake::imap(world);
        let mut s = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
        let account = s.run("account.add", &servers(&imap)).unwrap()["id"].as_u64().unwrap();
        assert_eq!(run_in_pieces(&mut s, account), Vec::<String>::new());
        let local_account = s.mailbox.local_account();
        let kept = s.mailbox.add_folder(local_account, None, "Kept").unwrap();
        Rig { imap, s, account, kept }
    }

    /// A folder made here under `parent`.
    fn made_here(&mut self, parent: Id, name: &str) -> Id {
        self.s.run("folder.new", &json!({"parent": parent, "name": name})).unwrap()["id"].as_u64().unwrap()
    }

    /// A folder made here at the top of the account.
    fn made_at_top(&mut self, name: &str) -> Id {
        self.s.run("folder.new", &json!({"parent": null, "account": self.account, "name": name})).unwrap()["id"].as_u64().unwrap()
    }

    /// A message from the local account moved into `folder`.
    fn moved_into(&mut self, folder: Id, subject: &str) -> Id {
        let id = local(&mut self.s, self.kept, subject);
        self.s.run("mail.move", &json!({"ids": [id], "folder": folder})).unwrap();
        id
    }

    /// A run that puts what waits on the server, after which the program closes before what it
    /// brought back is kept: the mailbox file is as it was before it.
    fn lost_run(&mut self) {
        let saved = serde_json::to_value(&self.s.mailbox).unwrap();
        let mut request = sync_request(&self.s, self.account).unwrap();
        request.password = PASSWORD.into();
        let _lost = mailcraft_net::sync(&request);
        self.s = Session::at(serde_json::from_value::<Mailbox>(saved).unwrap(), NOW, 0);
    }

    fn inbox(&self) -> Id {
        self.s.mailbox.folder_of_kind(self.account, FolderKind::Inbox).unwrap()
    }

    /// The account's folders that follow server mailbox `remote`.
    fn following(&self, remote: &str) -> Vec<Id> {
        self.s.mailbox.folders.iter().filter(|f| f.account == self.account && f.remote == remote).map(|f| f.id).collect()
    }

    /// How many messages here have that subject, and the UIDs they have.
    fn here(&self, subject: &str) -> Vec<u32> {
        self.s.mailbox.messages.values().filter(|m| m.subject == subject).map(|m| m.uid).collect()
    }

    /// The subjects the server has in a mailbox.
    fn on_server(&self, raw: &str) -> usize {
        self.imap.world().mailbox(raw).messages.len()
    }

    /// The folders here that hold a message with that subject, one for each copy.
    fn where_is(&self, subject: &str) -> Vec<Id> {
        self.s.mailbox.messages.values().filter(|m| m.subject == subject).map(|m| m.folder).collect()
    }
}

#[test]
fn the_mailbox_a_lost_run_made_is_the_waiting_folders_and_its_mail_is_here_once() {
    let mut r = Rig::new();
    let inbox = r.inbox();
    let acme = r.made_here(inbox, "Acme");
    r.moved_into(acme, "Report");
    r.lost_run();
    assert_eq!(r.on_server("INBOX/Acme"), 1);
    assert_eq!(r.s.mailbox.folder(acme).map(|f| f.remote.clone()), Some(String::new()));
    for _ in 0..2 {
        assert_eq!(run_in_pieces(&mut r.s, r.account), Vec::<String>::new());
        assert_eq!(r.following("INBOX/Acme"), [acme]);
        assert_eq!(r.here("Report"), [1]);
    }
    // And what is moved there afterwards goes up, as into any folder the server has.
    r.moved_into(acme, "Second");
    assert_eq!(run_in_pieces(&mut r.s, r.account), Vec::<String>::new());
    assert_eq!(r.on_server("INBOX/Acme"), 2);
    assert_eq!(r.here("Second").len(), 1);
    assert_eq!(r.following("INBOX/Acme"), [acme]);
}

#[test]
fn mail_moved_within_the_account_into_a_folder_made_here_is_there_once() {
    let mut world = world();
    world.mailboxes[0].messages = vec![on_server(1, "Hello")];
    let mut r = Rig::with(world);
    let hello = r.s.mailbox.messages.values().find(|m| m.subject == "Hello").map(|m| m.id).unwrap();
    let inbox = r.inbox();
    let acme = r.made_here(inbox, "Acme");
    r.s.run("mail.move", &json!({"ids": [hello], "folder": acme})).unwrap();
    r.lost_run();
    assert_eq!(r.on_server("INBOX/Acme"), 1);
    for _ in 0..2 {
        assert_eq!(run_in_pieces(&mut r.s, r.account), Vec::<String>::new());
        assert_eq!(r.following("INBOX/Acme"), [acme]);
        let copies: Vec<Id> = r.s.mailbox.messages.values().filter(|m| m.subject == "Hello").map(|m| m.folder).collect();
        assert_eq!(copies, [acme]);
    }
}

#[test]
fn a_mailbox_another_program_made_meanwhile_is_the_waiting_folders_and_mail_goes_both_ways() {
    // Before the run that would make it, another mail program makes `INBOX/Acme`, with a message
    // of its own in it. It is the mailbox of "Acme" here, which waits for one: the message moved
    // into "Acme" here goes up into it, the server's comes down into "Acme", and neither is here
    // twice.
    let mut r = Rig::new();
    let inbox = r.inbox();
    let acme = r.made_here(inbox, "Acme");
    r.moved_into(acme, "Report");
    r.imap.world().mailboxes.push(FakeMailbox { messages: vec![on_server(1, "Plan")], next_uid: 2, ..mailbox("INBOX/Acme", "\\HasNoChildren", 61) });
    let folders = r.s.mailbox.folders.len();
    for _ in 0..2 {
        assert_eq!(run_in_pieces(&mut r.s, r.account), Vec::<String>::new());
        assert_eq!(r.following("INBOX/Acme"), [acme]);
        assert_eq!(r.s.mailbox.folders.len(), folders);
        assert_eq!(r.on_server("INBOX/Acme"), 2);
        assert_eq!((r.where_is("Report"), r.where_is("Plan")), (vec![acme], vec![acme]));
    }
}

#[test]
fn a_connection_lost_while_the_look_is_made_hands_nothing_over_and_the_next_run_decides() {
    // As in `a_mailbox_a_lost_run_made_that_the_server_then_flags_for_a_job_is_the_folders`,
    // moved from the Inbox; the connection goes while the look is made: as the Inbox is opened,
    // as it is asked what it still holds, as `Junk` is searched, or as a message found there is
    // read. (The look comes right after the list, before the run opens any mailbox.) Neither the
    // list nor the waiting folder's mailbox is handed over (the account's Junk folder would have
    // had it): the next run looks again, and the mailbox is the folder's.
    let steps = [("EXAMINE", "INBOX"), ("UID FETCH 1 (UID FLAGS)", "INBOX"), ("HEADER Message-ID", "Junk"), ("BODY.PEEK[HEADER]", "Junk")];
    for (cut_at, read) in steps {
        let mut world = world();
        world.mailboxes[0].messages = vec![on_server(1, "Report")];
        let mut r = Rig::with(world);
        let made = r.made_at_top("Junk");
        let report = r.s.mailbox.messages.values().find(|m| m.subject == "Report").map(|m| m.id).unwrap();
        r.s.run("mail.move", &json!({"ids": [report], "folder": made})).unwrap();
        r.lost_run();
        let junk = r.s.mailbox.folder_of_kind(r.account, FolderKind::Junk).unwrap();
        {
            let mut world = r.imap.world();
            world.mailboxes.iter_mut().find(|m| m.raw == "Junk").unwrap().flags = "\\HasNoChildren \\Junk".into();
            world.hang_up_on = Some(cut_at.into());
        }
        let said = run_in_pieces(&mut r.s, r.account);
        assert_eq!(said.len(), 1, "cut at {cut_at}: {said:?}");
        assert!(said[0].starts_with(&format!("Couldn't read \"{read}\"")), "cut at {cut_at}: {said:?}");
        assert_eq!(r.following("Junk"), Vec::<Id>::new(), "cut at {cut_at}: {said:?}");
        assert_eq!(r.s.mailbox.folder(junk).map(|f| f.remote.clone()), Some(String::new()));
        r.imap.world().hang_up_on = None;
        for _ in 0..2 {
            assert_eq!(run_in_pieces(&mut r.s, r.account), Vec::<String>::new(), "cut at {cut_at}");
            assert_eq!(r.following("Junk"), [made], "cut at {cut_at}");
            assert_eq!(r.s.mailbox.folder(junk).map(|f| f.remote.clone()), Some(String::new()));
            assert_eq!(r.where_is("Report"), [made], "cut at {cut_at}");
        }
    }
}
