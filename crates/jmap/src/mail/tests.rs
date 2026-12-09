// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A run over the stand-in and over scripted servers: what is asked of the server and in how many
//! requests, the pieces it comes in, how it ends, and what a hostile server makes of it. The reading of a
//! mailbox list and of an email has tests of its own, beside each (`folders`, `message`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use mailcraft_model::FlagStatus;
use mailcraft_model::sync::JmapKnown;
use proptest::prelude::*;
use serde_json::json;

use super::*;
use crate::standin::{SESSION, StandIn, TOKEN};
use crate::{Credentials, HttpRequest, HttpResponse, block_on};

const ME: &str = "ada@example.org";
const ID: u64 = 3;

/// A stand-in with the mailboxes a person has: the Inbox and its fellows by role, and a folder of their own
/// with one inside it. None has mail yet.
struct Ids {
    inbox: String,
    drafts: String,
    sent: String,
    trash: String,
    projects: String,
    apollo: String,
}

fn world() -> (StandIn, Ids) {
    let stand_in = StandIn::new();
    let ids = stand_in.with(|d| {
        let inbox = d.mailbox("Inbox", None, Some("inbox"));
        let drafts = d.mailbox("Drafts", None, Some("drafts"));
        let sent = d.mailbox("Sent", None, Some("sent"));
        let trash = d.mailbox("Trash", None, Some("trash"));
        let projects = d.mailbox("Projects", None, None);
        let apollo = d.mailbox("Apollo", Some(&projects), None);
        Ids { inbox, drafts, sent, trash, projects, apollo }
    });
    (stand_in, ids)
}

/// A message as a mail program writes one, sent at 07:30 UTC on 15 October 2026 by a person in the zone two
/// hours ahead.
fn mail(subject: &str) -> Vec<u8> {
    format!(
        "From: Zoe Park <zoe@example.org>\r\nTo: Ada <{ME}>\r\nSubject: {subject}\r\nMessage-ID: <{subject}@example.org>\r\nDate: Thu, 15 Oct 2026 09:30:00 +0200\r\n\r\nHello about {subject}.\r\n"
    )
    .into_bytes()
}

/// When the email numbered `n` arrives: later for a bigger `n`.
fn at(n: usize) -> String {
    format!("2026-01-01T{:02}:{:02}:{:02}Z", n / 3600, (n % 3600) / 60, n % 60)
}

/// An email in `mailbox` that arrives at the time `n` stands for: its id.
fn deliver(stand_in: &StandIn, mailbox: &str, subject: &str, keywords: &[&str], n: usize) -> String {
    stand_in.with(|d| d.deliver(mailbox, &mail(subject), keywords, &at(n)))
}

fn request(window: u32, scope: JmapScope, list_folders: bool) -> JmapMailRequest {
    JmapMailRequest { account: ID, email: ME.into(), session: SESSION.into(), bearer: true, window, list_folders, scope, ..Default::default() }
}

/// A run that reads every mailbox, the list of them first.
fn everything(window: u32) -> JmapMailRequest {
    request(window, JmapScope::All, true)
}

/// A run that reads the Inbox and the mailboxes named, with no list.
fn light(window: u32, also: &[&str]) -> JmapMailRequest {
    request(window, JmapScope::Light { also: also.iter().map(|id| id.to_string()).collect() }, false)
}

/// What the engine has of `mailbox`: these ids.
fn has(request: &mut JmapMailRequest, mailbox: &str, ids: &[&str]) {
    request.known.push(JmapKnown { mailbox: mailbox.into(), ids: ids.iter().map(|id| id.to_string()).collect() });
}

/// Every piece of a run over `http`, signed in with the stand-in's token.
fn run_over<H: HttpExchange>(http: H, session: &str, request: &JmapMailRequest, cancel: &AtomicBool) -> Vec<JmapMailResult> {
    let client = block_on(Connection::connect(http, session, Credentials::bearer(TOKEN).unwrap())).unwrap();
    let mut pieces = Vec::new();
    block_on(sync_mail(&client, request, cancel, &mut |piece| pieces.push(piece)));
    well_formed(&pieces);
    pieces
}

fn run(stand_in: &StandIn, request: &JmapMailRequest) -> Vec<JmapMailResult> {
    run_over(stand_in.clone(), SESSION, request, &AtomicBool::new(false))
}

/// What every run is like: pieces for the account, all `partial` but the last, which has no page and no
/// listing; the listing, if there is one, first.
fn well_formed(pieces: &[JmapMailResult]) {
    let (last, rest) = pieces.split_last().expect("a run ends with a piece");
    assert!(!last.partial && last.pages.is_empty() && last.listing.is_none() && last.progress.is_none(), "{last:?}");
    assert!(rest.iter().all(|piece| piece.partial && piece.errors.is_empty() && !piece.whole && !piece.stopped), "{rest:?}");
    assert!(pieces.iter().all(|piece| (piece.account, piece.email.as_str(), piece.session.as_str()) == (ID, ME, SESSION)));
    assert!(pieces.iter().skip(1).all(|piece| piece.listing.is_none()), "the listing comes first");
    // A piece is the list, or one window with how far the run has got.
    for piece in rest {
        match (&piece.listing, piece.pages.len()) {
            (Some(_), 0) => assert!(piece.progress.is_none()),
            (None, 1) => assert!(piece.progress.is_some()),
            _ => panic!("a piece that is neither the list nor a window: {piece:?}"),
        }
    }
    assert!(!(last.whole && (last.stopped || last.auth_refused || last.busy_for.is_some() || !last.errors.is_empty())), "{last:?}");
}

fn last(pieces: &[JmapMailResult]) -> &JmapMailResult {
    pieces.last().expect("a run ends with a piece")
}

fn pages(pieces: &[JmapMailResult]) -> Vec<&MessagePage> {
    pieces.iter().flat_map(|piece| piece.pages.iter()).collect()
}

fn page_of<'a>(pieces: &'a [JmapMailResult], mailbox: &str) -> &'a MessagePage {
    pages(pieces).into_iter().find(|page| page.folder == mailbox).unwrap_or_else(|| panic!("no window of {mailbox}"))
}

fn subjects(page: &MessagePage) -> Vec<&str> {
    page.messages.iter().map(|m| m.subject.as_str()).collect()
}

fn ids_of(page: &MessagePage) -> Vec<&str> {
    page.messages.iter().map(|m| m.server.id.as_str()).collect()
}

fn folders_read(pieces: &[JmapMailResult]) -> Vec<&str> {
    pages(pieces).iter().map(|page| page.folder.as_str()).collect()
}

/// The time an ISO date names.
fn time(iso: &str) -> i64 {
    mailcraft_time::iso_to_timestamp(iso, 0).unwrap()
}

#[test]
fn a_first_run_lists_the_mailboxes_and_reads_each_window_whole() {
    let (stand_in, ids) = world();
    let first = deliver(&stand_in, &ids.inbox, "first", &["$seen"], 1);
    let second = deliver(&stand_in, &ids.inbox, "second", &[], 2);
    let third = deliver(&stand_in, &ids.inbox, "third", &["$flagged", "$answered"], 3);
    let outgoing = deliver(&stand_in, &ids.sent, "outgoing", &["$seen", "$forwarded"], 4);
    let draft = deliver(&stand_in, &ids.drafts, "draft", &["$draft", "$seen"], 5);
    let nested = deliver(&stand_in, &ids.apollo, "nested", &[], 6);
    let pieces = run(&stand_in, &everything(500));

    // The pieces: the list, the windows (the Inbox, the special mailboxes, the rest), the end.
    assert_eq!(pieces.len(), 8);
    assert_eq!(folders_read(&pieces), [&ids.inbox, &ids.drafts, &ids.sent, &ids.trash, &ids.projects, &ids.apollo]);
    let listing = pieces[0].listing.as_ref().unwrap();
    assert!(listing.complete);
    let tree: Vec<(&str, &str, FolderKind, &str)> =
        listing.folders.iter().map(|f| (f.name.as_str(), f.id.as_str(), f.kind, f.parent.as_str())).collect();
    assert_eq!(
        tree,
        [
            ("Inbox", ids.inbox.as_str(), FolderKind::Inbox, ""),
            ("Drafts", ids.drafts.as_str(), FolderKind::Drafts, ""),
            ("Sent", ids.sent.as_str(), FolderKind::Sent, ""),
            ("Trash", ids.trash.as_str(), FolderKind::Deleted, ""),
            ("Projects", ids.projects.as_str(), FolderKind::Custom, ""),
            ("Apollo", ids.apollo.as_str(), FolderKind::Custom, ids.projects.as_str()),
        ]
    );
    assert_eq!((listing.folders[0].total, listing.folders[0].unread), (3, 2));

    // The Inbox: newest first, every message whole, the keywords as marks.
    let inbox = page_of(&pieces, &ids.inbox);
    assert!(inbox.afresh && inbox.removed.is_empty() && inbox.link.is_empty());
    assert_eq!(subjects(inbox), ["third", "second", "first"]);
    assert_eq!(ids_of(inbox), [third.as_str(), second.as_str(), first.as_str()]);
    let m = &inbox.messages[0];
    assert_eq!((m.message_id.as_str(), m.from.name.as_str(), m.from.email.as_str()), ("third@example.org", "Zoe Park", "zoe@example.org"));
    assert_eq!((m.to.len(), m.to[0].name.as_str(), m.to[0].email.as_str()), (1, "Ada", ME));
    assert_eq!((m.sent, m.received), (time("2026-10-15T07:30:00Z"), time("2026-01-01T00:00:03Z")));
    assert_eq!((m.preview.as_str(), m.has_attachments, m.draft), ("Hello about third.", Some(false), Some(false)));
    assert_eq!(m.server.size, u64::try_from(mail("third").len()).unwrap());
    assert_eq!(
        (m.server.folder.as_str(), m.server.read, m.server.flag, m.server.answered, m.server.forwarded),
        (ids.inbox.as_str(), Some(false), FlagStatus::Flagged, true, false)
    );
    assert_eq!((inbox.messages[1].server.read, inbox.messages[1].server.flag), (Some(false), FlagStatus::None));
    assert_eq!(inbox.messages[2].server.read, Some(true));
    // The others: their own marks and their own mailbox.
    let sent = &page_of(&pieces, &ids.sent).messages[0];
    assert_eq!(
        (sent.server.id.as_str(), sent.server.read, sent.server.forwarded, sent.server.folder.as_str()),
        (outgoing.as_str(), Some(true), true, ids.sent.as_str())
    );
    let drafted = &page_of(&pieces, &ids.drafts).messages[0];
    assert_eq!((drafted.server.id.as_str(), drafted.draft, drafted.server.read), (draft.as_str(), Some(true), Some(true)));
    assert_eq!(ids_of(page_of(&pieces, &ids.apollo)), [nested.as_str()]);
    // Mailboxes with no mail are complete listings of nothing.
    assert!(page_of(&pieces, &ids.trash).messages.is_empty() && page_of(&pieces, &ids.trash).afresh);

    // How far it got, mailbox by mailbox.
    let progress: Vec<(u32, u32, u32, u32)> =
        pieces.iter().filter_map(|p| p.progress.as_ref()).map(|p| (p.read, p.total, p.number, p.folders)).collect();
    assert_eq!(progress, [(3, 3, 1, 6), (1, 1, 2, 6), (1, 1, 3, 6), (0, 0, 4, 6), (0, 0, 5, 6), (1, 1, 6, 6)]);
    assert_eq!(pieces[1].progress.as_ref().map(|p| p.folder.as_str()), Some(ids.inbox.as_str()));

    // It ended whole.
    let end = last(&pieces);
    assert!(end.whole && !end.stopped && !end.auth_refused && end.busy_for.is_none() && end.errors.is_empty(), "{end:?}");

    // The work: the list; for each mailbox one request of two calls, and one for the emails it had to read whole.
    let window = ["Email/query", "Email/get"];
    let mut calls = vec!["Mailbox/get"];
    for whole in [true, true, true, false, false, true] {
        calls.extend(window);
        if whole {
            calls.push("Email/get");
        }
    }
    assert_eq!(stand_in.calls(), calls);
    assert_eq!(stand_in.api_requests(), 1 + 6 + 4);
}

#[test]
fn the_second_run_reads_the_keywords_of_what_the_engine_has_and_the_headers_of_what_it_lacks() {
    let (stand_in, ids) = world();
    let first = deliver(&stand_in, &ids.inbox, "first", &["$seen"], 1);
    let second = deliver(&stand_in, &ids.inbox, "second", &[], 2);
    let third = deliver(&stand_in, &ids.inbox, "third", &[], 3);
    // Another client reads one, flags one, and deletes one; another message comes.
    stand_in.with(|d| {
        d.set_keyword(&second, "$seen", true);
        d.set_keyword(&third, "$flagged", true);
        d.remove(&first);
    });
    let fourth = deliver(&stand_in, &ids.inbox, "fourth", &[], 4);
    stand_in.with(|d| d.seen.clear());
    let mut again = light(500, &[]);
    has(&mut again, &ids.inbox, &[&third, &second, &first]);
    let pieces = run(&stand_in, &again);

    // Only the Inbox (a run without a list, and none named); the list is asked for all the same.
    assert_eq!(pieces.len(), 2);
    assert!(pieces[0].listing.is_none());
    let inbox = page_of(&pieces, &ids.inbox);
    assert!(inbox.afresh, "three emails are the whole mailbox: the one that went is not in it");
    assert_eq!(ids_of(inbox), [fourth.as_str(), third.as_str(), second.as_str()]);
    // The new one whole; the ones the engine has with their marks alone.
    assert_eq!((inbox.messages[0].subject.as_str(), inbox.messages[0].preview.as_str()), ("fourth", "Hello about fourth."));
    for known in &inbox.messages[1..] {
        let blank = GraphMessage { server: known.server.clone(), ..Default::default() };
        assert_eq!(known, &blank, "nothing but the marks");
        assert_eq!(known.server.folder, ids.inbox);
    }
    assert_eq!((inbox.messages[1].server.read, inbox.messages[1].server.flag), (Some(false), FlagStatus::Flagged));
    assert_eq!((inbox.messages[2].server.read, inbox.messages[2].server.flag), (Some(true), FlagStatus::None));

    // Asked: the list, the window with the keywords only, and the headers of the one email it lacked.
    let asked = stand_in.asked();
    let shape: Vec<(&str, Option<usize>, Vec<&str>)> =
        asked.iter().map(|a| (a.method.as_str(), a.ids, a.properties.iter().map(String::as_str).collect())).collect();
    assert_eq!(
        shape,
        [
            ("Mailbox/get", None, MAILBOX_PROPERTIES.to_vec()),
            ("Email/query", None, vec![]),
            ("Email/get", Some(3), WINDOW_PROPERTIES.to_vec()),
            ("Email/get", Some(1), EMAIL_PROPERTIES.to_vec()),
        ]
    );
    assert_eq!((asked[1].mailbox.as_deref(), asked[1].limit), (Some(ids.inbox.as_str()), Some(500)));
    assert!(EMAIL_PROPERTIES.contains(&"headers") && !WINDOW_PROPERTIES.contains(&"headers"));

    // With everything known the headers are not asked for at all.
    let mut all_known = light(500, &[]);
    has(&mut all_known, &ids.inbox, &[&fourth, &third, &second]);
    stand_in.with(|d| d.seen.clear());
    let pieces = run(&stand_in, &all_known);
    assert_eq!(stand_in.calls(), ["Mailbox/get", "Email/query", "Email/get"]);
    assert_eq!(page_of(&pieces, &ids.inbox).messages.len(), 3);
    // Known in another mailbox is not known in this one.
    let mut elsewhere = light(500, &[]);
    has(&mut elsewhere, &ids.sent, &[&fourth, &third, &second]);
    stand_in.with(|d| d.seen.clear());
    let pieces = run(&stand_in, &elsewhere);
    assert_eq!(stand_in.calls(), ["Mailbox/get", "Email/query", "Email/get", "Email/get"]);
    assert!(page_of(&pieces, &ids.inbox).messages.iter().all(|m| !m.subject.is_empty()));
}

/// What a scripted server answers to one request.
type Reply = Result<HttpResponse, TransportError>;

/// A server that answers as a function says, and keeps what it was sent.
#[derive(Clone)]
struct Fake {
    answer: Rc<dyn Fn(&HttpRequest) -> Reply>,
    sent: Rc<RefCell<Vec<HttpRequest>>>,
}

impl Fake {
    fn new(answer: impl Fn(&HttpRequest) -> Reply + 'static) -> Fake {
        Fake { answer: Rc::new(answer), sent: Rc::default() }
    }
}

impl HttpExchange for Fake {
    async fn exchange(&self, req: &HttpRequest) -> Reply {
        self.sent.borrow_mut().push(req.clone());
        (self.answer)(req)
    }
}
/// The emails `ids`, whole, in `M1`.
fn emails(ids: &[&str]) -> Value {
    let list: Vec<Value> = ids
        .iter()
        .map(|id| {
            json!({
                "id": id, "blobId": format!("B{id}"), "keywords": {"$seen": true}, "mailboxIds": {"M1": true}, "size": 100,
                "receivedAt": "2026-10-15T07:30:00Z", "hasAttachment": false, "preview": format!("About {id}"),
                "headers": [{"name": "Subject", "value": format!(" Subject of {id}")}, {"name": "From", "value": " Zoe <zoe@example.org>"}],
            })
        })
        .collect();
    json!({"accountId": "A1", "state": "1", "list": list, "notFound": []})
}
