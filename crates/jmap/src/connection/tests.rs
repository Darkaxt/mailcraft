// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Connecting over a scripted exchange: the address asked for, the redirects followed and not, the sessions
//! refused, and what a request's answer is held to.

use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;
use crate::test_support::{FakeExchange, block_on, made_secret};
use crate::{HttpResponse, TransportError};

const USER: &str = "ada@example.org";
const PASSWORD: &str = "open-sesame-42";

fn credentials() -> Credentials {
    Credentials::basic(USER, &made_secret(PASSWORD)).unwrap()
}

/// A session of the standard kind, its addresses on its own origin.
fn session() -> Value {
    json!({
        "capabilities": {"urn:ietf:params:jmap:core": {"maxCallsInRequest": 16}, "urn:ietf:params:jmap:mail": {}},
        "accounts": {"A1": {"name": USER, "isPersonal": true, "accountCapabilities": {"urn:ietf:params:jmap:mail": {}}}},
        "primaryAccounts": {"urn:ietf:params:jmap:mail": "A1"},
        "username": USER,
        "apiUrl": "/jmap/api/",
        "downloadUrl": "/jmap/download/{accountId}/{blobId}/{name}?type={type}",
        "uploadUrl": "/jmap/upload/{accountId}/",
        "state": "s1",
    })
}

fn json_answer(status: u16, body: &Value) -> Result<HttpResponse, TransportError> {
    Ok(HttpResponse::new(status, body.to_string().into_bytes()).with_field("Content-Type", "application/json"))
}

fn redirect(status: u16, to: &str) -> Result<HttpResponse, TransportError> {
    Ok(HttpResponse::new(status, Vec::new()).with_field("Location", to))
}

fn connect(answers: Vec<Result<HttpResponse, TransportError>>, typed: &str) -> (Result<Connection<FakeExchange>, Error>, Vec<String>) {
    let exchange = FakeExchange::new(answers);
    let connected = block_on(Connection::connect(exchange, typed, credentials()));
    let sent = match &connected {
        Ok(connection) => connection.http().sent(),
        Err(_) => Vec::new(),
    };
    (connected, sent.iter().map(|request| request.url().to_string()).collect())
}

fn connected(more: Vec<Result<HttpResponse, TransportError>>) -> Connection<FakeExchange> {
    let mut answers = vec![json_answer(200, &session())];
    answers.extend(more);
    connect(answers, "https://jmap.example.org/jmap/session").0.unwrap()
}

#[test]
fn a_bare_host_is_asked_for_its_well_known_session_and_sent_on_within_its_origin() {
    // RFC 8620 §2.2: the well-known address may redirect.
    let (connected, sent) = connect(vec![redirect(307, "/jmap/session"), json_answer(200, &session())], "jmap.example.org");
    let connection = connected.unwrap();
    assert_eq!(sent, ["https://jmap.example.org/.well-known/jmap", "https://jmap.example.org/jmap/session"]);
    assert_eq!(connection.session_address().as_str(), "https://jmap.example.org/jmap/session");
    assert_eq!(connection.client().account_id().as_str(), "A1");
    assert_eq!(connection.client().session().api_address().as_str(), "https://jmap.example.org/jmap/api/");
}

#[test]
fn a_redirect_to_another_origin_is_the_callers_to_follow() {
    let exchange = FakeExchange::new(vec![redirect(301, "https://mail.example.net/jmap/session")]);
    match block_on(Connection::connect(exchange, "jmap.example.org", credentials())) {
        Err(Error::Redirected { target, same_origin: false }) => assert_eq!(target.as_str(), "https://mail.example.net/jmap/session"),
        other => panic!("{other:?}"),
    }
    // Nor is one to plain http, even on the same host.
    let exchange = FakeExchange::new(vec![redirect(302, "http://jmap.example.org/jmap/session")]);
    assert!(matches!(block_on(Connection::connect(exchange, "jmap.example.org", credentials())), Err(Error::RedirectRefused(_))));
}
