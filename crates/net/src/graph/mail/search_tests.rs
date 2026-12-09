// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! More results on the server (R6.2) against the strict Graph stand-in, and against answers
//! that are anything at all. Nothing here leaves this machine; every message is invented.

use std::sync::Arc;
use std::time::Duration;

use mailcraft_model::sync::{GraphSearchRequest, GraphSearchResult, SharedRefusal};
use proptest::prelude::*;
use serde_json::json;

use super::search::{search_messages_with, search_value};
use crate::fake::FakeHttp;
use crate::graph::pace::{Gate, Retry};
use crate::graph::standin::{StandIn, TOKEN};

const QUICK: Retry = Retry { tries: 2, first_wait: Duration::from_millis(5), longest_wait: Duration::from_secs(60) };
const NOW: i64 = 1_790_000_000;
const SHARED: &str = "support@example.org";

fn request(email: &str, shared: bool, folder: &str, query: &str) -> GraphSearchRequest {
    GraphSearchRequest { account: 3, email: email.into(), shared, ticket: 7, folder: folder.into(), query: query.into(), ..Default::default() }
}

fn ask(base: &str, request: &GraphSearchRequest) -> GraphSearchResult {
    search_messages_with(base, TOKEN, request, Arc::new(Gate::new()), QUICK)
}

fn subjects(result: &GraphSearchResult) -> Vec<&str> {
    result.messages.iter().map(|m| m.subject.as_str()).collect()
}

#[test]
fn what_goes_to_the_server_is_what_its_search_understands() {
    assert_eq!(search_value("budget").as_deref(), Some(r#""budget""#));
    assert_eq!(
        search_value("budget from:ada@example.org subject:plan has:attachment is:important").as_deref(),
        Some(r#""budget AND from:ada@example.org AND subject:plan AND hasAttachments:true AND importance:high""#)
    );
    assert_eq!(search_value(r#"budget from:ada@example.org subject:"q4 plan" has:attachment is:important"#), None);
    // What it has no words for is checked here: nothing of it goes.
    assert_eq!(search_value("budget -lunch is:unread category:red after:2026-01-01 importance:normal").as_deref(), Some(r#""budget""#));
    assert_eq!(search_value("is:unread"), None);
    assert_eq!(search_value(""), None);
    // The syntax's own words and marks are only words in it.
    assert_eq!(search_value(r#"AND OR (x) a\b c*d ef"#).as_deref(), Some(r#""and AND or AND x AND \"a b\" AND \"c d\" AND ef""#));
    assert_eq!(search_value(r#"AND OR (x) a\b c*d "e"f"#), None);
    // Case and accents as the owner wrote them: the server folds them as it does.
    assert_eq!(search_value("Gvožđar").as_deref(), Some(r#""Gvožđar""#));
    // #301: a whole address goes whole, one with a `+` in quotes, where the syntax reads `+` as
    // text; one it can't take as it is stays to be checked here, and nothing else is lost.
    assert_eq!(search_value("from:Ada@Example.org").as_deref(), Some(r#""from:ada@example.org""#));
    assert_eq!(search_value("from:ada+news@example.org budget").as_deref(), Some(r#""from:\"ada+news@example.org\" AND budget""#));
    assert_eq!(search_value("Ada+News@example.org").as_deref(), Some(r#""\"Ada+News@example.org\"""#));
    assert_eq!(search_value("c+plus").as_deref(), Some(r#""\"c plus\"""#));
    assert_eq!(search_value("from:ada!news@example.org budget").as_deref(), Some(r#""budget""#));
}

#[test]
fn the_whole_mailbox_is_searched_fifty_a_page_newest_first_and_the_next_page_follows_the_servers_link() {
    let server = StandIn::start().unwrap();
    let inbox = server.state().well_known("inbox");
    let archive = server.state().well_known("archive");
    {
        let mut state = server.state();
        for i in 0..70 {
            state.mailbox.add(&inbox, &format!("Budget {i}"), NOW - 60 * i);
        }
        state.mailbox.add(&archive, "Budget archived", NOW + 60);
        state.mailbox.add(&inbox, "Lunch", NOW + 120);
    }
    let first = ask(&server.url(), &request("owner@example.org", false, "", "budget"));
    assert!(first.errors.is_empty(), "{:?}", first.errors);
    assert_eq!((first.account, first.ticket, first.email.as_str()), (3, 7, "owner@example.org"));
    assert_eq!(first.messages.len(), 50);
    assert_eq!(first.messages[0].subject, "Budget archived");
    assert_eq!(first.messages[0].server.folder, archive, "each in its folder");
    assert!(first.messages.windows(2).all(|w| w[0].received >= w[1].received));
    assert!(!first.next.is_empty());
    let asked = server.state().requests.last().cloned().unwrap();
    assert_eq!(asked.path.join("/"), "v1.0/me/messages");
    let param = |name: &str| asked.query.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
    assert_eq!(param("$search").as_deref(), Some("\"budget\""));
    assert_eq!(param("$top").as_deref(), Some("50"));
    assert_eq!(param("$select").as_deref(), Some(super::down::FIELDS));
    assert!(param("$filter").is_none() && param("$orderby").is_none());
    assert!(asked.header("prefer").contains("ImmutableId") && asked.header("consistencylevel").is_empty());

    let second = ask(&server.url(), &GraphSearchRequest { next: first.next.clone(), ..request("owner@example.org", false, "", "budget") });
    assert_eq!(second.messages.len(), 21);
    assert!(second.next.is_empty(), "at its end");
    assert!(subjects(&first).iter().chain(subjects(&second).iter()).all(|s| s.starts_with("Budget")));

    // One folder: that folder alone.
    let folder = ask(&server.url(), &request("owner@example.org", false, &archive, "budget"));
    assert_eq!(subjects(&folder), ["Budget archived"]);
    let asked = server.state().requests.last().cloned().unwrap();
    assert_eq!(asked.path, ["v1.0", "me", "mailFolders", archive.as_str(), "messages"]);
    assert_eq!(server.state().searches, 3);
}

#[test]
fn a_shared_mailbox_is_searched_at_its_own_address_and_nothing_of_it_reaches_me() {
    let server = StandIn::start().unwrap();
    server.state().add_other(SHARED, true);
    let theirs = server.state().other(SHARED).unwrap().folders.iter().find(|f| f.well_known == "inbox").unwrap().id.clone();
    let mine = server.state().well_known("inbox");
    server.state().other(SHARED).unwrap().mailbox.generate(&theirs, 60, NOW);
    server.state().mailbox.add(&mine, "Message 0 of the owner", NOW);
    let first = ask(&server.url(), &request(SHARED, true, "", "message"));
    assert_eq!(first.messages.len(), 50, "{:?}", first.errors);
    assert!(first.messages.iter().all(|m| m.server.folder == theirs));
    let second = ask(&server.url(), &GraphSearchRequest { next: first.next.clone(), ..request(SHARED, true, "", "message") });
    assert_eq!(second.messages.len(), 10);
    let folder = ask(&server.url(), &request(SHARED, true, &theirs, "subject:message"));
    assert_eq!(folder.messages.len(), 50);
    for asked in server.state().requests.iter() {
        let path = asked.path.join("/");
        assert!(path.starts_with(&format!("v1.0/users/{SHARED}/")), "{path}");
    }
    let dated = GraphSearchRequest { received: Some((None, Some(NOW + 1))), ..request(SHARED, true, "", "received:today") };
    let first = ask(&server.url(), &dated);
    assert_eq!(first.messages.len(), 50, "{:?}", first.errors);
    let second = ask(&server.url(), &GraphSearchRequest { next: first.next, ..dated });
    assert_eq!(second.messages.len(), 10, "{:?}", second.errors);
    assert!(first.messages.iter().chain(&second.messages).all(|m| m.server.folder == theirs));
    // A next page at the owner's own mailbox is never asked for a shared one.
    let before = server.state().requests.len();
    let astray = format!("{}/v1.0/me/messages?$search=%22message%22&$skip=50", server.url());
    let refused = ask(&server.url(), &GraphSearchRequest { next: astray, ..request(SHARED, true, "", "message") });
    assert!(refused.messages.is_empty() && !refused.errors.is_empty());
    assert_eq!(server.state().requests.len(), before);
    // Nor anywhere but Graph, for any mailbox.
    let elsewhere = ask(
        &server.url(),
        &GraphSearchRequest { next: "https://elsewhere.example/v1.0/me/messages".into(), ..request("owner@example.org", false, "", "x") },
    );
    assert!(!elsewhere.errors.is_empty());
    assert_eq!(server.state().requests.len(), before);

    // Without Full Access: said as a run says it, with no address in it.
    server.state().add_other("closed@example.org", false);
    let closed = ask(&server.url(), &request("closed@example.org", true, "", "message"));
    assert_eq!(closed.refused, Some(SharedRefusal::NoAccess));
    assert!(closed.errors.iter().all(|e| !e.contains("closed@")) && closed.errors.iter().any(|e| e.contains("Full Access")), "{:?}", closed.errors);
    // An address with no mailbox.
    let nobody = ask(&server.url(), &request("nobody@example.org", true, "", "message"));
    assert_eq!(nobody.refused, Some(SharedRefusal::NoMailbox));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Whatever bytes come back, a search never panics.
    #[test]
    fn whatever_comes_back_never_panics(body in proptest::collection::vec(any::<u8>(), 0..400)) {
        let mut answer = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n".to_vec();
        answer.extend(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes());
        answer.extend(&body);
        let server = FakeHttp::answering(answer);
        let _ = ask(&server.url(""), &request("owner@example.org", false, "", "budget"));
    }
}
