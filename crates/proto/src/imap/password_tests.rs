// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::script::Script;

fn greeting(caps: &str, replies: &str) -> String {
    format!("* OK [CAPABILITY IMAP4rev1 {caps}] ready\r\n{replies}")
}

#[test]
fn plain_uses_an_initial_response_only_when_advertised() {
    let payload = mailcraft_charset::base64::STANDARD.encode(b"\0user@example.org\0invented");
    for inline in [false, true] {
        let caps = if inline { "AUTH=PLAIN SASL-IR LOGINDISABLED" } else { "AUTH=PLAIN LOGINDISABLED" };
        let replies = if inline {
            "A0001 OK [CAPABILITY IMAP4rev1 AUTH=PLAIN SASL-IR LOGINDISABLED] welcome\r\n"
        } else {
            "+ continue\r\nA0001 OK [CAPABILITY IMAP4rev1 AUTH=PLAIN SASL-IR LOGINDISABLED] welcome\r\n"
        };
        let mut stream = Script::new(greeting(caps, replies));
        let mut imap = Imap::connect(&mut stream).unwrap();
        imap.authenticate_password("user@example.org", "invented").unwrap();
        assert!(imap.is_authenticated());
        let expected = if inline { format!("A0001 AUTHENTICATE PLAIN {payload}\r\n") } else { format!("A0001 AUTHENTICATE PLAIN\r\n{payload}\r\n") };
        assert_eq!(stream.sent(), expected);
    }
}

#[test]
fn a_plain_refusal_is_redacted_and_never_retried_with_login() {
    let payload = mailcraft_charset::base64::STANDARD.encode(b"\0user@example.org\0invented");
    let mut stream = Script::new(greeting("AUTH=PLAIN SASL-IR", &format!("A0001 NO [AUTHENTICATIONFAILED] invented {payload}\r\n")));
    let mut imap = Imap::connect(&mut stream).unwrap();
    let error = imap.authenticate_password("user@example.org", "invented").unwrap_err();
    assert!(matches!(error, ProtoError::Auth(_)));
    assert!(!format!("{error:?} {imap:?}").contains("invented"));
    assert!(!format!("{error:?} {imap:?}").contains(&payload));
    assert!(!imap.is_authenticated());
    assert!(!stream.sent().contains(" LOGIN "));
}

#[test]
fn a_refusal_before_the_challenge_sends_no_password() {
    let mut stream = Script::new(greeting("AUTH=PLAIN", "A0001 NO unavailable\r\n"));
    assert!(Imap::connect(&mut stream).unwrap().authenticate_password("user@example.org", "invented").is_err());
    assert_eq!(stream.sent(), "A0001 AUTHENTICATE PLAIN\r\n");
}

#[test]
fn repeated_challenges_cancel_and_never_authenticate() {
    for replies in ["+ first\r\n+ second\r\nA0001 OK ignored\r\n", "+ first\r\n+ second\r\n+ third\r\n"] {
        let mut stream = Script::new(greeting("AUTH=PLAIN", replies));
        let mut imap = Imap::connect(&mut stream).unwrap();
        assert!(imap.authenticate_password("user@example.org", "invented").is_err());
        assert!(!imap.is_authenticated());
        assert!(stream.sent().ends_with("\r\n*\r\n"));
    }
}

#[test]
fn premature_success_and_invalid_credentials_are_refused() {
    let mut stream = Script::new(greeting("AUTH=PLAIN", "A0001 OK too early\r\n"));
    assert!(Imap::connect(&mut stream).unwrap().authenticate_password("user@example.org", "invented").is_err());
    for (user, password) in [("", "invented"), ("user@example.org", ""), ("bad\0user", "invented"), ("user@example.org", "bad\0password")] {
        let mut stream = Script::new(greeting("AUTH=PLAIN", ""));
        assert!(Imap::connect(&mut stream).unwrap().authenticate_password(user, password).is_err());
        assert!(stream.sent().is_empty());
    }
    let mut stream = Script::new(greeting("AUTH=PLAIN", ""));
    assert!(Imap::connect(&mut stream).unwrap().authenticate_password("user@example.org", &"x".repeat(32769)).is_err());
    assert!(stream.sent().is_empty());
}
