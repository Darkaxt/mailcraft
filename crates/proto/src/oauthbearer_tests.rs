// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! SASL OAUTHBEARER (RFC 7628) over IMAP and SMTP, against scripted servers.

use super::*;
use crate::script::Script;
use crate::smtp::Smtp;

const TOKEN: &str = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJhbGljZSJ9.c2ln";

fn decoded(payload: &str) -> String {
    String::from_utf8(STANDARD.decode(payload).unwrap()).unwrap()
}

/// What goes out for alice at mail.example.org:993.
fn message() -> String {
    oauthbearer("alice@example.org", "mail.example.org", 993, TOKEN).unwrap()
}

/// The reasons a server gives, in base64.
fn reasons(json: &str) -> String {
    STANDARD.encode(json)
}

#[test]
fn the_message_is_the_gs2_header_then_host_port_and_token() {
    assert_eq!(decoded(&message()), format!("n,a=alice@example.org,\x01host=mail.example.org\x01port=993\x01auth=Bearer {TOKEN}\x01\x01"));
    // A name with a comma or an equals sign is written as RFC 5801 has it.
    let odd = oauthbearer("a,b=c", "mail.example.org", 587, TOKEN).unwrap();
    assert!(decoded(&odd).starts_with("n,a=a=2Cb=3Dc,\x01"), "{}", decoded(&odd));
}

#[test]
fn what_would_break_out_of_the_message_is_refused() {
    for (user, host, token) in [
        ("alice\x01", "mail.example.org", TOKEN),
        ("alice", "mail.example.org", "tok\x01en"),
        ("alice\r\n", "mail.example.org", TOKEN),
        ("alice", "mail.example.org\r\nA2 LOGOUT", TOKEN),
        ("alice", "mail example.org", TOKEN),
        ("alice", "mail.example.org", "tok en"),
        ("alice", "mail.example.org", "tok,en"),
        ("alice", "mail.example.org", ""),
    ] {
        assert!(matches!(oauthbearer(user, host, 993, token), Err(ProtoError::Unsent(_))), "{user:?} {host:?} {token:?}");
    }
    assert!(oauthbearer("alice", &"h".repeat(300), 993, TOKEN).is_err());
    assert!(oauthbearer("alice", "mail.example.org", 993, &"t".repeat(40_000)).is_err());
}

#[test]
fn smtp_never_shows_the_token_to_a_server_that_doesnt_offer_it() {
    let mut s = Script::new("250-x\r\n250 AUTH PLAIN XOAUTH2\r\n");
    let mut smtp = Smtp::resume(&mut s);
    smtp.hello("localhost").unwrap();
    assert!(matches!(smtp.auth_oauthbearer("alice", "mail.example.org", 587, TOKEN), Err(ProtoError::Unsent(_))));
    assert!(!s.sent().contains("AUTH"));
}

#[test]
fn reasons_are_read_as_hostile() {
    let read = |json: &str| SaslFailure::read(reasons(json).as_bytes());
    // Only what each field may be is kept.
    let odd = read(r#"{"status":"invalid token\r\n","scope":"a\"b","openid-configuration":"http://id.example.org/","extra":"x"}"#).unwrap();
    assert_eq!(odd, SaslFailure::default());
    let odd = read(r#"{"status":7,"scope":["mail"],"openid-configuration":"https://id.example.org/a b"}"#).unwrap();
    assert_eq!(odd, SaslFailure::default());
    // Not JSON, not an object, not base64, too long: nothing.
    assert!(read("[1,2]").is_none() && read("not json").is_none());
    assert!(SaslFailure::read(b"%%%").is_none());
    assert!(SaslFailure::read(reasons(&format!(r#"{{"status":"{}"}}"#, "a".repeat(5_000))).as_bytes()).is_none());
    // A field longer than any is dropped, the others kept.
    let long = read(&format!(r#"{{"status":"invalid_token","scope":"{}"}}"#, "s".repeat(600))).unwrap();
    assert_eq!((long.status.as_str(), long.scope.as_str()), ("invalid_token", ""));
}
