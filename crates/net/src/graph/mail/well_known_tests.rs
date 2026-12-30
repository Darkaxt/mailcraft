// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The server's own folders in a Microsoft account's listing (Conversation History and the like,
//! #756), against the strict Graph stand-in. Every name is invented.

use std::time::Duration;

use super::*;
use crate::graph::standin::StandIn;

const QUICK: Retry = Retry { tries: 4, first_wait: Duration::from_millis(5), longest_wait: Duration::from_secs(60) };

fn run(server: &StandIn) -> GraphMailResult {
    let request = GraphMailRequest { account: 3, email: "owner@example.org".into(), ..Default::default() };
    sync_folders_with(&server.url(), crate::graph::standin::TOKEN, &request, Arc::new(Gate::new()), QUICK)
}

/// A mailbox with Conversation History and a folder of the owner's.
fn server() -> StandIn {
    let server = StandIn::start().unwrap();
    let mut state = server.state();
    state.add_folder("Projects", None);
    // (The stand-in's own is not shown, as most of Exchange's are not: this one is.)
    if let Some(folder) = state.folders.iter_mut().find(|f| f.well_known == "conversationhistory") {
        folder.hidden = false;
    }
    drop(state);
    server
}

fn mark(listing: &FolderListing, name: &str) -> Option<bool> {
    listing.folders.iter().find(|f| f.name == name).map(|f| f.well_known)
}

#[test]
fn the_servers_own_folders_are_marked_and_the_owners_and_the_top_are_not() {
    let server = server();
    let outbox = server.state().well_known("outbox");
    server.state().mailbox.add(&outbox, "Stuck on its way", 1_800_000_000);
    let listing = run(&server).listing.unwrap();
    assert!(listing.complete);
    assert_eq!(mark(&listing, "Conversation History"), Some(true));
    assert_eq!(mark(&listing, "Inbox"), Some(true));
    assert_eq!(mark(&listing, "Outbox"), Some(true), "the server's Outbox, once it holds mail");
    assert_eq!(mark(&listing, "Projects"), Some(false));
    // The top of the mailbox is not a folder of the listing.
    assert_eq!(mark(&listing, "Top of Information Store"), None);
}

#[test]
fn a_server_error_every_time_for_one_of_them_takes_it_as_not_there() {
    for status in [500, 502] {
        let server = server();
        // However often it is asked.
        for _ in 0..12 {
            server.state().fail_next.push(("GET /v1.0/me/mailFolders/conversationhistory".into(), status, "ServiceUnavailable".into()));
        }
        let result = run(&server);
        let listing = result.listing.unwrap();
        assert!(listing.complete, "{status}: {:?}", result.errors);
        assert_eq!(mark(&listing, "Conversation History"), Some(false), "{status}: not known this run");
        assert_eq!(mark(&listing, "Inbox"), Some(true), "{status}");
    }
}

#[test]
fn a_change_of_one_of_them_is_refused_without_asking_and_the_listing_goes_on() {
    let server = server();
    let own = server.state().well_known("conversationhistory");
    let deleted = server.state().well_known("deleteditems");
    let projects = server.state().folders.iter().find(|f| f.name == "Projects").map(|f| f.id.clone()).unwrap();
    let changes = vec![
        FolderChange::Rename { folder: 41, id: own.clone(), name: "Mine".into() },
        FolderChange::Move { folder: 41, id: own.clone(), name: String::new(), parent: deleted.clone() },
        FolderChange::Delete { id: own.clone(), shown: Default::default() },
        // The owner's own still goes.
        FolderChange::Rename { folder: 42, id: projects.clone(), name: "Projects 2026".into() },
    ];
    let request = GraphMailRequest { account: 3, email: "owner@example.org".into(), changes, ..Default::default() };
    let result = sync_folders_with(&server.url(), crate::graph::standin::TOKEN, &request, Arc::new(Gate::new()), QUICK);
    assert_eq!(result.changes.len(), 4, "{:?}", result.changes);
    for done in result.changes.iter().take(3) {
        assert!(matches!(&done.outcome, ChangeOutcome::Refused { why } if why.contains("server's own")), "{done:?}");
    }
    assert!(matches!(result.changes[3].outcome, ChangeOutcome::Done { .. }), "{:?}", result.changes[3]);
    // Nothing was asked of the server's own folder but to tell it apart.
    let asked = server.state().requests.iter().filter(|a| a.method != "GET" && a.target.contains(&own)).count();
    assert_eq!(asked, 0);
    assert!(result.listing.is_some_and(|l| l.complete), "{:?}", result.errors);
    assert_eq!(server.state().folders.iter().find(|f| f.id == own).map(|f| f.name.clone()).as_deref(), Some("Conversation History"));
}
