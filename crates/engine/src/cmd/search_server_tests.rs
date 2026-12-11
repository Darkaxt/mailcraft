// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! More results on the server (R6.2): what the engine asks a host to search, and what it makes
//! of what comes back. (Against the Graph stand-in: `crates/net/src/graph/mail/search_tests.rs`,
//! and the window's part in `crates/ui-egui/src/server_search.rs`.)

use mailcraft_model::sync::{FolderListing, GraphFolder, GraphMailResult, GraphMessage, GraphSearchResult, MessagePage, ServerMessage};
use mailcraft_model::{FolderKind, Id};
use serde_json::json;

use super::*;
use crate::cmd::graph_mail::apply_graph_mail;

const OWNER: &str = "owner@example.org";
const SHARED: &str = "support@example.org";
const NOW: i64 = 1_790_000_000;

/// A session with a local account, a Microsoft account and a shared mailbox opened through it,
/// each Microsoft mailbox with its Inbox, Deleted Items and Archive listed; their ids.
fn session() -> (Session, Id, Id, Id) {
    let mut s = Session::empty();
    let local = s.run("account.add", &json!({"email": "ada@example.org"})).unwrap()["id"].as_u64().unwrap();
    let owner = s.run("account.add", &json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let shared = s.run("account.addSharedMailbox", &json!({"address": SHARED})).unwrap()["id"].as_u64().unwrap();
    for (account, email) in [(owner, OWNER), (shared, SHARED)] {
        let folder = |id: &str, name: &str, kind| GraphFolder { id: id.into(), name: name.into(), kind, ..Default::default() };
        let folders = vec![
            folder("in", "Inbox", FolderKind::Inbox),
            folder("de", "Deleted Items", FolderKind::Deleted),
            folder("ar", "Archive", FolderKind::Archive),
        ];
        let listing =
            GraphMailResult { account, email: email.into(), listing: Some(FolderListing { folders, complete: true }), ..Default::default() };
        apply_graph_mail(&mut s, listing).unwrap();
    }
    (s, local, owner, shared)
}

fn found(id: &str, folder: &str, subject: &str, received: i64) -> GraphMessage {
    GraphMessage {
        server: ServerMessage { id: id.into(), folder: folder.into(), ..Default::default() },
        subject: subject.into(),
        received,
        sent: received - 30,
        preview: format!("About {subject}."),
        ..Default::default()
    }
}

fn search(s: &mut Session, query: &str, scope: &str) {
    s.run("view.search", &json!({"query": query, "scope": scope})).unwrap();
}

fn asked(s: &mut Session) -> Vec<mailcraft_model::sync::GraphSearchRequest> {
    serde_json::from_value(s.run("sync.graphSearchRequest", &json!({})).unwrap()["requests"].clone()).unwrap()
}

#[test]
fn complete_source_queries_never_dispatch_partial_provider_searches() {
    let (mut s, _, _, _) = session();
    for query in [
        r#"budget body:"exact phrase beyond the preview""#,
        "budget header:trace",
        "budget attachmenttext:invoice",
        "budget case:sensitive from:Ada@example.org",
        "budget alias:shop@example.org",
    ] {
        search(&mut s, query, "everywhere");
        assert!(crate::cmd::search_server::offered_reason(&s).is_some(), "{query}");
        assert!(s.run("sync.graphSearchRequest", &json!({})).is_err(), "{query}");
        assert!(!s.server_search.asked(), "no provider request was dispatched: {query}");
    }
    search(&mut s, "budget from:ada@example.org", "everywhere");
    assert!(!asked(&mut s).is_empty(), "ordinary explicit provider search remains available");
}

fn answer(s: &mut Session, request: &mailcraft_model::sync::GraphSearchRequest, messages: Vec<GraphMessage>, next: &str) -> Value {
    let result = GraphSearchResult {
        account: request.account,
        email: request.email.clone(),
        ticket: request.ticket,
        messages,
        next: next.into(),
        ..Default::default()
    };
    s.run("sync.applyGraphSearch", &json!({"result": result})).unwrap()
}

fn subjects(s: &Session) -> Vec<String> {
    s.server_search.results.iter().map(|r| r.found.subject.clone()).collect()
}

#[test]
fn all_mailboxes_asks_each_microsoft_mailbox_once_and_current_folder_that_folder() {
    let (mut s, local, owner, shared) = session();
    // Nothing is asked of anybody until the owner asks.
    search(&mut s, "budget", "everywhere");
    assert!(!s.server_search.asked());
    let requests = asked(&mut s);
    let whose: Vec<(Id, bool, &str)> = requests.iter().map(|r| (r.account, r.shared, r.folder.as_str())).collect();
    assert_eq!(whose, [(owner, false, ""), (shared, true, "")], "not the local account");
    assert!(requests.iter().all(|r| r.query == "budget" && r.next.is_empty()));
    // Asked again while they are out: nothing more.
    assert!(asked(&mut s).is_empty());

    // Current Folder: that folder of that mailbox.
    s.view.folder = s.mailbox.folder_by_server(shared, "ar").unwrap();
    search(&mut s, "budget", "folder");
    let requests = asked(&mut s);
    assert_eq!(requests.iter().map(|r| (r.account, r.folder.as_str())).collect::<Vec<_>>(), [(shared, "ar")]);
    // A folder of a local account, or one the server doesn't have yet: nothing to ask.
    s.view.folder = s.mailbox.folder_of_kind(local, FolderKind::Inbox).unwrap();
    search(&mut s, "budget", "folder");
    assert!(crate::cmd::search_server::offered_reason(&s).is_some());
    assert!(s.run("sync.graphSearchRequest", &json!({})).is_err());
    // The shared mailbox closed: only the owner's own.
    s.run("account.removeSharedMailbox", &json!({"address": SHARED})).unwrap();
    search(&mut s, "budget", "everywhere");
    assert_eq!(asked(&mut s).iter().map(|r| r.account).collect::<Vec<_>>(), [owner]);
}

#[test]
fn changing_the_owners_account_kind_discards_a_shared_mailbox_search() {
    let (mut s, _, owner, shared) = session();
    s.view.folder = s.mailbox.folder_by_server(shared, "ar").unwrap();
    search(&mut s, "budget", "folder");
    let first = asked(&mut s).pop().unwrap();
    assert_eq!(first.account, shared);
    answer(&mut s, &first, vec![found("first", "ar", "Budget first", NOW)], "https://graph.example.org/next");
    assert_eq!(subjects(&s), ["Budget first"]);
    let next = asked(&mut s).pop().unwrap();
    assert!(s.server_search.waiting());
    assert!(!next.next.is_empty());

    s.run("account.edit", &json!({"id": owner, "kind": "local"})).unwrap();
    assert!(s.mailbox.owner_of(shared).is_none());
    assert_ne!(s.server_search.ticket, next.ticket);
    assert!(!s.server_search.waiting());
    assert!(s.server_search.mailboxes.is_empty() && s.server_search.results.is_empty());
    let late = answer(&mut s, &next, vec![found("late", "ar", "Budget late", NOW)], "");
    assert_eq!(late["stale"], true);
    assert!(s.server_search.results.is_empty());
}

#[test]
fn results_come_fifty_a_page_newest_first_and_mail_here_shows_once_locally() {
    let (mut s, _, owner, _) = session();
    s.run("account.removeSharedMailbox", &json!({"address": SHARED})).unwrap();
    // One message the server will find is here already.
    let inbox = s.mailbox.folder_by_server(owner, "in").unwrap();
    let page = MessagePage {
        folder: "in".into(),
        messages: vec![found("AAkA-here", "in", "Budget here", NOW)],
        link: "https://graph.example.org/d".into(),
        ..Default::default()
    };
    apply_graph_mail(&mut s, GraphMailResult { account: owner, email: OWNER.into(), pages: vec![page], partial: true, ..Default::default() })
        .unwrap();
    search(&mut s, "budget", "everywhere");
    let first = asked(&mut s).remove(0);
    let mut messages: Vec<GraphMessage> = (0..50).map(|i| found(&format!("AAkA-{i}"), "in", &format!("Budget {i}"), NOW - 60 * (i + 1))).collect();
    messages.push(found("AAkA-here", "in", "Budget here", NOW));
    // The server's order is by when sent: arrival may differ, and newest first is by arrival.
    messages.swap(0, 7);
    let said = answer(&mut s, &first, messages, "https://graph.microsoft.com/v1.0/me/messages?$skip=50");
    assert_eq!((said["taken"].as_u64(), said["more"].as_bool()), (Some(50), Some(true)));
    let shown = subjects(&s);
    assert_eq!(shown.first().map(String::as_str), Some("Budget 0"));
    assert!(!shown.contains(&"Budget here".to_string()), "shown once, among the local results");
    assert!(s.server_search.results.iter().all(|r| r.folder == inbox && r.opened.is_none()));
    // Nothing of it is in the mailbox.
    assert_eq!(s.mailbox.count(inbox), 1);
    // The next page goes on from the server's link; a page that came twice adds nothing.
    let next = asked(&mut s).remove(0);
    assert_eq!(next.next, "https://graph.microsoft.com/v1.0/me/messages?$skip=50");
    let again: Vec<GraphMessage> = (45..60).map(|i| found(&format!("AAkA-{i}"), "in", &format!("Budget {i}"), NOW - 60 * (i + 1))).collect();
    let said = answer(&mut s, &next, again, "");
    assert_eq!((said["taken"].as_u64(), said["more"].as_bool()), (Some(10), Some(false)));
    assert_eq!(s.server_search.results.len(), 60);
    assert!(asked(&mut s).is_empty(), "at its end");
}

#[test]
fn what_graph_doesnt_understand_is_checked_here_and_deleted_mail_stays_out_of_everywhere() {
    let (mut s, _, owner, _) = session();
    s.run("account.removeSharedMailbox", &json!({"address": SHARED})).unwrap();
    search(&mut s, "budget is:unread -draft", "everywhere");
    let request = asked(&mut s).remove(0);
    assert!(s.server_search.checked_here);
    let mut read = found("AAkA-read", "in", "Budget read", NOW);
    read.server.read = Some(true);
    let messages = vec![
        found("AAkA-1", "in", "Budget unread", NOW - 60),
        read,
        found("AAkA-2", "in", "Budget draft", NOW - 120),
        found("AAkA-3", "de", "Budget deleted", NOW - 180),
        found("AAkA-4", "nowhere", "Budget in a folder not listed", NOW - 240),
    ];
    answer(&mut s, &request, messages, "");
    assert_eq!(subjects(&s), ["Budget unread"]);
    // Current Folder on Deleted Items finds what is there.
    s.view.folder = s.mailbox.folder_by_server(owner, "de").unwrap();
    search(&mut s, "budget", "folder");
    assert!(!s.server_search.checked_here);
    let request = asked(&mut s).remove(0);
    assert_eq!(request.folder, "de");
    answer(&mut s, &request, vec![found("AAkA-3", "de", "Budget deleted", NOW - 180)], "");
    assert_eq!(subjects(&s), ["Budget deleted"]);
}
