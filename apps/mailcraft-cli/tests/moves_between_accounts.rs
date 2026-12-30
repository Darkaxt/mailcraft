// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Mail moved between accounts from end to end (#451): a Gmail account against the in-process
//! fake IMAP server and a Microsoft account against the Graph stand-in, with the engine's
//! requests and `mailcraft-net` in between, both ways, and into a second IMAP account and from
//! this computer. The original stays on its server until the copy is made on the other one, or
//! until the message is whole in the mailbox file on this computer; a copy that is refused leaves
//! it there, and one whose answer was lost is found again rather than made twice. Nothing here
//! leaves this machine; every message is invented.
#![cfg(not(target_arch = "wasm32"))]
#![allow(dead_code)]

#[path = "../../../crates/net/src/fake.rs"]
mod fake;

use std::sync::atomic::AtomicBool;

use fake::{Fake, FakeImap, FakeMailbox, FakeMessage, ImapWorld};
use mailcraft_engine::Session;
use mailcraft_engine::cmd::account::{apply_sync, sync_request};
use mailcraft_engine::cmd::graph_mail::{apply_graph_fetch, apply_graph_mail, graph_fetch_request, graph_mail_request};
use mailcraft_model::sync::SyncResult;
use mailcraft_model::{FolderKind, Id, Mailbox};
use mailcraft_net::graph::standin::{StandIn, TOKEN};
use serde_json::{Value, json};

const PASSWORD: &str = "hunter2";
/// Friday 2027-01-15 08:00 UTC.
const NOW: i64 = 1_800_000_000;

fn message(uid: u32, flags: &str, subject: &str) -> FakeMessage {
    let body = format!(
        "From: Bob <bob@example.org>\r\nTo: Ada <ada@example.org>\r\nSubject: {subject}\r\nDate: Tue, 01 Jul 2003 10:52:37 +0200\r\n\
         Message-ID: <{}@example.org>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nThe body of {subject}.\r\n",
        subject.to_lowercase()
    );
    FakeMessage { uid, flags: flags.into(), internal_date: " 1-Jul-2003 09:52:37 +0000".into(), body: body.into_bytes(), claimed_size: None }
}

fn mailbox(raw: &str, flags: &str, uid_validity: u32, messages: Vec<FakeMessage>) -> FakeMailbox {
    FakeMailbox { raw: raw.into(), flags: flags.into(), uid_validity, messages, refuse_open: false, next_uid: 0 }
}

/// A Gmail account, as Google describes it for IMAP: labels as mailboxes, and every message that
/// is not in the trash also in all mail.
fn gmail() -> ImapWorld {
    let inbox = vec![message(1, "\\Seen", "One"), message(2, "\\Seen", "Two"), message(3, "", "Three"), message(4, "", "Four")];
    ImapWorld {
        user: "ada@example.org".into(),
        password: PASSWORD.into(),
        can_move: true,
        uidplus: true,
        gmail: true,
        mailboxes: vec![
            mailbox("INBOX", "\\HasNoChildren", 11, inbox.clone()),
            mailbox("[Gmail]", "\\Noselect \\HasChildren", 0, Vec::new()),
            mailbox("[Gmail]/All Mail", "\\HasNoChildren \\All", 51, inbox),
            mailbox("[Gmail]/Sent Mail", "\\HasNoChildren \\Sent", 21, Vec::new()),
            mailbox("[Gmail]/Trash", "\\HasNoChildren \\Trash", 61, Vec::new()),
        ],
        ..Default::default()
    }
}

fn subject(m: &FakeMessage) -> Option<String> {
    String::from_utf8_lossy(&m.body).lines().find_map(|line| line.strip_prefix("Subject: ").map(str::to_string))
}

/// The subjects in a mailbox of a fake IMAP server (what isn't marked deleted).
fn on(imap: &FakeImap, raw: &str) -> Vec<String> {
    let mut world = imap.world();
    let mut there: Vec<String> = world.mailbox(raw).messages.iter().filter(|m| !m.has("\\Deleted")).filter_map(subject).collect();
    there.sort();
    there
}

/// The servers of an IMAP account at `imap`, for `account.add`.
fn servers(email: &str, imap: &FakeImap) -> Value {
    json!({
        "email": email, "displayName": "Ada",
        "incoming": {"host": "127.0.0.1", "port": imap.port, "security": "none"},
        "outgoing": {"host": "127.0.0.1", "port": 1, "security": "none"},
    })
}

/// One session with the Gmail account and a Microsoft account, each read once.
struct Rig {
    imap: FakeImap,
    graph: StandIn,
    s: Session,
    gmail: Id,
    ms: Id,
}

impl Rig {
    fn new(address: &str) -> Rig {
        Rig::with(address, gmail())
    }

    fn with(address: &str, world: ImapWorld) -> Rig {
        let imap = Fake::imap(world);
        let graph = StandIn::start().unwrap();
        let mut s = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
        let gmail = s.run("account.add", &servers("ada@example.org", &imap)).unwrap()["id"].as_u64().unwrap();
        let ms = s.run("account.add", &json!({"email": address, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
        let mut rig = Rig { imap, graph, s, gmail, ms };
        assert_eq!(rig.sync()["new"], 4);
        rig.run();
        rig
    }

    /// One Send/Receive of the Gmail account.
    fn sync(&mut self) -> Value {
        self.sync_of(self.gmail)
    }

    /// One Send/Receive of an IMAP account, which goes without a problem.
    fn sync_of(&mut self, account: Id) -> Value {
        let (applied, errors) = self.sync_said(account);
        assert_eq!(errors, Vec::<String>::new());
        applied
    }

    /// What one Send/Receive of an IMAP account brings back, not taken in yet.
    fn sync_result(&self, account: Id) -> SyncResult {
        let mut request = sync_request(&self.s, account).unwrap();
        request.password = PASSWORD.into();
        mailcraft_net::sync(&request)
    }

    /// A second IMAP account, on a server that isn't Gmail's, with an Inbox, an Archive and a
    /// Trash, read once. `uidplus`: the server says where what is put there went.
    fn other_account(&mut self, uidplus: bool) -> (FakeImap, Id) {
        let mut world = gmail();
        world.gmail = false;
        world.uidplus = uidplus;
        world.user = "ada@work.example".into();
        world.mailboxes = vec![
            mailbox("INBOX", "\\HasNoChildren", 77, Vec::new()),
            mailbox("Archive", "\\HasNoChildren \\Archive", 79, Vec::new()),
            mailbox("Trash", "\\HasNoChildren \\Trash", 78, Vec::new()),
        ];
        let other = Fake::imap(world);
        let work = self.s.run("account.add", &servers("ada@work.example", &other)).unwrap()["id"].as_u64().unwrap();
        self.sync_of(work);
        (other, work)
    }

    /// Whether Gmail still has a message in its Inbox.
    fn gmail_keeps(&self, subject: &str) -> bool {
        self.on_gmail("INBOX").iter().any(|s| s == subject)
    }

    /// One Send/Receive of an IMAP account, and the problems it said.
    fn sync_said(&mut self, account: Id) -> (Value, Vec<String>) {
        let mut request = sync_request(&self.s, account).unwrap();
        request.password = PASSWORD.into();
        let result = mailcraft_net::sync(&request);
        let errors = result.errors.clone();
        let applied = apply_sync(&mut self.s, result).unwrap();
        assert!(self.s.mailbox.clone().repair().is_empty(), "{:?}", self.s.mailbox.clone().repair());
        (applied, errors)
    }

    /// One whole run of the Microsoft account: what taking in each piece answered.
    fn run(&mut self) -> Vec<Value> {
        let request = graph_mail_request(&self.s, self.ms).unwrap();
        let _routed = self.graph.route();
        let cancel = AtomicBool::new(false);
        let s = &mut self.s;
        let mut answers = Vec::new();
        mailcraft_net::graph::sync_mail(TOKEN, &request, &cancel, &mut |piece| answers.push(apply_graph_mail(s, piece).unwrap()));
        answers
    }

    /// Every message the Microsoft server should fetch whole, fetched and taken in.
    fn fetch(&mut self) -> Value {
        let request = graph_fetch_request(&self.s, self.ms, None, 100).unwrap();
        let _routed = self.graph.route();
        let result = mailcraft_net::graph::fetch_messages(TOKEN, &request, &AtomicBool::new(false));
        apply_graph_fetch(&mut self.s, result).unwrap()
    }

    /// A message in the Microsoft account's Inbox, there and here, fetched whole.
    fn arrived_on_microsoft(&mut self, subject: &str) -> Id {
        {
            let mut state = self.graph.state();
            let inbox = state.well_known("inbox");
            state.mailbox.add(&inbox, subject, NOW - 3_600);
        }
        self.run();
        self.fetch();
        self.titled(subject)
    }

    /// The subjects in a mailbox of the Gmail server (what isn't marked deleted).
    fn on_gmail(&self, raw: &str) -> Vec<String> {
        on(&self.imap, raw)
    }

    /// The flags the Gmail server has of a message in a mailbox, and the time it arrived there.
    fn gmail_has(&self, raw: &str, subject: &str) -> Option<(String, String)> {
        let mut world = self.imap.world();
        let found = world.mailbox(raw).messages.iter().find(|m| self::subject(m).as_deref() == Some(subject));
        found.map(|m| (m.flags.clone(), m.internal_date.clone()))
    }

    /// How many copies of a message the Microsoft server has, and whether each is received mail
    /// (not a draft) with the read state given.
    fn on_microsoft(&self, subject: &str) -> Vec<(bool, bool)> {
        self.graph.state().mailbox.messages.values().filter(|m| m.subject == subject).map(|m| (m.draft, m.read)).collect()
    }

    /// How many messages here have this subject.
    fn here(&self, subject: &str) -> usize {
        self.s.mailbox.messages.values().filter(|m| m.subject == subject).count()
    }

    fn titled(&self, subject: &str) -> Id {
        let found: Vec<Id> = self.s.mailbox.messages.values().filter(|m| m.subject == subject).map(|m| m.id).collect();
        assert_eq!(found.len(), 1, "{subject}: {found:?}");
        found[0]
    }

    fn inbox(&self, account: Id) -> Id {
        self.s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap()
    }

    fn errors(answers: &[Value]) -> Vec<Value> {
        answers.iter().flat_map(|a| a["errors"].as_array().cloned().unwrap_or_default()).collect()
    }
}

#[test]
fn moved_from_gmail_into_microsoft_the_original_goes_only_once_the_copy_is_made() {
    let mut r = Rig::new("into-ms@example.org");
    let (two, three) = (r.titled("Two"), r.titled("Three"));
    let theirs = r.inbox(r.ms);
    r.s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    r.s.run("mail.copy", &json!({"ids": [three], "folder": theirs})).unwrap();
    // Gmail first: nothing is made yet, so nothing goes.
    r.sync();
    assert_eq!(r.on_gmail("INBOX"), ["Four", "One", "Three", "Two"]);
    // Made in the Microsoft account as received mail, read as it was.
    let answers = r.run();
    assert_eq!(Rig::errors(&answers), Vec::<Value>::new(), "{answers:?}");
    assert_eq!((r.on_microsoft("Two"), r.on_microsoft("Three")), (vec![(false, true)], vec![(false, false)]));
    // Then the original of the move goes from Gmail, out of all mail too; the copied one stays.
    r.sync();
    assert_eq!(r.on_gmail("INBOX"), ["Four", "One", "Three"]);
    assert_eq!(r.on_gmail("[Gmail]/All Mail"), ["Four", "One", "Three"]);
    assert!(r.s.mailbox.pending.is_empty(), "{:?}", r.s.mailbox.pending);
    // Settled: once here and once there, whatever runs after.
    for _ in 0..2 {
        r.sync();
        r.run();
    }
    assert_eq!((r.here("Two"), r.on_microsoft("Two").len()), (1, 1));
    assert_eq!((r.here("Three"), r.on_microsoft("Three").len()), (2, 1));
    assert_eq!(r.s.mailbox.message(two).map(|m| m.account), Some(r.ms));
}

#[test]
fn a_message_microsoft_wont_take_stays_on_gmail() {
    let mut r = Rig::new("refused@example.org");
    let two = r.titled("Two");
    let theirs = r.inbox(r.ms);
    // A server that keeps what is made as a draft: the copy is taken away again, and refused.
    r.graph.state().drafts_only = true;
    r.s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    r.run();
    assert!(r.on_microsoft("Two").is_empty());
    let m = r.s.mailbox.message(two).unwrap();
    assert_eq!((m.account, m.folder, m.uid), (r.gmail, r.inbox(r.gmail), 2));
    for _ in 0..2 {
        r.sync();
    }
    assert_eq!(r.on_gmail("INBOX"), ["Four", "One", "Three", "Two"]);
    assert_eq!(r.here("Two"), 1);
    assert!(r.s.mailbox.pending.is_empty(), "{:?}", r.s.mailbox.pending);
}

#[test]
fn a_run_cut_off_after_the_copy_never_makes_it_twice_and_the_original_waits_for_it() {
    let mut r = Rig::new("cut-off@example.org");
    let two = r.titled("Two");
    let theirs = r.inbox(r.ms);
    r.s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    // Made, and the answer lost: not known here yet, so Gmail keeps the original.
    r.graph.state().lose_next.push("POST /v1.0/me/mailFolders/*/messages".into());
    r.run();
    assert_eq!(r.on_microsoft("Two").len(), 1);
    r.sync();
    assert_eq!(r.on_gmail("INBOX"), ["Four", "One", "Three", "Two"]);

    // The program stops here: the mailbox file as it was is all that is left.
    let saved = serde_json::to_value(&r.s.mailbox).unwrap();
    r.s = Session::at(serde_json::from_value::<Mailbox>(saved).unwrap(), NOW, 0);
    r.run();
    assert_eq!(r.on_microsoft("Two").len(), 1, "found by its marker, not made twice");
    r.sync();
    assert_eq!(r.on_gmail("INBOX"), ["Four", "One", "Three"]);
    for _ in 0..2 {
        r.sync();
        r.run();
    }
    assert_eq!((r.here("Two"), r.on_microsoft("Two").len()), (1, 1));
}

#[test]
fn moved_from_gmail_to_this_computer_it_leaves_gmail_once_it_is_saved_here() {
    let mut r = Rig::new("local@example.org");
    let four = r.titled("Four");
    let local = r.s.mailbox.local_account();
    let kept = r.s.mailbox.add_folder(local, None, "Kept").unwrap();
    r.s.run("mail.move", &json!({"ids": [four], "folder": kept})).unwrap();
    // Not saved yet: Gmail keeps it, and it doesn't come down again.
    for _ in 0..2 {
        assert_eq!(r.sync()["new"], 0);
    }
    assert_eq!(r.on_gmail("INBOX"), ["Four", "One", "Three", "Two"]);
    let dir = std::env::temp_dir().join(format!("mailcraft-451-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("kept.mailcraft");
    r.s.run("file.save", &json!({"path": path})).unwrap();
    r.sync();
    assert_eq!(r.on_gmail("INBOX"), ["One", "Three", "Two"]);
    assert_eq!(r.on_gmail("[Gmail]/All Mail"), ["One", "Three", "Two"]);
    for _ in 0..2 {
        assert_eq!(r.sync()["new"], 0);
    }
    // Whole in the file: opened again, it is there with its body.
    let mut opened = Session::at(Mailbox::default(), NOW, 0);
    opened.run("file.open", &json!({"path": path})).unwrap();
    let m = opened.mailbox.messages.values().find(|m| m.subject == "Four").map(|m| m.id).unwrap();
    assert_eq!(opened.mailbox.message(m).map(|m| m.folder), Some(kept));
    assert!(opened.loaded_message(m).unwrap().body.text.contains("The body of Four."));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn moved_from_microsoft_into_gmail_it_leaves_microsoft_once_gmail_has_it() {
    let mut r = Rig::new("out-to-gmail@example.org");
    let invoice = r.arrived_on_microsoft("Invoice 7");
    r.s.run("mail.flag", &json!({"ids": [invoice]})).unwrap();
    r.run();
    let inbox = r.inbox(r.gmail);
    r.s.run("mail.move", &json!({"ids": [invoice], "folder": inbox})).unwrap();
    // Microsoft first: nothing is on Gmail yet, so nothing goes, saved here or not.
    let dir = std::env::temp_dir().join(format!("mailcraft-451-to-gmail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    r.s.run("file.save", &json!({"path": dir.join("moved.mailcraft")})).unwrap();
    r.run();
    assert_eq!(r.on_microsoft("Invoice 7").len(), 1);
    // Gmail takes it whole, flagged and unread as it is, at the time it came; it isn't brought
    // down again.
    let mut request = sync_request(&r.s, r.gmail).unwrap();
    request.password = PASSWORD.into();
    let result = mailcraft_net::sync(&request);
    assert!(result.errors.is_empty() && result.folders.iter().all(|f| f.new.is_empty()), "{:?} {:?}", result.errors, result.folders);
    apply_sync(&mut r.s, result).unwrap();
    let again = sync_request(&r.s, r.gmail).unwrap().ops;
    assert!(again.is_empty(), "its flags are on the server as they are here: {again:?}");
    assert_eq!(r.on_gmail("INBOX"), ["Four", "Invoice 7", "One", "Three", "Two"]);
    let (flags, arrived) = r.gmail_has("INBOX", "Invoice 7").unwrap();
    assert_eq!((flags.as_str(), arrived.as_str()), ("\\Flagged", "15-Jan-2027 07:00:00 +0000"));
    let m = r.s.mailbox.message(invoice).unwrap();
    assert!(m.account == r.gmail && m.uid != 0 && m.server.is_none(), "{m:?}");
    // Then it leaves Microsoft.
    r.run();
    assert!(r.on_microsoft("Invoice 7").is_empty());
    for _ in 0..2 {
        assert_eq!(r.sync()["new"], 0);
        r.run();
    }
    assert_eq!(r.here("Invoice 7"), 1);
    assert_eq!(r.on_gmail("INBOX").iter().filter(|s| *s == "Invoice 7").count(), 1);
    assert!(r.s.mailbox.pending.is_empty() && r.s.mailbox.queued.is_empty(), "{:?} {:?}", r.s.mailbox.pending, r.s.mailbox.queued);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_copy_whose_answer_was_lost_with_the_connection_is_found_there_and_not_put_there_twice() {
    for uidplus in [false, true] {
        let mut r = Rig::new(&format!("lost-{uidplus}@example.org"));
        let (other, work) = r.other_account(uidplus);
        let two = r.titled("Two");
        let theirs = r.inbox(work);
        r.s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
        other.world().hang_up_after = Some("APPEND".into());
        let (_, errors) = r.sync_said(work);
        assert!(!errors.is_empty(), "{uidplus}");
        assert_eq!(on(&other, "INBOX"), ["Two"], "{uidplus}");
        // The run went on over a fresh connection, and the copy came down: it is known (#3392 review).
        assert!(r.s.mailbox.message(two).is_some_and(|m| m.uid != 0) && r.s.mailbox.queued.is_empty(), "{uidplus}");
        // Marked unread here: the copy is told so too.
        r.s.run("mail.markUnread", &json!({"ids": [two]})).unwrap();
        for _ in 0..2 {
            assert_eq!(r.sync_of(work)["new"], 0, "{uidplus}");
            r.sync();
        }
        assert_eq!(on(&other, "INBOX"), ["Two"], "{uidplus}");
        assert_eq!(r.here("Two"), 1, "{uidplus}");
        assert!(!r.gmail_keeps("Two"), "{uidplus}");
        let read_there = other.world().mailbox("INBOX").messages.iter().find(|m| subject(m).as_deref() == Some("Two")).map(|m| m.has("\\Seen"));
        assert_eq!(read_there, Some(false), "{uidplus}");
        assert!(r.s.mailbox.message(two).is_some_and(|m| !m.read), "{uidplus}");
        assert!(r.s.mailbox.pending.is_empty() && r.s.mailbox.queued.is_empty(), "{uidplus}: {:?} {:?}", r.s.mailbox.pending, r.s.mailbox.queued);
    }
}

/// #3391: a server whose search finds nothing by Message-ID, and more new mail above the copy than
/// a few: the copy is found by reading the newest messages' Message-IDs.
#[test]
fn a_copy_the_servers_search_misses_is_found_below_much_newer_mail() {
    let mut r = Rig::new("search-misses@example.org");
    let (other, work) = r.other_account(true);
    other.world().search_blind_to = vec!["Message-ID".into(), "X-MailCraft-Place".into()];
    let two = r.titled("Two");
    let theirs = r.inbox(work);
    r.s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    other.world().hang_up_after = Some("APPEND".into());
    r.sync_said(work);
    assert_eq!(on(&other, "INBOX"), ["Two"]);
    {
        let mut world = other.world();
        let inbox = world.mailbox("INBOX");
        let last = inbox.messages.iter().map(|m| m.uid).max().unwrap_or(0);
        inbox.messages.extend((1..=60).map(|n| message(last + n, "", &format!("Newer {n}"))));
    }
    for _ in 0..2 {
        r.sync_of(work);
        r.sync();
    }
    assert_eq!(on(&other, "INBOX").iter().filter(|subject| *subject == "Two").count(), 1);
    assert_eq!((r.here("Two"), r.here("Newer 60")), (1, 1));
    assert!(!r.gmail_keeps("Two"));
}

/// #3392 review: a server whose search finds nothing and that won't say what its newest messages
/// are hasn't said that the copy isn't there. It waits, is said, and keeps no other from its folder.
#[test]
fn a_copy_that_cannot_be_looked_for_waits_and_holds_up_no_other() {
    let mut r = Rig::new("newest-refused@example.org");
    let (other, work) = r.other_account(true);
    other.world().search_blind_to = vec!["Message-ID".into(), "X-MailCraft-Place".into()];
    let (two, three) = (r.titled("Two"), r.titled("Three"));
    let (theirs, archive) = (r.inbox(work), r.s.mailbox.folder_of_kind(work, FolderKind::Archive).unwrap());
    r.s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    // What that run brought back is never kept.
    let _lost = r.sync_result(work);
    assert_eq!(on(&other, "INBOX"), ["Two"]);
    r.s.run("mail.move", &json!({"ids": [three], "folder": archive})).unwrap();
    // Marked unread here meanwhile: the copy is told so once it is known.
    r.s.run("mail.markUnread", &json!({"ids": [two]})).unwrap();
    other.world().refuse = vec!["HEADER.FIELDS".into()];
    let (_, errors) = r.sync_said(work);
    assert!(errors.len() == 1 && errors[0].starts_with("Couldn't look for \"Two\" in \"INBOX\" on the server"), "{errors:?}");
    assert_eq!((on(&other, "INBOX"), on(&other, "Archive")), (vec!["Two".to_string()], vec!["Three".to_string()]));
    // It came down in that run, and is known by its marker: not a second message here.
    assert_eq!(r.here("Two"), 1);
    other.world().refuse.clear();
    for _ in 0..2 {
        r.sync_of(work);
        r.sync();
    }
    assert!(r.s.mailbox.message(two).is_some_and(|m| !m.read) && !other.world().mailbox("INBOX").messages[0].has("\\Seen"));
    assert!(r.s.mailbox.pending.is_empty() && r.s.mailbox.queued.is_empty(), "{:?} {:?}", r.s.mailbox.pending, r.s.mailbox.queued);
    assert_eq!((on(&other, "INBOX"), on(&other, "Archive")), (vec!["Two".to_string()], vec!["Three".to_string()]));
    assert_eq!((r.here("Two"), r.here("Three")), (1, 1));
    assert!(!r.gmail_keeps("Two") && !r.gmail_keeps("Three"));
}

/// #3392 review: nor is a move's copy put there while the server refuses the header of a message
/// that may be it.
#[test]
fn a_copy_whose_header_the_server_refuses_is_not_put_there_twice() {
    let mut r = Rig::new("header-refused@example.org");
    let (other, work) = r.other_account(true);
    let (two, theirs) = (r.titled("Two"), r.inbox(work));
    r.s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
    // What that run brought back is never kept.
    let _lost = r.sync_result(work);
    other.world().refuse = vec!["BODY.PEEK[HEADER])".into()];
    let (_, errors) = r.sync_said(work);
    assert!(errors.len() == 1 && errors[0].starts_with("Couldn't look for \"Two\" in \"INBOX\" on the server"), "{errors:?}");
    // It came down all the same, and is moved for good, as when the server says that it has it: an
    // undo takes nothing back.
    let _ = r.s.run("edit.undo", &json!({}));
    assert!(r.s.mailbox.message(two).is_some_and(|m| m.account == work && m.uid != 0));
    other.world().refuse.clear();
    for _ in 0..2 {
        r.sync_of(work);
        r.sync();
    }
    assert_eq!((on(&other, "INBOX"), r.here("Two")), (vec!["Two".to_string()], 1));
    assert!(!r.gmail_keeps("Two"));
}

/// #3392 review: a copy is there, and the server doesn't say so: it shows nothing
/// (`NIL`) for the header lines asked for, leaves the message out of its answer, shows nothing of
/// the header the search found, finds only another message with that Message-ID, or won't search or
/// open the mailbox. None of those says that there is no copy: it isn't put there twice.
#[test]
fn an_answer_that_shows_nothing_of_a_copy_is_not_taken_for_there_being_none() {
    let listed = |shown: &str| ("HEADER.FIELDS".to_string(), format!("* 1 FETCH (UID 1 FLAGS (){shown})\r\n{{tag}} OK done\r\n"));
    let none_found = ("SEARCH UNDELETED HEADER".to_string(), "* SEARCH\r\n{tag} OK done\r\n".to_string());
    let nil_header =
        ("(UID FLAGS INTERNALDATE BODY.PEEK[HEADER])".to_string(), "* 1 FETCH (UID 1 FLAGS () BODY[HEADER] NIL)\r\n{tag} OK done\r\n".to_string());
    let nil = listed(" BODY[HEADER.FIELDS (MESSAGE-ID X-MAILCRAFT-PLACE)] NIL");
    let left_out = ("HEADER.FIELDS".to_string(), "{tag} OK done\r\n".to_string());
    let refused = |what: &str| (what.to_string(), "{tag} NO not now\r\n".to_string());
    let other_found = ("SEARCH UNDELETED HEADER".to_string(), "* SEARCH 9\r\n{tag} OK done\r\n".to_string());
    let cases = [
        ("nil", vec![none_found.clone(), nil.clone()], true),
        ("nil, header too", vec![none_found.clone(), nil, nil_header.clone()], false),
        ("left out", vec![none_found, left_out], false),
        ("found, nil", vec![nil_header], false),
        ("another found", vec![other_found], true),
        ("no search", vec![refused("SEARCH UNDELETED HEADER")], true),
        ("not opened", vec![refused("EXAMINE \"INBOX\""), refused("SELECT \"INBOX\"")], false),
    ];
    for (n, (case, answers, known)) in cases.into_iter().enumerate() {
        let mut r = Rig::new(&format!("nothing-shown-{n}@example.org"));
        let (other, work) = r.other_account(true);
        let (two, theirs) = (r.titled("Two"), r.inbox(work));
        r.s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
        // What that run brought back is never kept: the copy is there, and nothing of it is known.
        let _lost = r.sync_result(work);
        assert_eq!(on(&other, "INBOX"), ["Two"], "{case}");
        {
            let mut world = other.world();
            if case == "another found" {
                let mut look_alike = message(9, "", "Not two");
                look_alike.body = String::from_utf8_lossy(&look_alike.body).replace("<not two@example.org>", "<two@example.org>").into_bytes();
                world.mailbox("INBOX").messages.push(look_alike);
            }
            world.answers = answers;
        }
        let (_, errors) = r.sync_said(work);
        assert_eq!(errors.iter().any(|e| e.starts_with("Couldn't look for \"Two\" in \"INBOX\" on the server")), !known, "{case}: {errors:?}");
        other.world().answers.clear();
        for _ in 0..2 {
            r.sync_of(work);
            r.sync();
        }
        assert_eq!(on(&other, "INBOX").iter().filter(|s| *s == "Two").count(), 1, "{case}");
        assert_eq!(r.here("Two"), 1, "{case}");
        assert!(!r.gmail_keeps("Two"), "{case}");
        assert!(r.s.mailbox.pending.is_empty() && r.s.mailbox.queued.is_empty(), "{case}: {:?} {:?}", r.s.mailbox.pending, r.s.mailbox.queued);
    }
}

/// #3392 review: a message the server breaks the connection over (at the newest messages, at the
/// search, or as it is put there) holds up neither the one that goes to another mailbox nor the
/// account's new mail, at any run; and those that only wait for the look go up after a few.
#[test]
fn a_move_that_breaks_the_connection_holds_up_no_other_and_no_new_mail() {
    for (n, (breaks, goes_up)) in [("HEADER.FIELDS", true), ("HEADER Message-ID", true), ("APPEND \"INBOX\"", false)].into_iter().enumerate() {
        let mut r = Rig::new(&format!("breaks-{n}@example.org"));
        let (other, work) = r.other_account(true);
        for raw in ["INBOX", "Archive"] {
            other.world().mailbox(raw).messages.push(message(5, "", &format!("Old {raw}")));
        }
        r.sync_of(work);
        let (theirs, archive) = (r.inbox(work), r.s.mailbox.folder_of_kind(work, FolderKind::Archive).unwrap());
        for (subject, folder) in [("One", theirs), ("Two", theirs), ("Four", theirs), ("Three", archive)] {
            let id = r.titled(subject);
            r.s.run("mail.move", &json!({"ids": [id], "folder": folder})).unwrap();
        }
        // (Only the look in the Inbox breaks it: the archive has nothing to be read.)
        other.world().mailbox("Archive").messages.clear();
        other.world().hang_up_on = Some(breaks.into());
        for run in 0..6 {
            let arriving = format!("Arriving {run}");
            other.world().mailbox("INBOX").messages.push(message(100 + 100 * run, "", &arriving));
            let connections = other.world().connections;
            let (_, errors) = r.sync_said(work);
            assert_eq!(r.here(&arriving), 1, "{breaks} {run}: {errors:?}");
            assert!(other.world().connections - connections <= 4, "{breaks} {run}");
            if breaks != "HEADER Message-ID" {
                assert_eq!(on(&other, "Archive"), ["Three"], "{breaks} {run}: {errors:?}");
            }
        }
        let there = on(&other, "INBOX");
        for subject in ["One", "Two", "Four"] {
            assert_eq!(there.iter().filter(|s| *s == subject).count(), usize::from(goes_up), "{breaks}: {there:?}");
        }
        other.world().hang_up_on = None;
        for _ in 0..4 {
            r.sync_said(work);
            r.sync();
        }
        for (raw, subject) in [("INBOX", "One"), ("INBOX", "Two"), ("INBOX", "Four"), ("Archive", "Three")] {
            assert_eq!((on(&other, raw).iter().filter(|s| *s == subject).count(), r.here(subject)), (1, 1), "{breaks} {subject}");
        }
        assert!(r.s.mailbox.pending.is_empty() && r.s.mailbox.queued.is_empty(), "{breaks}: {:?} {:?}", r.s.mailbox.pending, r.s.mailbox.queued);
    }
}

#[test]
fn undo_of_a_move_leaves_the_destinations_own_earlier_copy_alone() {
    for uidplus in [true, false] {
        let mut r = Rig::new(&format!("undo-{uidplus}@example.org"));
        let (other, work) = r.other_account(uidplus);
        other.world().mailbox("INBOX").messages.push(message(50, "\\Seen", "Two"));
        let two = r.titled("Two");
        let theirs = r.inbox(work);
        r.s.run("mail.move", &json!({"ids": [two], "folder": theirs})).unwrap();
        r.sync_of(work);
        let inbox = r.inbox(r.gmail);
        r.s.run("mail.move", &json!({"ids": [two], "folder": inbox})).unwrap();
        for _ in 0..2 {
            r.sync_of(work);
            r.sync();
        }
        assert!(r.gmail_keeps("Two"), "{uidplus}");
        assert_eq!(on(&other, "INBOX"), ["Two"], "{uidplus}");
    }
}
