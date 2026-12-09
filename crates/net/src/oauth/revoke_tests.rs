// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Revoking a Google refresh token (RFC 7009) against a fake local endpoint. The token is
//! invented; no Google account or server is contacted.

use super::*;
use crate::fake::{FakeHttp, json_answer};

const TOKEN: &str = "fake-refresh-token-for-revoke/test+1";

fn revoke_at(endpoint: &str, token: &str) -> Result<(), NetError> {
    google::revoke_within(endpoint, token, TOKEN_TIMEOUT)
}

fn answering(status: &str, body: &str) -> FakeHttp {
    FakeHttp::answering(json_answer(status, body))
}

#[test]
fn revoke_posts_only_the_token_as_a_form_and_succeeds_on_200() {
    let server = answering("200 OK", "");
    revoke_at(&server.url("/revoke"), TOKEN).unwrap();
    assert_eq!(server.asked(), 1);
    let request = server.request(0);
    assert!(request.starts_with("POST /revoke HTTP/1.1\r\n"), "{request}");
    assert!(request.to_ascii_lowercase().contains("content-type: application/x-www-form-urlencoded"));
    let body = request.split_once("\r\n\r\n").unwrap().1;
    // Only the token: no client secret, no id, no cookies.
    assert_eq!(http::pairs(body), vec![("token".to_string(), TOKEN.to_string())]);
    assert!(!request.to_ascii_lowercase().contains("cookie"));
}

#[test]
fn an_already_invalid_token_counts_as_revoked() {
    let server = answering("400 Bad Request", r#"{"error":"invalid_token","error_description":"Token expired or revoked"}"#);
    revoke_at(&server.url("/revoke"), TOKEN).unwrap();
}

#[test]
fn other_refusals_and_server_errors_are_failures_that_never_repeat_the_token() {
    for (status, body) in [
        ("400 Bad Request", format!(r#"{{"error":"invalid_request","error_description":"bad {TOKEN}"}}"#)),
        ("400 Bad Request", "not json".to_string()),
        ("400 Bad Request", "{}".to_string()),
        ("401 Unauthorized", format!(r#"{{"error":"invalid_token {TOKEN}"}}"#)),
        ("500 Internal Server Error", format!("oops {TOKEN}")),
        ("302 Found", String::new()),
    ] {
        let server = answering(status, &body);
        let error = revoke_at(&server.url("/revoke"), TOKEN).unwrap_err();
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains(TOKEN) && !shown.contains("fake-refresh"), "{status}: {shown}");
    }
}

#[test]
fn an_endpoint_that_is_not_tls_and_not_this_machine_is_refused_unsent() {
    assert!(revoke_at("http://192.0.2.1/revoke", TOKEN).is_err());
    assert!(revoke_at("not an address", TOKEN).is_err());
}

#[test]
fn a_redirect_is_never_followed_with_the_token() {
    let elsewhere = answering("200 OK", "");
    let redirect = format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: {}\r\nContent-Length: 0\r\n\r\n", elsewhere.url("/revoke"));
    let server = FakeHttp::answering(redirect.into_bytes());
    assert!(revoke_at(&server.url("/revoke"), TOKEN).is_err());
    assert_eq!(server.asked(), 1);
    assert_eq!(elsewhere.asked(), 0);
}
