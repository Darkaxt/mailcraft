// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The changes of messages going up: what is asked of the server for each kind, what its answers are taken
//! for, in how many calls, in which pieces, and what a hostile answer makes of it. Over the stand-in and over
//! scripted servers; every message and address is invented. The helpers here serve the tests of sending too.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use mailcraft_model::sync::{JmapChange, JmapChangeDone, JmapOutcome, SendDone};
use proptest::prelude::*;
use serde_json::json;

use super::changes::set_arguments;
use super::*;
use crate::standin::{SESSION, StandIn, TOKEN};
use crate::test_support::made_secret;
use crate::{
    CAPABILITY_CORE as CORE, CAPABILITY_MAIL as MAIL, CAPABILITY_SUBMISSION as SUBMISSION, Credentials, HttpRequest, HttpResponse, Method, block_on,
};

pub(super) const ME: &str = "ada@example.org";
pub(super) const ID: u64 = 3;
/// The session of the scripted servers, and the token they are signed in to with.
pub(super) const FAKE_SESSION: &str = "https://jmap.example.org/jmap/session";
pub(super) const FAKE_TOKEN: &str = "tok-3n-s3cret-77";

/// What a scripted server answers to one request.
pub(super) type Reply = Result<HttpResponse, TransportError>;

/// A server that answers as a function says (given the request, and how many came before it), and keeps
/// what it was sent.
#[derive(Clone)]
pub(super) struct Fake {
    answer: Rc<dyn Fn(&HttpRequest, usize) -> Reply>,
    pub(super) sent: Rc<RefCell<Vec<HttpRequest>>>,
}

impl Fake {
    pub(super) fn new(answer: impl Fn(&HttpRequest, usize) -> Reply + 'static) -> Fake {
        Fake { answer: Rc::new(answer), sent: Rc::default() }
    }

    /// The arguments of each call to `method`, in the order they were made.
    pub(super) fn args_of(&self, method: &str) -> Vec<Value> {
        self.sent.borrow().iter().filter(|req| !is_upload(req)).flat_map(calls_of).filter(|(name, _)| name == method).map(|(_, args)| args).collect()
    }

    /// The methods each request to the API called (an upload is `["upload"]`).
    pub(super) fn posts(&self) -> Vec<Vec<String>> {
        let sent = self.sent.borrow();
        let posts = sent.iter().filter(|req| req.method() == Method::Post);
        posts.map(|req| if is_upload(req) { vec!["upload".to_string()] } else { calls_of(req).into_iter().map(|(name, _)| name).collect() }).collect()
    }

    /// The uploads it was sent.
    pub(super) fn uploads(&self) -> Vec<HttpRequest> {
        self.sent.borrow().iter().filter(|req| is_upload(req)).cloned().collect()
    }
}

impl HttpExchange for Fake {
    async fn exchange(&self, req: &HttpRequest) -> Reply {
        let before = self.sent.borrow().len();
        self.sent.borrow_mut().push(req.clone());
        (self.answer)(req, before)
    }
}

pub(super) fn is_upload(req: &HttpRequest) -> bool {
    req.url().contains("/jmap/upload/")
}

/// The method calls of a request to the API: name and arguments.
pub(super) fn calls_of(req: &HttpRequest) -> Vec<(String, Value)> {
    let body: Value = serde_json::from_slice(req.body()).unwrap_or(Value::Null);
    let calls = body.get("methodCalls").and_then(Value::as_array).cloned().unwrap_or_default();
    calls.iter().map(|call| (call[0].as_str().unwrap_or_default().to_string(), call[1].clone())).collect()
}

pub(super) fn json_reply(status: u16, body: &Value) -> Reply {
    Ok(HttpResponse::new(status, serde_json::to_vec(body).unwrap()).with_field("Content-Type", "application/json"))
}

/// What a scripted server says to one method call.
pub(super) enum Answer {
    Is(Value),
    Error(&'static str, String),
    Missing,
}

/// The session of a scripted server: its core limits as `core` says, and sending when `submission`.
pub(super) fn session_reply(core: Value, submission: bool) -> Reply {
    let mut capabilities = json!({CORE: core, MAIL: {}});
    let mut account = json!({MAIL: {}});
    if submission {
        capabilities[SUBMISSION] = json!({});
        account[SUBMISSION] = json!({"maxDelayedSend": 0, "submissionExtensions": {}});
    }
    json_reply(
        200,
        &json!({
            "capabilities": capabilities,
            "accounts": {"A1": {"name": ME, "isPersonal": true, "accountCapabilities": account}},
            "primaryAccounts": {MAIL: "A1"},
            "apiUrl": "https://jmap.example.org/jmap/api",
            "downloadUrl": "/jmap/download/{accountId}/{blobId}/{name}?type={type}",
            "uploadUrl": "/jmap/upload/{accountId}/",
            "state": "1",
        }),
    )
}

/// A request to the API answered call by call, by `f` (given the call's name and arguments).
pub(super) fn api_reply(req: &HttpRequest, f: impl Fn(&str, &Value) -> Answer) -> Reply {
    let body: Value = serde_json::from_slice(req.body()).unwrap_or(Value::Null);
    let calls = body.get("methodCalls").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut responses = Vec::new();
    for call in &calls {
        let (name, id) = (call[0].as_str().unwrap_or_default(), call[2].clone());
        match f(name, &call[1]) {
            Answer::Is(value) => responses.push(json!([name, value, id])),
            Answer::Error(kind, description) => responses.push(json!(["error", {"type": kind, "description": description}, id])),
            Answer::Missing => {}
        }
    }
    json_reply(200, &json!({"methodResponses": responses, "sessionState": "1"}))
}

/// What a server with an empty Inbox, Sent and Drafts answers to the calls that read: so that a run over a
/// scripted server can go on to read after what the test is about.
pub(super) fn reading(name: &str, _args: &Value) -> Answer {
    match name {
        "Mailbox/get" => Answer::Is(json!({"accountId": "A1", "state": "1", "notFound": [], "list": [
            {"id": "M1", "name": "Inbox", "parentId": null, "role": "inbox", "totalEmails": 0, "unreadEmails": 0},
            {"id": "M2", "name": "Sent", "parentId": null, "role": "sent", "totalEmails": 0, "unreadEmails": 0},
            {"id": "M3", "name": "Drafts", "parentId": null, "role": "drafts", "totalEmails": 0, "unreadEmails": 0},
        ]})),
        "Email/query" => {
            Answer::Is(json!({"accountId": "A1", "queryState": "1", "canCalculateChanges": false, "position": 0, "ids": [], "total": 0}))
        }
        "Email/get" => Answer::Is(json!({"accountId": "A1", "state": "1", "list": [], "notFound": []})),
        _ => Answer::Missing,
    }
}

/// A scripted server of the standard kind: the session, and each call answered by `f`, or as [`reading`]
/// answers it when `f` has nothing to say (`None`).
pub(super) fn server(f: impl Fn(&str, &Value) -> Option<Answer> + 'static) -> Fake {
    Fake::new(move |req, _| {
        if req.method() == Method::Get {
            return session_reply(json!({"maxCallsInRequest": 16}), true);
        }
        api_reply(req, |name, args| f(name, args).unwrap_or_else(|| reading(name, args)))
    })
}

/// A run that lists the mailboxes and reads them all, for the account on the server at `session`.
pub(super) fn asks(session: &str) -> JmapMailRequest {
    JmapMailRequest {
        account: ID,
        email: ME.into(),
        session: session.into(),
        bearer: true,
        window: 50,
        list_folders: true,
        scope: JmapScope::All,
        ..Default::default()
    }
}

/// Every piece of a run over `http`, signed in with `token`.
pub(super) fn run_over<H: HttpExchange>(http: H, token: &str, request: &JmapMailRequest, cancel: &AtomicBool) -> Vec<JmapMailResult> {
    let pieces = run_unchecked(http, token, request, cancel);
    shaped(&pieces);
    pieces
}

/// [`run_over`], for a request that is not for the account of these tests: the pieces as they came.
pub(super) fn run_unchecked<H: HttpExchange>(http: H, token: &str, request: &JmapMailRequest, cancel: &AtomicBool) -> Vec<JmapMailResult> {
    let connection = block_on(Connection::connect(http, &request.session, Credentials::bearer(&made_secret(token)).unwrap())).unwrap();
    let mut pieces = Vec::new();
    block_on(sync_mail(&connection, request, cancel, &mut |piece| pieces.push(piece)));
    pieces
}

pub(super) fn run_fake(fake: &Fake, request: &JmapMailRequest) -> Vec<JmapMailResult> {
    run_over(fake.clone(), FAKE_TOKEN, request, &AtomicBool::new(false))
}

pub(super) fn run_stand_in(stand_in: &StandIn, request: &JmapMailRequest) -> Vec<JmapMailResult> {
    run_over(stand_in.clone(), TOKEN, request, &AtomicBool::new(false))
}

/// What every run is like: pieces for the account, all `partial` but the last; each of the others one thing
/// (what became of some changes, of one message sent, the list, or a window), and in that order.
pub(super) fn shaped(pieces: &[JmapMailResult]) {
    let (last, rest) = pieces.split_last().expect("a run ends with a piece");
    assert!(!last.partial && last.pages.is_empty() && last.listing.is_none() && last.changes.is_empty() && last.sent.is_empty(), "{last:?}");
    assert!(last.contacts.is_empty() && last.contacts_sent.is_none(), "{last:?}");
    assert!(last.calendar_list.is_none() && last.calendar_events.is_empty(), "{last:?}");
    assert!(rest.iter().all(|piece| !piece.calendars_read), "{rest:?}");
    assert!(rest.iter().all(|piece| piece.partial && piece.errors.is_empty() && !piece.whole && !piece.stopped), "{rest:?}");
    assert!(pieces.iter().all(|piece| piece.account == ID && piece.email == ME && !piece.session.is_empty()));
    let kinds: Vec<usize> = rest
        .iter()
        .map(|piece| match (piece.changes.len(), piece.sent.len(), &piece.listing, piece.pages.len()) {
            // The contacts, after the mail (CS10).
            (0, 0, None, 0) if piece.contacts_sent.is_some() || !piece.contacts.is_empty() || !piece.contact_listed.is_empty() => 4,
            // The calendars, after the contacts (#1072).
            (0, 0, None, 0) if piece.calendar_list.is_some() || !piece.calendar_events.is_empty() => 5,
            (1.., 0, None, 0) => 0,
            (0, 1, None, 0) => 1,
            (0, 0, Some(_), 0) => 2,
            (0, 0, None, 1) => 3,
            _ => panic!("a piece that is not one thing: {piece:?}"),
        })
        .collect();
    assert!(kinds.is_sorted(), "the changes, the Outbox, the list, the windows, the contacts, the calendars: {kinds:?}");
    assert!(!(last.whole && (last.stopped || last.auth_refused || last.busy_for.is_some() || !last.errors.is_empty())), "{last:?}");
}

pub(super) fn last(pieces: &[JmapMailResult]) -> &JmapMailResult {
    pieces.last().expect("a run ends with a piece")
}

pub(super) fn changes_of(pieces: &[JmapMailResult]) -> Vec<JmapChangeDone> {
    pieces.iter().flat_map(|piece| piece.changes.iter().cloned()).collect()
}

pub(super) fn sent_of(pieces: &[JmapMailResult]) -> Vec<SendDone> {
    pieces.iter().flat_map(|piece| piece.sent.iter().cloned()).collect()
}

fn mail(subject: &str) -> Vec<u8> {
    format!("From: Zoe Park <zoe@example.org>\r\nTo: Ada <{ME}>\r\nSubject: {subject}\r\nMessage-ID: <{subject}@example.org>\r\n\r\nHello.\r\n")
        .into_bytes()
}

struct Ids {
    inbox: String,
    sent: String,
    projects: String,
}

/// A stand-in with an Inbox, a Sent and a folder, and no mail.
fn world() -> (StandIn, Ids) {
    let stand_in = StandIn::new();
    let ids = stand_in.with(|d| Ids {
        inbox: d.mailbox("Inbox", None, Some("inbox")),
        sent: d.mailbox("Sent", None, Some("sent")),
        projects: d.mailbox("Projects", None, None),
    });
    (stand_in, ids)
}

fn deliver(stand_in: &StandIn, mailbox: &str, subject: &str, keywords: &[&str]) -> String {
    stand_in.with(|d| d.deliver(mailbox, &mail(subject), keywords, "2026-10-15T06:00:00Z"))
}

fn marks(id: &str, read: Option<bool>, flagged: Option<bool>, answered: Option<bool>, forwarded: Option<bool>) -> JmapChange {
    JmapChange::Keywords { message: 11, id: id.into(), read, flagged, answered, forwarded }
}

fn moved(id: &str, from: &str, to: &str) -> JmapChange {
    JmapChange::Move { message: 12, id: id.into(), from: from.into(), to: to.into() }
}

fn destroyed(id: &str) -> JmapChange {
    JmapChange::Destroy { id: id.into() }
}

fn done() -> JmapOutcome {
    JmapOutcome::Done { id: String::new() }
}

/// A run over the stand-in that takes `changes` up.
fn change(stand_in: &StandIn, changes: Vec<JmapChange>) -> Vec<JmapMailResult> {
    run_stand_in(stand_in, &JmapMailRequest { changes, ..asks(SESSION) })
}

/// A run over a scripted server that takes `changes` up.
fn change_fake(fake: &Fake, changes: Vec<JmapChange>) -> Vec<JmapMailResult> {
    run_fake(fake, &JmapMailRequest { changes, ..asks(FAKE_SESSION) })
}

/// A server that says of every email an `Email/set` names that it was updated or destroyed.
fn agreeing() -> Fake {
    server(|name, args| {
        (name == "Email/set").then(|| {
            let updated: Map<String, Value> = args["update"].as_object().into_iter().flatten().map(|(id, _)| (id.clone(), Value::Null)).collect();
            Answer::Is(json!({"accountId": "A1", "updated": updated, "destroyed": args["destroy"].clone()}))
        })
    })
}

#[test]
fn each_kind_of_change_is_done_before_the_mailboxes_are_read_and_what_is_read_shows_it() {
    let (stand_in, ids) = world();
    let first = deliver(&stand_in, &ids.inbox, "first", &["$flagged", "$custom"]);
    let second = deliver(&stand_in, &ids.inbox, "second", &["$seen"]);
    let third = deliver(&stand_in, &ids.inbox, "third", &[]);
    let changes = vec![marks(&first, Some(true), Some(false), Some(true), Some(true)), moved(&second, &ids.inbox, &ids.projects), destroyed(&third)];
    let pieces = change(&stand_in, changes.clone());

    // One piece with what became of the three, before the list and the windows.
    assert_eq!(pieces[0].changes, changes.iter().map(|change| JmapChangeDone { change: change.clone(), outcome: done() }).collect::<Vec<_>>());
    assert!(pieces[0].listing.is_none() && pieces[1].listing.is_some());
    assert_eq!(changes_of(&pieces).len(), 3);
    let end = last(&pieces);
    assert!(end.whole && end.errors.is_empty(), "{end:?}");

    // The server has it: only the marks named were touched, the move moved, the deleted is gone.
    stand_in.with(|d| {
        let keywords: Vec<&str> = d.email(&first).unwrap().keywords.iter().map(String::as_str).collect();
        assert_eq!(keywords, ["$answered", "$custom", "$forwarded", "$seen"]);
        assert_eq!(d.email(&second).unwrap().mailboxes.iter().collect::<Vec<_>>(), [&ids.projects]);
        assert!(d.email(&second).unwrap().keywords.contains("$seen"), "a move leaves the marks alone");
        assert!(d.email(&third).is_none());
    });
    // One `Email/set` for all three, and it came before anything was read.
    assert_eq!(stand_in.calls().iter().filter(|call| *call == "Email/set").count(), 1);
    assert_eq!(stand_in.calls()[..2], ["Email/set", "Mailbox/get"]);
    // What was read afterwards shows the result.
    let page = |mailbox: &str| pieces.iter().flat_map(|p| p.pages.iter()).find(|page| page.folder == mailbox).unwrap();
    let inbox = page(&ids.inbox);
    assert_eq!(inbox.messages.iter().map(|m| m.server.id.as_str()).collect::<Vec<_>>(), [first.as_str()]);
    assert!(inbox.messages[0].server.read == Some(true) && inbox.messages[0].server.answered && inbox.messages[0].server.forwarded);
    assert_eq!(page(&ids.projects).messages.iter().map(|m| m.server.id.as_str()).collect::<Vec<_>>(), [second.as_str()]);
    let listing = pieces[1].listing.as_ref().unwrap();
    assert_eq!(listing.folders.iter().map(|f| (f.total, f.unread)).collect::<Vec<_>>(), [(1, 0), (0, 0), (1, 0)], "the counts are the ones after");
    assert!(ids.sent != ids.inbox);
}

#[test]
fn the_patches_touch_the_named_keywords_and_mailboxes_and_nothing_else() {
    let fake = agreeing();
    let changes = vec![
        marks("E1", Some(true), Some(false), None, None),
        marks("E2", None, None, Some(false), Some(true)),
        marks("E3", Some(false), None, None, None),
        moved("E4", "M1", "M9"),
        destroyed("E5"),
        destroyed("E6"),
    ];
    let pieces = change_fake(&fake, changes.clone());
    assert_eq!(changes_of(&pieces).iter().map(|done| done.outcome.clone()).collect::<Vec<_>>(), vec![done(); 6]);
    // The whole of the call: the account, the patches, the ids to destroy.
    assert_eq!(
        fake.args_of("Email/set"),
        [json!({
            "accountId": "A1",
            "update": {
                "E1": {"keywords/$seen": true, "keywords/$flagged": null},
                "E2": {"keywords/$answered": null, "keywords/$forwarded": true},
                "E3": {"keywords/$seen": null},
                "E4": {"mailboxIds/M1": null, "mailboxIds/M9": true},
            },
            "destroy": ["E5", "E6"],
        })]
    );
    // It is a request of its own, the first of the run, and names mail's capability and no other.
    let sent = fake.sent.borrow();
    let first: Value = serde_json::from_slice(sent[1].body()).unwrap();
    assert_eq!(first["using"], json!([CORE, MAIL]));
    assert_eq!(first["methodCalls"].as_array().unwrap().len(), 1);
    assert_eq!(fake.posts()[0], ["Email/set"]);
    // A call with nothing to update has no `update`, and one with nothing to destroy no `destroy`.
    let only = set_arguments("A1", &[(&destroyed("E5"), "E5".to_string())]);
    assert_eq!(Value::Object(only), json!({"accountId": "A1", "destroy": ["E5"]}));
    let only = set_arguments("A1", &[(&marks("E1", Some(true), None, None, None), "E1".to_string())]);
    assert_eq!(Value::Object(only), json!({"accountId": "A1", "update": {"E1": {"keywords/$seen": true}}}));
}
