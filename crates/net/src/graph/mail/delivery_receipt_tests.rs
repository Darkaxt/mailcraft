// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A message sent straight away, never saved as a draft, that asks for a delivery receipt.
//! `sendMail` takes MIME, and the request is not a header, so the send makes a draft from that
//! MIME, sets the flag, and sends the draft. Nothing here leaves this machine.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use mailcraft_model::sync::{GraphMailRequest, GraphMailResult, SendOutcome, SendUp};
use mailcraft_model::{Address, Body, Message};
use serde_json::json;

use super::whole_run;
use crate::graph::pace::{Gate, Retry};
use crate::graph::standin::{StandIn, TOKEN};

const QUICK: Retry = Retry { tries: 4, first_wait: Duration::from_millis(5), longest_wait: Duration::from_secs(60) };

fn run(server: &StandIn, sends: Vec<SendUp>) -> GraphMailResult {
    let request = GraphMailRequest { account: 3, email: "owner@example.org".into(), sends, ..Default::default() };
    let pieces = whole_run(&server.url(), TOKEN, &request, Arc::new(Gate::new()), QUICK, &AtomicBool::new(false));
    pieces.into_iter().fold(GraphMailResult::default(), |mut all, piece| {
        all.absorb(piece);
        all
    })
}

fn going(delivery_receipt: bool) -> Message {
    Message {
        to: vec![Address::new("Kit", "kit@example.org")],
        subject: "On its way".into(),
        body: Body { text: "Hello.".into(), html: None },
        in_reply_to: "orig@example.org".into(),
        message_id: "mine@example.org".into(),
        date: 1_790_000_000,
        delivery_receipt,
        ..Default::default()
    }
}

#[test]
fn a_message_never_saved_as_a_draft_is_sent_with_the_delivery_receipt_set() {
    let server = StandIn::start().unwrap();
    let all = run(&server, vec![SendUp { message: 9, draft: None, mime: Some(Box::new(going(true))), discard: String::new(), ..Default::default() }]);
    assert!(all.errors.is_empty(), "{:?}", all.errors);
    assert!(matches!(all.sent.as_slice(), [done] if done.message == 9 && done.outcome == SendOutcome::Sent), "{:?}", all.sent);
    let sent_items = server.state().well_known("sentitems");
    let state = server.state();
    assert_eq!(state.sent.len(), 1, "made once and sent once");
    assert_eq!(state.sent[0].how, "send");
    assert!(state.sent[0].in_reply_to.contains("orig@example.org"), "{}", state.sent[0].in_reply_to);
    let copy = state.mailbox.messages.values().find(|m| m.folder == sent_items).expect("filed in Sent Items");
    assert!(copy.delivery_receipt, "the flag went with the draft that was sent");
    assert!(!copy.draft);
}

#[test]
fn a_refused_receipt_draft_keeps_its_mime_out_of_the_error() {
    let message = going(true);
    let body = crate::graph::mime_body(&message).unwrap();
    let echoed = body.get(..16).unwrap();
    assert!(echoed.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    let refusal = json!({"error": {"code": echoed}}).to_string();
    let server = crate::fake::FakeHttp::start(move |_, request| {
        if request.starts_with("POST /v1.0/me/messages ") {
            crate::fake::json_answer("401 Unauthorized", &refusal)
        } else {
            crate::fake::json_answer("200 OK", r#"{"value":[]}"#)
        }
    });
    let graph = crate::graph::Graph::at(&server.url(""), TOKEN).unwrap();
    let error = super::send_with_receipt(&graph, 9, &message, &body, "", &mut Default::default()).unwrap_err();
    let request = server.request(server.asked() - 1);
    assert!(request.starts_with("POST /v1.0/me/messages "), "{request}");
    assert_eq!(request.split_once("\r\n\r\n").unwrap().1, body);
    assert!(error.is_refused_sign_in(), "{error:?}");
    assert!(!error.to_string().contains(echoed), "{error}");
}

/// A draft left from an earlier attempt, found by the same marker the send writes.
fn leave_draft(server: &StandIn, subject: &str, marker: &str) {
    let body = json!({
        "subject": subject,
        "body": {"contentType": "text", "content": "the earlier copy"},
        "toRecipients": [{"emailAddress": {"name": "Kit", "address": "kit@example.org"}}],
        "singleValueExtendedProperties": [{"id": super::up::MARKER, "value": marker}],
    })
    .to_string();
    let mut stream = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    let head = format!(
        "POST /v1.0/me/messages HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {TOKEN}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body.as_bytes()).unwrap();
    let mut all = String::new();
    stream.read_to_string(&mut all).unwrap();
    assert!(all.starts_with("HTTP/1.1 201"), "{all}");
}

#[test]
fn a_corrected_message_replaces_the_draft_an_earlier_attempt_left() {
    let server = StandIn::start().unwrap();
    leave_draft(&server, "Earlier copy", &super::send::receipt_marker("mine@example.org", 9));
    let mut message = going(true);
    message.subject = "Corrected".into();
    let all = run(&server, vec![SendUp { message: 9, draft: None, mime: Some(Box::new(message)), discard: String::new(), ..Default::default() }]);
    assert!(all.errors.is_empty(), "{:?}", all.errors);
    assert!(matches!(all.sent.as_slice(), [done] if done.message == 9 && done.outcome == SendOutcome::Sent), "{:?}", all.sent);
    let state = server.state();
    assert_eq!(state.sent.len(), 1, "the earlier draft is removed, not sent");
    assert_eq!(state.sent[0].subject, "Corrected");
    assert_eq!(state.sent[0].how, "send");
    assert!(state.mailbox.messages.values().all(|m| m.subject != "Earlier copy"));
    let sent_items = state.well_known("sentitems");
    let copy = state.mailbox.messages.values().find(|m| m.folder == sent_items).expect("filed in Sent Items");
    assert_eq!(copy.subject, "Corrected");
    assert!(copy.delivery_receipt);
}

fn drafts_left(server: &StandIn) -> usize {
    let drafts = server.state().well_known("drafts");
    server.state().mailbox.messages.values().filter(|m| m.folder == drafts).count()
}

#[test]
fn a_create_whose_answer_was_lost_is_not_said_to_have_been_sent() {
    let server = StandIn::start().unwrap();
    server.state().lose_next.push("POST /v1.0/me/messages".into());
    let all = run(&server, vec![SendUp { message: 9, draft: None, mime: Some(Box::new(going(true))), discard: String::new(), ..Default::default() }]);
    assert!(
        matches!(all.sent.as_slice(), [done] if matches!(done.outcome, SendOutcome::Held { lost: false, ref why } if why.contains("didn't answer"))),
        "{:?} {:?}",
        all.sent,
        all.errors
    );
    assert!(server.state().sent.is_empty(), "no send was asked");
    assert_eq!(drafts_left(&server), 1, "made, and the answer never came back");
    let all = run(&server, vec![SendUp { message: 9, draft: None, mime: Some(Box::new(going(true))), discard: String::new(), ..Default::default() }]);
    assert!(matches!(all.sent.as_slice(), [done] if done.outcome == SendOutcome::Sent), "{:?} {:?}", all.sent, all.errors);
    assert_eq!(drafts_left(&server), 0);
    assert_eq!(server.state().sent.len(), 1, "the leftover draft is removed, not sent as well");
}

#[test]
fn a_receipt_the_server_refuses_for_good_is_held() {
    let server = StandIn::start().unwrap();
    server.state().fail_next.push(("PATCH".into(), 422, "ErrorInvalidRequest".into()));
    let all = run(&server, vec![SendUp { message: 9, draft: None, mime: Some(Box::new(going(true))), discard: String::new(), ..Default::default() }]);
    assert!(
        matches!(all.sent.as_slice(), [done] if done.message == 9 && matches!(done.outcome, SendOutcome::Held { lost: false, .. })),
        "{:?}",
        all.sent
    );
    assert!(server.state().sent.is_empty());
    assert_eq!(drafts_left(&server), 0, "the draft that never got the flag is removed");
    server.state().fail_next.push(("PATCH".into(), 422, "ErrorInvalidRequest".into()));
    let mut message = going(true);
    message.id = 9;
    let err = crate::graph::send_recording_at(&server.url(), TOKEN, &message, &Default::default(), &mut Vec::new()).unwrap_err();
    assert!(matches!(err, crate::NetError::Config(_)), "a refusal is held with its reason: {err:?}");
    assert!(!crate::graph::send_unsure(&err), "{err:?}");
    assert!(server.state().sent.is_empty());
}

#[test]
fn a_receipt_the_server_does_not_set_is_not_taken_for_sent() {
    let server = StandIn::start().unwrap();
    server.state().fail_next.push(("PATCH".into(), 500, "ServiceUnavailable".into()));
    let mut message = going(true);
    message.id = 9;
    let err = crate::graph::send_recording_at(&server.url(), TOKEN, &message, &Default::default(), &mut Vec::new()).unwrap_err();
    assert!(!crate::graph::send_unsure(&err), "nothing was sent: {err:?}");
    assert!(server.state().sent.is_empty());
}

#[test]
fn a_message_that_asks_for_none_still_goes_with_send_mail() {
    let server = StandIn::start().unwrap();
    let all =
        run(&server, vec![SendUp { message: 4, draft: None, mime: Some(Box::new(going(false))), discard: String::new(), ..Default::default() }]);
    assert!(matches!(all.sent.as_slice(), [done] if done.outcome == SendOutcome::Sent), "{:?} {:?}", all.sent, all.errors);
    assert_eq!(server.state().sent[0].how, "sendMail");
}
