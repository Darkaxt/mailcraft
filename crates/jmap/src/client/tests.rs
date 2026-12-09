// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::address::AddressError;
use crate::session::tests::{EXAMPLE, session_address};
use crate::test_support::{FakeExchange, block_on, made_secret};
use serde_json::json;

fn credentials() -> Credentials {
    Credentials::basic("john@example.com", &made_secret("open-sesame-42")).unwrap()
}

// RFC 8620 §2: the session is fetched with an authenticated GET and parsed.
#[test]
fn fetches_session() {
    let exchange = FakeExchange::new(vec![Ok(HttpResponse::new(200, EXAMPLE.as_bytes().to_vec()).with_field("Content-Type", "application/json"))]);
    let session = block_on(fetch_session(&exchange, &session_address(), &credentials())).unwrap();
    assert_eq!(session.state(), "75128aab4b1b");
    let sent = exchange.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].method(), Method::Get);
    assert_eq!(sent[0].url(), "https://jmap.example.com/.well-known/jmap");
    assert!(sent[0].fields().any(|(name, value)| name == "Authorization" && value == "Basic am9obkBleGFtcGxlLmNvbTpvcGVuLXNlc2FtZS00Mg=="));
}

// Requirement 1.2: credentials are never sent over plain http to a remote host.
#[test]
fn refuses_insecure_session_address() {
    let exchange = FakeExchange::new(Vec::new());
    let address = Address::parse("http://jmap.example.com/").unwrap();
    assert_eq!(block_on(fetch_session(&exchange, &address, &credentials())), Err(Error::Address(AddressError::InsecureTransport)));
    assert!(exchange.sent().is_empty());
}
