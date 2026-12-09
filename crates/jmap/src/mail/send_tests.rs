// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Outbox going out: what is asked of the server for a message and in which order, what its answers are
//! taken for, what is never asked twice, and what a hostile answer makes of it. Over the stand-in and over
//! scripted servers; every message and address is invented, and nothing leaves the process.

use mailcraft_model::sync::{SendDone, SendOutcome, SendUp};
use mailcraft_model::{Address, Body, Message};
use proptest::prelude::*;
use serde_json::json;

use super::changes_tests::{
    Answer, FAKE_SESSION, Fake, ME, Reply, api_reply, asks, is_upload, json_reply, last, reading, run_fake, sent_of, session_reply,
};
use super::*;
use crate::standin::StandIn;
use crate::{CAPABILITY_CORE as CORE, CAPABILITY_MAIL as MAIL, CAPABILITY_SUBMISSION as SUBMISSION, HttpRequest, Method};

/// Wednesday 2026-10-14 16:00 UTC.
const THEN: i64 = 1_791_993_600;

fn people(list: &[&str]) -> Vec<Address> {
    list.iter().map(|email| Address { name: String::new(), email: email.to_string() }).collect()
}

/// A message of the account's, as the composer leaves one in the Outbox.
fn message(to: &[&str], cc: &[&str], bcc: &[&str]) -> Message {
    Message {
        id: 41,
        from: Address::new("Ada", ME),
        to: people(to),
        cc: people(cc),
        bcc: people(bcc),
        subject: "Lunch".into(),
        message_id: "lunch-1@example.org".into(),
        date: THEN,
        body: Body { text: "Shall we?".into(), html: None },
        ..Default::default()
    }
}

fn outbox(id: u64, message: Message) -> SendUp {
    SendUp { message: id, draft: None, mime: Some(Box::new(message)), discard: String::new() }
}

fn lost() -> SendOutcome {
    SendOutcome::Held { lost: true, why: String::new() }
}

fn is(message: u64, outcome: SendOutcome) -> SendDone {
    SendDone { message, outcome, draft: None, draft_left: String::new(), blind_sent: Vec::new() }
}

/// What a server that sends answers to the calls of a send (and to the others as [`reading`] does).
fn sending(name: &str, args: &Value) -> Answer {
    match name {
        "Identity/get" => Answer::Is(json!({"accountId": "A1", "state": "1", "notFound": [], "list": [{"id": "I1", "email": ME}]})),
        "Email/import" => Answer::Is(json!({"accountId": "A1", "created": {"m": {"id": "E50", "blobId": "B7", "threadId": "T1", "size": 1}}})),
        "EmailSubmission/set" => Answer::Is(json!({"accountId": "A1", "created": {"s": {"id": "S1", "undoStatus": "final"}}})),
        "Email/set" => Answer::Is(json!({"accountId": "A1", "destroyed": args["destroy"].clone()})),
        _ => reading(name, args),
    }
}

fn uploaded() -> Reply {
    json_reply(201, &json!({"accountId": "A1", "blobId": "B7", "type": "message/rfc822", "size": 1}))
}

/// A scripted server that sends: the session, an upload taken, and each call answered by `f`, or as
/// [`sending`] answers it when `f` has nothing to say.
fn sender(f: impl Fn(&str, &Value) -> Option<Answer> + 'static) -> Fake {
    sender_but(move |req, _| {
        (!is_upload(req) && req.method() == Method::Post).then(|| api_reply(req, |name, args| f(name, args).unwrap_or_else(|| sending(name, args))))
    })
}

/// A scripted server that sends, but for the requests `f` answers itself (given the request and how many
/// came before it: the session is the first, then the identities, the roles, the upload and the submission).
fn sender_but(f: impl Fn(&HttpRequest, usize) -> Option<Reply> + 'static) -> Fake {
    Fake::new(move |req, n| {
        if let Some(reply) = f(req, n) {
            return reply;
        }
        match req.method() {
            Method::Get => session_reply(json!({"maxCallsInRequest": 16}), true),
            _ if is_upload(req) => uploaded(),
            _ => api_reply(req, sending),
        }
    })
}

fn send_fake(fake: &Fake, sends: Vec<SendUp>) -> Vec<JmapMailResult> {
    run_fake(fake, &JmapMailRequest { sends, ..asks(FAKE_SESSION) })
}

/// The paths of the uploads the stand-in was sent.
fn uploads(stand_in: &StandIn) -> usize {
    stand_in.seen().iter().filter(|seen| seen.path.starts_with("/jmap/upload/")).count()
}

#[test]
fn a_message_is_uploaded_imported_into_sent_and_submitted_with_its_envelope_in_one_request() {
    let fake = sender(|_, _| None);
    let mail =
        message(&["bob@example.org", "carol@example.org"], &["carol@example.org", "dan@example.org"], &["erin@example.org", "bob@EXAMPLE.org", " "]);
    let pieces = send_fake(&fake, vec![outbox(41, mail)]);
    assert_eq!(sent_of(&pieces), [is(41, SendOutcome::Sent)]);
    let end = last(&pieces);
    assert!(end.whole && end.errors.is_empty(), "{end:?}");

    // In order: the identities, the roles, the upload, one request that imports and submits; then the reading.
    let posts = fake.posts();
    assert_eq!(
        posts[..5],
        [vec!["Identity/get"], vec!["Mailbox/get"], vec!["upload"], vec!["Email/import", "EmailSubmission/set"], vec!["Mailbox/get"]]
    );
    assert_eq!(fake.args_of("Identity/get"), [json!({"accountId": "A1", "properties": ["id", "email"]})]);
    assert_eq!(fake.args_of("Mailbox/get")[0], json!({"accountId": "A1", "properties": ["id", "role"]}));

    // The upload: a POST of the message to the session's upload address, as a message.
    let uploads = fake.uploads();
    assert_eq!(uploads.len(), 1);
    let upload = &uploads[0];
    assert_eq!((upload.method(), upload.url()), (Method::Post, "https://jmap.example.org/jmap/upload/A1/"));
    let fields: Vec<(&str, &str)> = upload.fields().collect();
    assert!(fields.contains(&("Content-Type", "message/rfc822")) && fields.iter().any(|(name, _)| *name == "Authorization"));
    let text = String::from_utf8_lossy(upload.body()).to_string();
    let read = mailcraft_mime_model::parse(upload.body());
    assert_eq!(
        (read.subject.as_str(), read.from.email.as_str(), read.to.len(), read.cc.len(), read.body.text.trim()),
        ("Lunch", ME, 2, 2, "Shall we?")
    );
    // Who is in Bcc is in the envelope only.
    assert!(read.bcc.is_empty() && !text.contains("erin@example.org") && !text.to_ascii_lowercase().contains("bcc"), "{text}");

    // The import: the blob the upload made, into the mailbox whose role is `sent`, read and a draft still.
    assert_eq!(
        fake.args_of("Email/import"),
        [json!({"accountId": "A1", "emails": {"m": {"blobId": "B7", "mailboxIds": {"M2": true}, "keywords": {"$seen": true, "$draft": true}}}})]
    );
    // The submission: the import by its creation id, the identity, and everybody once (To, Cc, Bcc).
    let rcpt = |email: &str| json!({"email": email, "parameters": null});
    assert_eq!(
        fake.args_of("EmailSubmission/set"),
        [json!({
            "accountId": "A1",
            "create": {"s": {
                "emailId": "#m",
                "identityId": "I1",
                "envelope": {
                    "mailFrom": {"email": ME, "parameters": null},
                    "rcptTo": [rcpt("bob@example.org"), rcpt("carol@example.org"), rcpt("dan@example.org"), rcpt("erin@example.org")],
                },
            }},
            "onSuccessUpdateEmail": {"#s": {"keywords/$draft": null}},
        })]
    );
    let sent = fake.sent.borrow();
    let request: Value = serde_json::from_slice(sent[4].body()).unwrap();
    assert_eq!(request["using"], json!([CORE, MAIL, SUBMISSION]));
    let identities: Value = serde_json::from_slice(sent[1].body()).unwrap();
    assert_eq!(identities["using"], json!([CORE, MAIL, SUBMISSION]));
}

thread_local! {}
