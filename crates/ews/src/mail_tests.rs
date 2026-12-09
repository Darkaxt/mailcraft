// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Mail down against the strict stand-in (#252, E6): the first download, a delta, a lost sync
//! state, a busy server, hostile answers, a refused sign-in, and a message fetched whole.

use std::sync::atomic::AtomicBool;

use mailcraft_model::FolderKind;
use mailcraft_model::sync::{EwsFetchRequest, EwsFolderState, EwsMailRequest, EwsMailResult};

use crate::standin::{AUTHORIZATION, Hostile, StandIn, block_on};
use crate::*;

const URL: &str = "https://mail.example.org/EWS/Exchange.asmx";

fn client() -> Client {
    Client::new(URL, Secret::new(AUTHORIZATION)).unwrap()
}

fn request() -> EwsMailRequest {
    EwsMailRequest { email: "ada@example.org".into(), url: URL.into(), list_folders: true, ..Default::default() }
}

/// Runs the request to its end: every piece, in order, and the waits asked for.
fn run(standin: &StandIn, request: &EwsMailRequest) -> (Vec<EwsMailResult>, Vec<u32>) {
    run_as(&client(), standin, request)
}

fn run_as(client: &Client, standin: &StandIn, request: &EwsMailRequest) -> (Vec<EwsMailResult>, Vec<u32>) {
    let (mut pieces, mut waits) = (Vec::new(), Vec::new());
    let cancel = AtomicBool::new(false);
    block_on(sync_mail(
        client,
        standin,
        request,
        &cancel,
        &mut |ms| {
            waits.push(ms);
            true
        },
        &mut |piece| pieces.push(piece),
    ))
    .unwrap();
    (pieces, waits)
}

fn subjects(pieces: &[EwsMailResult]) -> Vec<String> {
    pieces.iter().flat_map(|p| &p.pages).flat_map(|page| &page.messages).map(|m| m.subject.clone()).collect()
}

fn last(pieces: &[EwsMailResult]) -> &EwsMailResult {
    pieces.last().unwrap()
}

#[test]
fn the_first_run_lists_the_folders_and_downloads_the_inbox_in_pages() {
    let standin = StandIn::new();
    {
        let mut s = standin.state();
        for n in 0..450 {
            s.deliver("inbox", &format!("Mail {n:03}"), n % 2 == 0);
        }
    }
    let (pieces, _) = run(&standin, &request());
    let folders = pieces.iter().find_map(|p| p.folders.as_ref()).unwrap();
    assert!(folders.afresh, "a first read of the folders is every folder");
    let kinds: Vec<FolderKind> = folders.changed.iter().map(|f| f.kind).collect();
    for kind in [FolderKind::Inbox, FolderKind::Drafts, FolderKind::Sent, FolderKind::Deleted, FolderKind::Junk] {
        assert!(kinds.contains(&kind), "{kind:?}");
    }
    // (The calendar is not a mail folder: left out.)
    assert!(folders.changed.iter().all(|f| f.name != "Calendar"));
    assert!(folders.changed.iter().all(|f| f.parent.is_empty()), "folders at the top have no parent here");
    assert!(!pieces.iter().find_map(|p| (!p.hierarchy.is_empty()).then(|| p.hierarchy.clone())).unwrap().is_empty());
    // 450 messages, 200 to a page.
    let inbox_pages: Vec<_> = pieces.iter().flat_map(|p| &p.pages).filter(|page| page.messages.len() > 1).collect();
    assert_eq!(inbox_pages.iter().map(|p| p.messages.len()).collect::<Vec<_>>(), vec![200, 200, 50]);
    assert!(inbox_pages[0].afresh && !inbox_pages[1].afresh, "only the first page begins a fresh read");
    assert_eq!(inbox_pages.iter().map(|p| p.last).collect::<Vec<_>>(), vec![false, false, true]);
    let first = &inbox_pages[0].messages[0];
    assert_eq!((first.subject.as_str(), first.to.len(), first.from.email.as_str()), ("Mail 000", 1, "zoe@example.org"));
    assert_eq!(first.preview, "Hello about Mail 000.");
    assert!(first.received > 0 && first.sent > 0 && first.server.size > 0 && !first.server.change_key.is_empty());
    assert!(first.message_id.ends_with("@example.org") && !first.message_id.starts_with('<'));
    assert!(last(&pieces).whole && !last(&pieces).partial && last(&pieces).errors.is_empty());
    // Each page comes with the state to go on from.
    assert!(pieces.iter().filter(|p| !p.pages.is_empty()).all(|p| p.pages.len() == 1 && !p.pages[0].state.is_empty()));
}

/// Where each folder goes on from, as the pages of a run say: the last of each folder.
fn states_of(pieces: &[EwsMailResult]) -> Vec<EwsFolderState> {
    let mut out: Vec<EwsFolderState> = Vec::new();
    for page in pieces.iter().flat_map(|p| &p.pages) {
        out.retain(|s| s.folder != page.folder);
        out.push(EwsFolderState { folder: page.folder.clone(), state: page.state.clone() });
    }
    out
}

#[test]
fn a_run_from_the_states_it_gave_brings_the_changes_alone() {
    let standin = StandIn::new();
    let (a, b, c) = {
        let mut s = standin.state();
        (s.deliver("inbox", "Kickoff", false), s.deliver("inbox", "Budget", false), s.deliver("inbox", "Agenda", true))
    };
    let (first, _) = run(&standin, &request());
    let hierarchy = first.iter().find_map(|p| (!p.hierarchy.is_empty()).then(|| p.hierarchy.clone())).unwrap();
    let states = states_of(&first);
    let inbox = standin.state().folder_id("inbox").unwrap();
    assert!(states.iter().any(|s| s.folder == inbox));
    {
        let mut s = standin.state();
        s.deliver("inbox", "Late", false);
        s.edit_subject(&a, "Kickoff (moved)");
        s.set_read(&b, true);
        s.remove(&c);
        s.add_folder("Projects");
    }
    let delta = EwsMailRequest { hierarchy, states, ..request() };
    let (pieces, _) = run(&standin, &delta);
    assert_eq!(subjects(&pieces), vec!["Late".to_owned(), "Kickoff (moved)".to_owned()]);
    let page = pieces.iter().flat_map(|p| &p.pages).find(|page| !page.removed.is_empty()).unwrap();
    assert_eq!((page.removed.len(), page.read.len(), page.afresh), (1, 1, false));
    assert!(page.read[0].read);
    let folders = pieces.iter().find_map(|p| p.folders.as_ref()).unwrap();
    assert!(!folders.afresh);
    assert_eq!(folders.changed.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec!["Projects"]);
    // The new folder is read from its start too.
    assert!(pieces.iter().flat_map(|p| &p.pages).any(|p| p.afresh && p.messages.is_empty() && p.last));
    // Nothing happened since: an empty page, and the run is whole.
    let again = EwsMailRequest {
        states: states_of(&pieces),
        hierarchy: pieces.iter().find_map(|p| (!p.hierarchy.is_empty()).then(|| p.hierarchy.clone())).unwrap(),
        ..request()
    };
    let (pieces, _) = run(&standin, &again);
    assert!(subjects(&pieces).is_empty() && last(&pieces).whole);
}

#[test]
fn a_state_the_server_forgot_reads_the_folder_and_the_folders_afresh() {
    let standin = StandIn::new();
    standin.state().deliver("inbox", "Kickoff", false);
    let (first, _) = run(&standin, &request());
    let hierarchy = first.iter().find_map(|p| (!p.hierarchy.is_empty()).then(|| p.hierarchy.clone())).unwrap();
    let states = states_of(&first);
    standin.state().forget_sync_states();
    let (pieces, _) = run(&standin, &EwsMailRequest { hierarchy, states, ..request() });
    assert!(pieces.iter().find_map(|p| p.folders.as_ref()).unwrap().afresh, "the folder list is read afresh");
    assert_eq!(subjects(&pieces), vec!["Kickoff".to_owned()]);
    let page = pieces.iter().flat_map(|p| &p.pages).find(|page| !page.messages.is_empty()).unwrap();
    assert!(page.afresh && page.last);
    assert!(last(&pieces).whole && last(&pieces).errors.is_empty(), "a lost state is not trouble");
}

#[test]
fn a_refused_sign_in_ends_the_run_and_says_so() {
    let standin = StandIn::new();
    let wrong = Client::new(URL, Secret::basic("ada", "not-the-password").unwrap()).unwrap();
    let (pieces, _) = run_as(&wrong, &standin, &request());
    assert_eq!(pieces.len(), 1);
    assert!(last(&pieces).auth_refused && !last(&pieces).whole && !last(&pieces).partial);
    assert!(standin.state().requests.iter().all(|r| r.status == 401));
}

#[test]
fn a_hostile_server_ends_a_run_with_a_line_and_never_a_panic() {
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
        standin.state().deliver("inbox", "Kickoff", false);
        standin.state().hostile = Some(how);
        let (pieces, _) = run(&standin, &request());
        let end = last(&pieces);
        assert!(!end.partial && (how == Hostile::BadItems || !end.whole), "{how:?}");
        // Whatever it brought is within what the model takes in.
        for piece in &pieces {
            if how != Hostile::BadItems {
                assert!(piece.check().is_ok(), "{how:?}");
            }
        }
        let text = format!("{:?}", end.errors);
        assert!(!text.contains("script") && !text.contains("example.org"), "{how:?}: {text}");
    }
}

#[test]
fn a_blocked_folder_leaves_the_others_to_be_read_and_is_no_server_failing() {
    let standin = StandIn::new();
    let (bad, ids) = {
        let mut s = standin.state();
        let ids: Vec<String> = (0..4).map(|n| s.add_folder(&format!("Box {n}"))).collect();
        s.deliver("inbox", "Kickoff", false);
        for (n, id) in ids.iter().enumerate() {
            s.deliver(id, &format!("In box {n}"), false);
        }
        (ids[1].clone(), ids)
    };
    standin.state().hostile = Some(Hostile::BadItems);
    standin.state().bad_items_in = bad.clone();
    let (pieces, _) = run(&standin, &request());
    // The others were read: the Inbox and three of the four boxes.
    let mut seen = subjects(&pieces);
    seen.sort();
    assert_eq!(seen, ["In box 0", "In box 2", "In box 3", "Kickoff"]);
    assert_eq!(last(&pieces).blocked, vec![bad.clone()]);
    // Only because of that folder: no line of trouble, but the run is not a whole one.
    assert!(last(&pieces).errors.is_empty() && !last(&pieces).whole);
    // Every folder blocked (more than the folders in a row that end a run for a failing server):
    // each is named, and none ends the run.
    standin.state().bad_items_in = String::new();
    let (pieces, _) = run(&standin, &request());
    let mut blocked = last(&pieces).blocked.clone();
    blocked.sort();
    let mut expect = ids;
    expect.push(standin.state().folder_id("inbox").unwrap());
    expect.sort();
    assert_eq!(blocked, expect);
}

#[test]
fn a_message_is_fetched_whole_and_the_missing_and_the_refused_are_told() {
    let standin = StandIn::new();
    let id = standin.state().deliver("inbox", "Kickoff", false);
    let fetch = EwsFetchRequest {
        email: "ada@example.org".into(),
        url: URL.into(),
        ids: vec![id.clone(), "AAMkAGV4aXN0c19ub3QA".into()],
        ..Default::default()
    };
    let cancel = AtomicBool::new(false);
    let got = block_on(fetch_messages(&client(), &standin, &fetch, &cancel, &mut |_| true)).unwrap();
    assert_eq!(got.fetched.len(), 1);
    assert_eq!(got.fetched[0].id, id);
    assert!(String::from_utf8_lossy(&got.fetched[0].mime).contains("Hello about Kickoff."));
    assert_eq!(got.missing, vec!["AAMkAGV4aXN0c19ub3QA".to_owned()]);
    assert!(got.failed.is_empty() && got.errors.is_empty());
    // Over all it is a few requests of one message each; nothing was written to the mailbox.
    assert!(standin.state().writes.is_empty());
    // A server that answers garbage: the message is one it wouldn't give, and the batch goes on.
    standin.state().hostile = Some(Hostile::NotXml);
    let got = block_on(fetch_messages(&client(), &standin, &fetch, &cancel, &mut |_| true)).unwrap();
    assert!(got.fetched.is_empty() && got.failed.len() == 2);
}

#[test]
fn a_run_is_called_off_before_its_next_request() {
    let standin = StandIn::new();
    let cancel = AtomicBool::new(true);
    let mut pieces = Vec::new();
    block_on(sync_mail(&client(), &standin, &request(), &cancel, &mut |_| true, &mut |piece| pieces.push(piece))).unwrap();
    assert_eq!(pieces.len(), 1);
    assert!(last(&pieces).stopped && standin.state().requests.is_empty());
}

// ---- the owner's signature (#484) ----
