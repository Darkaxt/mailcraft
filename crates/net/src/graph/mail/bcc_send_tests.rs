// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An Encrypted message to Bcc recipients sent through Microsoft Graph (#30 part 7), against the
//! strict stand-in: each Bcc recipient gets a copy of their own and the server files exactly one
//! copy in Sent Items, a send that stops half way is never reported as sent and remembers who had
//! theirs, and the drafts Bcc copies leave behind are taken away for good only when they are still
//! drafts in Drafts that carry our marker. Nothing here leaves this machine; every name is invented.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use mailcraft_model::digital_signature::SignatureFormat;
use mailcraft_model::encrypting::{BlindCopy, EncryptTo, Encryption};
use mailcraft_model::sync::{GraphMailRequest, GraphMailResult, SendOutcome, SendUp};
use mailcraft_model::{Address, Message, Original};

use super::whole_run;
use crate::graph::pace::{Gate, Retry};
use crate::graph::standin::{StandIn, TOKEN};

const QUICK: Retry = Retry { tries: 2, first_wait: Duration::from_millis(5), longest_wait: Duration::from_millis(20) };
const NOW: i64 = 1_790_000_000;

fn run(server: &StandIn, request: GraphMailRequest) -> GraphMailResult {
    let request = GraphMailRequest { account: 3, email: "owner@example.org".into(), ..request };
    let pieces = whole_run(&server.url(), TOKEN, &request, Arc::new(Gate::new()), QUICK, &AtomicBool::new(false));
    let mut all = pieces.into_iter().fold(GraphMailResult::default(), |mut all, piece| {
        all.absorb(piece);
        all
    });
    // (When a look set out is the clock's: the tests below compare the rest.)
    for c in &mut all.cleared {
        c.started = 0;
    }
    all
}

fn body(tag: u8) -> Original {
    Original::new(mailcraft_mime::smime_enveloped(&[0x30, 0x03, 0x02, 0x01, tag]).unwrap()).unwrap()
}

fn people(all: &[&str]) -> Vec<Address> {
    all.iter().map(|a| Address::new("", *a)).collect()
}

/// An Encrypted message as the host hands it to a run (stand-in bodies: the server reads no encryption).
fn encrypted(to: &[&str], bcc: &[&str], sent: &[&str]) -> Box<Message> {
    Box::new(Message {
        id: 5,
        subject: "Rota".into(),
        from: Address::new("Owner", "owner@example.org"),
        to: people(to),
        bcc: people(bcc),
        date: NOW,
        message_id: "rota.1@example.org".into(),
        encrypt: Some(true),
        encrypt_with: Some(Encryption {
            format: SignatureFormat::Smime,
            recipients: vec![EncryptTo { address: "zoe@example.org".into(), fingerprint: "AB".into(), key: Arc::new(vec![1]), own: false }],
            own_address: "owner@example.org".into(),
        }),
        original: Some(body(0xAA)),
        blind_copies: bcc
            .iter()
            .filter(|a| !sent.contains(a))
            .enumerate()
            .map(|(at, a)| BlindCopy { address: (*a).to_string(), original: body(0xB0 + u8::try_from(at).unwrap_or(0)) })
            .collect(),
        blind_sent: sent.iter().map(|a| (*a).to_string()).collect(),
        ..Message::default()
    })
}

fn send(message: Box<Message>) -> GraphMailRequest {
    GraphMailRequest {
        sends: vec![SendUp { message: 5, draft: None, mime: Some(message), discard: String::new(), ..Default::default() }],
        ..Default::default()
    }
}

fn in_sent_items(server: &StandIn) -> usize {
    let state = server.state();
    let sent = state.well_known("sentitems");
    state.mailbox.messages.values().filter(|m| m.folder == sent).count()
}

#[test]
fn an_encrypted_message_that_asks_for_a_delivery_receipt_still_sends_each_bcc_recipient_their_own() {
    let server = StandIn::start().unwrap();
    let mut message = encrypted(&["zoe@example.org"], &["erin@example.org", "finn@example.org"], &[]);
    message.delivery_receipt = true;
    let all = run(&server, send(message));
    assert!(matches!(all.sent.as_slice(), [d] if d.outcome == SendOutcome::Sent), "{:?} {:?}", all.sent, all.errors);
    assert_eq!(all.sent[0].blind_sent, ["erin@example.org", "finn@example.org"]);
    assert_eq!(server.state().sent.len(), 3, "a message for each of the two and the one for the rest");
    assert_eq!(in_sent_items(&server), 1, "one copy in Sent Items, not one a recipient");
    let state = server.state();
    let sent_items = state.well_known("sentitems");
    let copy = state.mailbox.messages.values().find(|m| m.folder == sent_items).expect("filed");
    assert!(copy.delivery_receipt, "the filed copy asks for the receipt");
    assert!(copy.bcc.is_empty(), "the filed copy names no Bcc recipient: {:?}", copy.bcc);
    let went = |who: &str| state.sent.iter().any(|s| s.to.len() == 1 && s.to[0] == who);
    assert!(went("erin@example.org") && went("finn@example.org") && went("zoe@example.org"), "{:?}", state.sent);
}

#[test]
fn a_main_message_that_is_throttled_after_the_bcc_copies_is_not_sent_and_remembers_them() {
    let server = StandIn::start().unwrap();
    for _ in 0..8 {
        server.state().fail_next.push(("POST /v1.0/me/sendMail".into(), 429, "TooManyRequests".into()));
    }
    let all = run(&server, send(encrypted(&["zoe@example.org"], &["erin@example.org"], &[])));
    assert!(!all.sent.iter().any(|d| d.outcome == SendOutcome::Sent), "{:?}", all.sent);
    let went: Vec<&String> = all.sent.iter().flat_map(|d| &d.blind_sent).collect();
    assert_eq!(went, ["erin@example.org"], "{:?} {:?}", all.sent, all.errors);
}

fn drafts_in_drafts(server: &StandIn) -> usize {
    let state = server.state();
    let drafts = state.well_known("drafts");
    state.mailbox.messages.values().filter(|m| m.folder == drafts && m.draft).count()
}

#[test]
fn a_copy_whose_send_is_throttled_leaves_no_draft_behind_after_a_retry_and_is_sent_once() {
    let server = StandIn::start().unwrap();
    for _ in 0..8 {
        server.state().fail_next.push(("POST /v1.0/me/messages/*/send".into(), 429, "TooManyRequests".into()));
    }
    let all = run(&server, send(encrypted(&["zoe@example.org"], &["erin@example.org"], &[])));
    assert!(!all.sent.iter().any(|d| d.outcome == SendOutcome::Sent), "{:?}", all.sent);
    // (The mailbox is told to wait, so the delete of that draft waits too and may not come in this run:
    // the next try finds it by its Message-ID and takes it away, whatever this one managed.)
    assert!(drafts_in_drafts(&server) <= 1, "{:?}", all.errors);
    server.state().fail_next.clear();
    let all = run(&server, send(encrypted(&["zoe@example.org"], &["erin@example.org"], &[])));
    assert!(matches!(all.sent.as_slice(), [d] if d.outcome == SendOutcome::Sent), "{:?} {:?}", all.sent, all.errors);
    assert_eq!(drafts_in_drafts(&server), 0);
    assert_eq!(in_sent_items(&server), 1);
}

#[test]
fn a_draft_left_by_a_lost_answer_is_found_by_its_message_id_and_taken_away_by_the_next_try() {
    let server = StandIn::start().unwrap();
    server.state().lose_next.push("POST /v1.0/me/messages".into());
    let all = run(&server, send(encrypted(&["zoe@example.org"], &["erin@example.org"], &[])));
    assert!(!all.sent.iter().any(|d| d.outcome == SendOutcome::Sent), "{:?}", all.sent);
    assert_eq!(drafts_in_drafts(&server), 1, "made, and nobody knows it");
    let all = run(&server, send(encrypted(&["zoe@example.org"], &["erin@example.org"], &[])));
    assert!(matches!(all.sent.as_slice(), [d] if d.outcome == SendOutcome::Sent), "{:?} {:?}", all.sent, all.errors);
    assert_eq!(drafts_in_drafts(&server), 0);
    assert_eq!(server.state().sent.len(), 2, "theirs and the message itself, each once");
}

#[test]
fn a_bcc_recipient_with_no_encrypted_message_of_their_own_holds_the_send() {
    // (#2222: finn is on the Bcc line and has no copy made: the send is held, never sent to the
    // rest with finn silently left out.)
    let server = StandIn::start().unwrap();
    let mut message = encrypted(&["zoe@example.org"], &["erin@example.org", "finn@example.org"], &[]);
    message.blind_copies.retain(|c| c.address == "erin@example.org");
    let all = run(&server, send(message));
    assert!(matches!(all.sent.as_slice(), [d] if matches!(d.outcome, SendOutcome::Held { lost: false, .. })), "{:?} {:?}", all.sent, all.errors);
    assert!(server.state().sent.is_empty(), "nothing went");
}
