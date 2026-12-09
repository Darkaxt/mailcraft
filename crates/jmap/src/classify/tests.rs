// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::address::Address;
use crate::credentials::Credentials;
use crate::http::{HttpRequest, Method, RequestKind};

fn request(kind: RequestKind) -> HttpRequest {
    let credentials = Credentials::bearer("token-abcdef").unwrap();
    let address = Address::parse("https://jmap.example.com/api/").unwrap();
    HttpRequest::new(Method::Post, address, kind, credentials.authorization())
}

fn judge(response: HttpResponse) -> Result<(), Error> {
    let mut redactor = Redactor::new();
    redactor.add("token-abcdef");
    judge_response(&request(RequestKind::Api), &response, &redactor)
}

fn problem(status: u16, body: &str) -> HttpResponse {
    HttpResponse::new(status, body.as_bytes().to_vec()).with_field("Content-Type", "application/problem+json")
}

// RFC 9110 §15.5.2 and §15.5.4, RFC 9457 §3.1.2: 401, and 403 when the problem says so.
#[test]
fn credentials_refused() {
    assert_eq!(judge(HttpResponse::new(401, Vec::new())), Err(Error::CredentialsRefused));
    assert_eq!(judge(problem(403, r#"{"status":401,"title":"Unauthorized"}"#)), Err(Error::CredentialsRefused));
    assert_eq!(judge(problem(403, r#"{"type":"https://example.com/probs/invalid_token"}"#)), Err(Error::CredentialsRefused));
    assert!(matches!(judge(problem(403, r#"{"status":403,"detail":"no access to this account"}"#)), Err(Error::Forbidden { detail: Some(_) })));
    assert!(matches!(judge(HttpResponse::new(403, Vec::new())), Err(Error::Forbidden { detail: None })));
}

// Requirement 3.5: a server-chosen identifier that echoes a secret is not shown.
#[test]
fn identifiers_echoing_secrets_are_dropped() {
    let mut redactor = Redactor::new();
    redactor.add("hunter22");
    let judge = |body: &str| judge_response(&request(RequestKind::Api), &problem(400, body), &redactor);
    assert_eq!(
        judge(r#"{"type":"urn:ietf:params:jmap:error:hunter22"}"#),
        Err(Error::Refused { problem: Some(RequestProblem::Other(String::new())), detail: None })
    );
    assert_eq!(judge(r#"{"type":"urn:ietf:params:jmap:error:limit","limit":"xhunter22"}"#), Err(Error::TooLarge { limit: None }));
}
