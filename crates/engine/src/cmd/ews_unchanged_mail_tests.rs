// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A Send/Receive that finds nothing new leaves the mailbox as it is, so that nothing is written
//! for it. An Exchange server gives a new sync state with every answer, also when nothing changed,
//! and goes on answering for the older ones: a mailbox opened again with an older one reads a
//! little again, and neither misses mail nor has any twice. Whole runs, against
//! `mailcraft-ews`'s stand-in giving a new state each time, and pieces made by hand.

use std::sync::atomic::AtomicBool;

use mailcraft_ews::standin::{AUTHORIZATION, StandIn, block_on};
use mailcraft_ews::{Client, Secret, sync_mail};
use mailcraft_model::Mailbox;
use mailcraft_model::sync::{EwsFolderDeltas, EwsMessagePage, GraphFolder, GraphMessage, ServerMessage};
use serde_json::json;

use super::*;

const ME: &str = "ada@example.org";
const URL: &str = "https://mail.example.org/EWS/Exchange.asmx";
const NOW: i64 = 1_760_000_000;

fn account(mailbox: Mailbox) -> (Session, Id) {
    let mut s = Session::at(mailbox, NOW, 0);
    let added = s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": URL}})).unwrap();
    (s, added["id"].as_u64().unwrap())
}

/// A server that gives a new state with every answer, with two messages in the Inbox and one in a
/// folder of the owner's; and a mailbox that has read them.
fn read_in() -> (StandIn, Session, Id) {
    let standin = StandIn::new();
    {
        let mut state = standin.state();
        state.fresh_states = true;
        state.deliver("inbox", "Kickoff", false);
        state.deliver("inbox", "Budget", true);
        let projects = state.add_folder("Projects");
        state.deliver(&projects, "Apollo", true);
    }
    let (mut s, account) = account(Mailbox::with_local_account("", ""));
    // (The server is asked twice whether it has an online archive, and both answers are kept.)
    for _ in 0..3 {
        run(&mut s, &standin, account, false);
    }
    assert_eq!(subjects(&s), ["Apollo", "Budget", "Kickoff"]);
    s.dirty = false;
    (standin, s, account)
}

/// One Send/Receive of the mail, to its end, each piece taken in as it comes.
fn run(s: &mut Session, standin: &StandIn, account: Id, light: bool) {
    let mut request = ews_mail_request(s, account, light).unwrap();
    // (The calendars and contacts that come after the mail are saved for reasons of their own.)
    request.directory = None;
    let client = Client::new(URL, Secret::new(AUTHORIZATION)).unwrap();
    let mut pieces = Vec::new();
    block_on(sync_mail(&client, standin, &request, &AtomicBool::new(false), &mut |_| true, &mut |piece| pieces.push(piece)));
    assert!(pieces.iter().any(|piece| !piece.pages.is_empty()), "the run read folders");
    for piece in pieces {
        let said = apply_ews_mail(s, piece).unwrap();
        assert_eq!(said["errors"], json!([]));
    }
}

fn subjects(s: &Session) -> Vec<&str> {
    let mut subjects: Vec<&str> = s.mailbox.messages.values().map(|m| m.subject.as_str()).collect();
    subjects.sort_unstable();
    subjects
}

/// Where each folder of the account goes on from, and the folder list.
fn states(s: &Session, account: Id) -> Vec<String> {
    let list = s.mailbox.account(account).unwrap().ews.as_ref().unwrap().hierarchy.clone();
    let folders = s.mailbox.folders.iter().filter(|f| f.account == account).filter_map(|f| f.server.as_ref()).map(|f| f.sync_state.clone());
    std::iter::once(list).chain(folders).collect()
}

/// A mailbox file in a folder of its own, gone with it.
struct Disk(std::path::PathBuf);

impl Disk {
    fn new(name: &str) -> Disk {
        let dir = std::env::temp_dir().join(format!("mailcraft-ews-unchanged-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Disk(dir)
    }

    fn save(&self, s: &mut Session) {
        crate::store::save(&self.0.join("mailbox.mailcraft"), &s.mailbox).unwrap();
        s.dirty = false;
    }

    /// The program started again: the mailbox as the file has it.
    fn open(&self) -> Session {
        Session::at(crate::store::open(&self.0.join("mailbox.mailcraft")).unwrap().mailbox, NOW, 0)
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn whatever_a_run_brings_is_saved_with_where_it_goes_on_from() {
    let (standin, mut s, account) = read_in();
    let disk = Disk::new("brought");
    disk.save(&mut s);
    let kickoff = standin.state().items.iter().find(|i| i.subject == "Kickoff").unwrap().id.clone();
    let budget = standin.state().items.iter().find(|i| i.subject == "Budget").unwrap().id.clone();
    let changes: [(&str, &dyn Fn()); 5] = [
        ("new mail", &|| {
            standin.state().deliver("inbox", "Agenda", false);
        }),
        ("a read mark", &|| {
            standin.state().set_read(&kickoff, true);
        }),
        ("a deletion", &|| {
            standin.state().remove(&budget);
        }),
        ("a new folder", &|| {
            standin.state().add_folder("Travel");
        }),
        ("mail in it", &|| {
            let travel = standin.state().folders.iter().find(|f| f.name == "Travel").unwrap().id.clone();
            standin.state().deliver(&travel, "Tickets", true);
        }),
    ];
    for (what, change) in changes {
        change();
        run(&mut s, &standin, account, false);
        assert!(s.dirty, "{what} is saved");
        disk.save(&mut s);
        let again = disk.open();
        assert_eq!(states(&again, account), states(&s, account), "{what}: with the states that go on from it");
        assert_eq!(again.mailbox.messages, s.mailbox.messages, "{what}");
        // (The next run asks the conversation of mail that came, #795: that is saved too.)
        run(&mut s, &standin, account, false);
        disk.save(&mut s);
        run(&mut s, &standin, account, false);
        assert!(!s.dirty, "after {what}, nothing new");
    }
    assert_eq!(subjects(&s), ["Agenda", "Apollo", "Kickoff", "Tickets"]);
}

#[test]
fn a_mailbox_opened_again_goes_on_from_older_states_and_neither_misses_nor_doubles_mail() {
    let (standin, mut s, account) = read_in();
    let disk = Disk::new("older");
    disk.save(&mut s);
    // Runs that found nothing, and wrote nothing.
    for _ in 0..4 {
        run(&mut s, &standin, account, false);
    }
    assert!(!s.dirty);
    // The program ends there; mail comes and goes meanwhile, and it is started again.
    let newest = states(&s, account);
    drop(s);
    {
        let mut state = standin.state();
        state.deliver("inbox", "Agenda", false);
        let budget = state.items.iter().find(|i| i.subject == "Budget").unwrap().id.clone();
        state.remove(&budget);
    }
    let mut s = disk.open();
    assert_ne!(states(&s, account), newest, "the file has older states than the last run gave");
    standin.state().requests.clear();
    run(&mut s, &standin, account, false);
    assert_eq!(subjects(&s), ["Agenda", "Apollo", "Kickoff"]);
    assert!(s.dirty, "what it brought is saved");
    // Only what is new was read: one page a folder, none from its start.
    let read = standin.state().requests.iter().filter(|asked| asked.operation == "SyncFolderItems").count();
    let folders = s.mailbox.folders.iter().filter(|f| f.account == account && f.server.is_some()).count();
    assert_eq!(read, folders);
    // And again, with nothing new since (but for the conversation of the mail that came, #795).
    run(&mut s, &standin, account, false);
    disk.save(&mut s);
    let mut s = disk.open();
    run(&mut s, &standin, account, false);
    assert_eq!(subjects(&s), ["Agenda", "Apollo", "Kickoff"]);
    assert!(!s.dirty);
}

#[test]
fn a_server_that_no_longer_knows_the_older_states_is_read_afresh_and_that_is_saved() {
    let (standin, mut s, account) = read_in();
    let disk = Disk::new("forgotten");
    disk.save(&mut s);
    run(&mut s, &standin, account, false);
    standin.state().forget_sync_states();
    let mut s = disk.open();
    run(&mut s, &standin, account, false);
    assert_eq!(subjects(&s), ["Apollo", "Budget", "Kickoff"], "each once");
    assert!(s.dirty);
    disk.save(&mut s);
    assert_eq!(states(&disk.open(), account), states(&s, account));
}

// Pieces made by hand, for what a stand-in's run doesn't come to.

fn mail(id: &str) -> GraphMessage {
    GraphMessage { server: ServerMessage { id: id.into(), ..Default::default() }, subject: id.into(), received: NOW, ..Default::default() }
}

fn piece(account: Id) -> EwsMailResult {
    EwsMailResult { account, email: ME.into(), url: URL.into(), partial: true, ..Default::default() }
}

fn page(from: &str, state: &str, last: bool, messages: Vec<GraphMessage>) -> EwsMessagePage {
    EwsMessagePage { folder: "F1".into(), afresh: from.is_empty(), from: from.into(), state: state.into(), last, messages, ..Default::default() }
}

fn pages(account: Id, pages: Vec<EwsMessagePage>) -> EwsMailResult {
    EwsMailResult { pages, ..piece(account) }
}

fn list(account: Id, state: &str, deltas: EwsFolderDeltas) -> EwsMailResult {
    EwsMailResult { folders: Some(deltas), hierarchy: state.into(), ..piece(account) }
}

fn inbox() -> GraphFolder {
    GraphFolder { id: "F1".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }
}
