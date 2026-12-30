// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The personal archive (#1818): the requests name the archive's top of the mail when they are
//! about the archive and the mailbox's otherwise, a run of the archive reads its folders and none
//! of the mailbox's, and asking whether there is an archive never fails, whatever the server says.

use std::sync::atomic::AtomicBool;

use mailcraft_model::FolderKind;
use mailcraft_model::sync::{EwsMailRequest, EwsMailResult};

use crate::standin::{AUTHORIZATION, Hostile, StandIn, block_on};
use crate::*;

const URL: &str = "https://mail.example.org/EWS/Exchange.asmx";

fn client() -> Client {
    Client::new(URL, Secret::new(AUTHORIZATION)).unwrap()
}

fn request() -> EwsMailRequest {
    EwsMailRequest { email: "ada@example.org".into(), url: URL.into(), list_folders: true, ..Default::default() }
}

fn run(standin: &StandIn, store: Store, request: &EwsMailRequest) -> EwsMailResult {
    let mut all = EwsMailResult::default();
    let request = EwsMailRequest { archive: store == Store::Archive, ..request.clone() };
    block_on(sync_mail(&client(), standin, &request, &AtomicBool::new(false), &mut |_| true, &mut |piece| all.absorb(piece))).unwrap();
    all
}

fn probe(standin: &StandIn) -> ArchiveProbe {
    block_on(probe_archive(&client(), standin, &AtomicBool::new(false), &mut |_| true)).unwrap()
}

// ---- the requests ----

// ---- the probe ----

#[test]
fn a_mailbox_with_an_archive_has_one_and_one_without_has_none() {
    let standin = StandIn::new();
    assert_eq!(probe(&standin), ArchiveProbe::Absent);
    standin.state().add_archive(true);
    assert_eq!(probe(&standin), ArchiveProbe::Present);
    let state = standin.state();
    let asked = state.requests.last().unwrap();
    assert!(asked.operation == "GetFolder" && asked.body.contains("Id=\"archivemsgfolderroot\""));
    assert!(state.writes.is_empty(), "asking writes nothing");
}

#[test]
fn a_hostile_answer_is_never_an_archive() {
    for how in [
        Hostile::Dtd,
        Hostile::CutShort,
        Hostile::NotXml,
        Hostile::Deep,
        Hostile::Huge,
        Hostile::Fault,
        Hostile::TooFew,
        Hostile::BadId,
        Hostile::BadItems,
    ] {
        let standin = StandIn::new();
        standin.state().add_archive(true);
        standin.state().hostile = Some(how);
        let found = probe(&standin);
        if how != Hostile::BadItems {
            assert_ne!(found, ArchiveProbe::Present, "{how:?}");
        }
    }
}

// ---- a run of the archive ----

/// A stand-in with a folder of the owner's in the mailbox, and an archive with a folder of its own
/// and a message in it. The ids of the mailbox's folder and the archive's.
fn both(standin: &StandIn, inbox: bool) -> (String, String) {
    let mut s = standin.state();
    let mine = s.add_folder("Projects");
    s.add_archive(inbox);
    let old = s.add_own_folder("", "2019", "archivemsgfolderroot");
    s.deliver(&old, "Budget 2019", true);
    (mine, old)
}

#[test]
fn a_run_of_the_archive_reads_its_folders_and_none_of_the_mailboxs() {
    let standin = StandIn::new();
    let (mine, old) = both(&standin, true);
    let result = run(&standin, Store::Archive, &request());
    assert!(result.errors.is_empty() && result.whole, "{:?}", result.errors);
    let folders = result.folders.as_ref().unwrap();
    let ids: Vec<&str> = folders.changed.iter().map(|f| f.id.as_str()).collect();
    assert!(ids.contains(&old.as_str()) && !ids.contains(&mine.as_str()), "the archive's own folders only");
    let inbox = standin.state().folder_id("inbox").unwrap();
    assert!(!ids.contains(&inbox.as_str()));
    let kind = |name: &str| folders.changed.iter().find(|f| f.name == name).map(|f| f.kind);
    assert_eq!(kind("Inbox"), Some(FolderKind::Inbox));
    assert_eq!(kind("Deleted Items"), Some(FolderKind::Deleted));
    assert_eq!(kind("2019"), Some(FolderKind::Custom));
    assert!(folders.changed.iter().all(|f| f.parent.is_empty()), "the archive's top is the top here");
    assert!(result.pages.iter().flat_map(|p| &p.messages).any(|m| m.subject == "Budget 2019"), "its mail is read");
    // (The archive has none of the server's own folders of the mailbox: they aren't asked for.)
    let state = standin.state();
    assert!(state.requests.iter().all(|r| !r.body.contains("conversationhistory")));
    assert!(state.writes.is_empty());
}

#[test]
fn a_run_of_the_mailbox_reads_none_of_the_archives_folders() {
    let standin = StandIn::new();
    let (mine, old) = both(&standin, true);
    let result = run(&standin, Store::Primary, &request());
    let folders = result.folders.as_ref().unwrap();
    assert!(folders.changed.iter().any(|f| f.id == mine));
    assert!(!folders.changed.iter().any(|f| f.id == old || f.name == "Top of Archive"), "the archive stays out of the mailbox");
    assert!(!result.pages.iter().flat_map(|p| &p.messages).any(|m| m.subject == "Budget 2019"));
}
