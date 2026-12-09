// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #276: folders whose counts haven't changed are passed over, through the strict Graph
//! stand-in. Nothing here leaves this machine; every message is invented.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use mailcraft_model::sync::{GraphLink, GraphMailRequest, GraphMailResult};

use super::whole_run;
use crate::graph::pace::{Gate, Retry};
use crate::graph::standin::{StandIn, TOKEN};

const QUICK: Retry = Retry { tries: 4, first_wait: Duration::from_millis(5), longest_wait: Duration::from_secs(60) };
const NOW: i64 = 1_790_000_000;

fn request(links: Vec<GraphLink>, full: bool) -> GraphMailRequest {
    GraphMailRequest { account: 3, email: "owner@example.org".into(), links, full, ..Default::default() }
}

fn run(server: &StandIn, links: Vec<GraphLink>, full: bool) -> Vec<GraphMailResult> {
    whole_run(&server.url(), TOKEN, &request(links, full), Arc::new(Gate::new()), QUICK, &AtomicBool::new(false))
}

/// The links a client keeps after `pieces`, as the mailbox file would: each folder's latest, with
/// the counts that came with it.
fn links_after(pieces: &[GraphMailResult], mut links: Vec<GraphLink>) -> Vec<GraphLink> {
    for page in pieces.iter().flat_map(|p| &p.pages) {
        links.retain(|l| l.folder != page.folder);
        links.push(GraphLink {
            folder: page.folder.clone(),
            link: page.link.clone(),
            caught_up: page.caught_up,
            counts: page.counts,
            afresh: false,
            ..Default::default()
        });
    }
    links
}

/// How many delta requests were made for `folder` since request number `from`.
fn deltas_of(server: &StandIn, folder: &str, from: usize) -> usize {
    let is = |r: &&crate::graph::standin::Asked| r.path.last().is_some_and(|p| p == "delta") && r.path.iter().any(|p| p == folder);
    server.state().requests[from..].iter().filter(is).count()
}

/// The messages that came for `folder`, by id.
fn messages_of(pieces: &[GraphMailResult], folder: &str) -> Vec<String> {
    pieces.iter().flat_map(|p| &p.pages).filter(|p| p.folder == folder).flat_map(|p| &p.messages).map(|m| m.server.id.clone()).collect()
}

/// A mailbox with mail in the Inbox and in two folders of the owner's, read once to its end.
struct Rig {
    server: StandIn,
    inbox: String,
    projects: String,
    receipts: String,
    links: Vec<GraphLink>,
}

fn rig() -> Rig {
    let server = StandIn::start().unwrap();
    let inbox = server.state().well_known("inbox");
    let projects = server.state().add_folder("Projects", None);
    let receipts = server.state().add_folder("Receipts", None);
    {
        let mut state = server.state();
        state.mailbox.generate(&inbox, 12, NOW);
        state.mailbox.generate(&projects, 7, NOW);
        state.mailbox.generate(&receipts, 5, NOW);
    }
    let first = run(&server, Vec::new(), true);
    assert!(first.last().unwrap().whole && first.last().unwrap().timings.skipped == 0);
    let links = links_after(&first, Vec::new());
    // Every round ended in this run: its link has the listing's counts.
    assert!(links.iter().all(|l| l.caught_up && l.counts.is_some()), "{links:?}");
    let projects_counts = links.iter().find(|l| l.folder == projects).and_then(|l| l.counts).unwrap();
    assert_eq!((projects_counts.total, projects_counts.unread), (7, 7));
    Rig { server, inbox, projects, receipts, links }
}

#[test]
fn folders_of_the_owners_whose_counts_are_the_same_are_passed_over_and_empty_pages_not_handed_on() {
    let r = rig();
    let before = r.server.state().requests.len();
    let pieces = run(&r.server, r.links.clone(), false);
    let last = pieces.last().unwrap();
    assert!(last.whole && last.errors.is_empty(), "{:?}", last.errors);
    assert_eq!(last.timings.skipped, 2);
    assert_eq!((deltas_of(&r.server, &r.projects, before), deltas_of(&r.server, &r.receipts, before)), (0, 0));
    // The Inbox and the other special folders are always read; nothing came, so no page.
    assert_eq!(deltas_of(&r.server, &r.inbox, before), 1);
    assert!(pieces.iter().all(|p| p.pages.is_empty()), "{pieces:?}");
}

#[test]
fn a_folder_that_changed_is_read_and_its_counts_move_on() {
    let r = rig();
    // New mail in Projects; a message read in Receipts.
    let fresh = r.server.state().mailbox.add(&r.projects, "Fresh", NOW + 60);
    let some_receipt = r.server.state().mailbox.messages.values().find(|m| m.folder == r.receipts).unwrap().id.clone();
    r.server.state().mailbox.update(&some_receipt, |m| m.read = true);
    let pieces = run(&r.server, r.links.clone(), false);
    assert_eq!(pieces.last().unwrap().timings.skipped, 0);
    assert_eq!(messages_of(&pieces, &r.projects), [fresh]);
    let receipts = pieces.iter().flat_map(|p| &p.pages).filter(|p| p.folder == r.receipts).count();
    assert_eq!(receipts, 1, "the read state came");
    let links = links_after(&pieces, r.links.clone());
    let counts = |folder: &str| links.iter().find(|l| l.folder == folder).and_then(|l| l.counts).map(|c| (c.total, c.unread));
    assert_eq!((counts(&r.projects), counts(&r.receipts)), (Some((8, 8)), Some((5, 4))));
    // Nothing more: both passed over again.
    let again = run(&r.server, links, false);
    assert_eq!(again.last().unwrap().timings.skipped, 2);
}

/// Mail moved into a folder whose counts stay the same (one in, one deleted there): the folder
/// it left is read and says it went; it turned up in no folder read, so the folders passed over
/// are read after all, and it is found where it went before the run is whole.
#[test]
fn mail_that_left_a_folder_for_one_passed_over_is_found_there() {
    let r = rig();
    let (moved, deleted) = {
        let state = r.server.state();
        let of = |folder: &str| state.mailbox.messages.values().find(|m| m.folder == folder).unwrap().id.clone();
        (of(&r.projects), of(&r.receipts))
    };
    {
        let mut state = r.server.state();
        state.mailbox.delete(&deleted);
        state.mailbox.move_to(&moved, &r.receipts);
        assert_eq!(state.mailbox.counts(&r.receipts), (5, 5), "Receipts' counts are as they were");
    }
    let pieces = run(&r.server, r.links.clone(), false);
    let last = pieces.last().unwrap();
    assert!(last.whole && last.timings.skipped == 0, "{:?}", last.timings);
    let removed: Vec<&String> = pieces.iter().flat_map(|p| &p.pages).filter(|p| p.folder == r.projects).flat_map(|p| &p.removed).collect();
    assert_eq!(removed, [&moved]);
    assert_eq!(messages_of(&pieces, &r.receipts), [moved]);
}

/// A delta link that is a next page (a round under way) is read on, whatever its counts.
#[test]
fn a_folder_with_a_round_under_way_is_never_passed_over() {
    let r = rig();
    let pretend: Vec<GraphLink> = r.links.iter().map(|l| GraphLink { caught_up: l.folder != r.projects, ..l.clone() }).collect();
    let before = r.server.state().requests.len();
    let pieces = run(&r.server, pretend, false);
    assert_eq!(pieces.last().unwrap().timings.skipped, 1, "Receipts alone");
    assert!(deltas_of(&r.server, &r.projects, before) >= 1);
}

/// A listing cut short (#305): the folders it missed aren't read, so what left a folder read may
/// be in one of them. The run reads what it listed and isn't whole; nor is it whole when it reads
/// everything, folders passed over included.
#[test]
fn a_run_whose_listing_was_cut_short_is_never_whole() {
    let r = rig();
    let apollo = r.server.state().add_folder("Apollo", Some(&r.projects));
    let moved = r.server.state().mailbox.generate(&r.inbox, 1, NOW + 60);
    let first = run(&r.server, r.links.clone(), true);
    assert!(first.last().unwrap().whole);
    let links = links_after(&first, r.links.clone());
    {
        let mut state = r.server.state();
        for id in moved {
            assert!(state.mailbox.move_to(&id, &apollo));
        }
        state.broken_lists.push(r.projects.clone());
    }
    for full in [false, true] {
        let pieces = run(&r.server, links.clone(), full);
        assert!(pieces.first().and_then(|p| p.listing.as_ref()).is_some_and(|l| !l.complete));
        let last = pieces.last().unwrap();
        assert!(!last.whole && !last.partial, "full: {full}");
        assert!(messages_of(&pieces, &apollo).is_empty());
    }
}
