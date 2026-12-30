// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The host's side of an Exchange server account: what a certificate that is not accepted does to a
//! run (never a plain TLS error), how a failed exchange is told, and the credential.

use std::sync::atomic::AtomicBool;

use mailcraft_net::{CertificateFault, CertificateInfo};

use super::*;

fn info() -> CertificateInfo {
    CertificateInfo {
        fingerprint: "ab".repeat(32),
        subject: "mail.example.org".into(),
        issuer: "An Invented CA".into(),
        not_before: 1_700_000_000,
        not_after: 1_900_000_000,
    }
}

fn last() -> EwsMailResult {
    EwsMailResult { errors: vec![NO_SECURE_LINE.into()], partial: false, whole: true, ..Default::default() }
}

#[test]
fn a_certificate_the_owner_may_be_asked_about_ends_the_run_with_the_question() {
    for problem in [CertificateProblem::NotTrusted(info()), CertificateProblem::Changed(info())] {
        let piece = settled(last(), Some(&problem), None, None);
        assert_eq!(piece.untrusted, "ab".repeat(32));
        assert!(piece.errors.is_empty(), "the line of a failed secure connection gives way to the question");
        assert!(!piece.whole && !piece.auth_refused && !piece.partial);
    }
}

#[test]
fn a_certificate_nobody_may_trust_is_told_in_words_and_never_offered() {
    for fault in [CertificateFault::Expired, CertificateFault::NotYetValid, CertificateFault::WrongName] {
        let problem = CertificateProblem::Unacceptable(fault, info());
        let piece = settled(last(), Some(&problem), None, None);
        assert!(piece.untrusted.is_empty());
        assert_eq!(piece.errors.len(), 1);
        assert!(piece.errors[0].starts_with("the server's certificate"), "{:?}", piece.errors);
        // (Nothing of the certificate is in the words.)
        assert!(!piece.errors[0].contains("mail.example.org") && !piece.errors[0].contains("Invented"));
    }
}

#[test]
fn the_credential_is_the_user_name_or_the_address_and_nothing_else_is_accepted() {
    assert!(client("https://mail.example.org/EWS/Exchange.asmx", "", "ada@example.org", "pw").is_ok());
    assert!(client("https://mail.example.org/EWS/Exchange.asmx", "CORP\\ada", "ada@example.org", "pw").is_ok());
    // A colon in the name, a control character in the password, an address that is no address.
    assert!(client("https://mail.example.org/EWS/Exchange.asmx", "a:b", "ada@example.org", "pw").is_err());
    assert!(client("https://mail.example.org/EWS/Exchange.asmx", "ada", "ada@example.org", "p\nw").is_err());
    assert!(client("http://mail.example.org/EWS/Exchange.asmx", "ada", "ada@example.org", "pw").is_err(), "plain http only to this machine");
    // What it says names neither the user nor the password.
    let why = client("https://mail.example.org/EWS/Exchange.asmx", "ada:", "ada@example.org", "secret-pw").err().unwrap();
    assert!(!why.contains("ada") && !why.contains("secret-pw"));
}

#[test]
fn automatic_replies_never_go_to_a_server_that_is_not_the_account_s_own_exchange() {
    // A file that names Microsoft's host for an Exchange server account: no request, no password.
    for url in ["https://outlook.office365.com/EWS/Exchange.asmx", "not an address", "http://exchange.example.org/EWS/Exchange.asmx"] {
        let request = EwsAutoRepliesRequest { account: 7, url: url.into(), email: "ada@example.org".into(), ..Default::default() };
        let out = run_auto_replies_with(&request, "pw", &Arc::new(AtomicBool::new(false)));
        assert_eq!(out.account, 7);
        assert!(out.setting.is_none() && !out.changed && !out.auth_refused, "{url}");
        assert!(out.error.starts_with("Couldn't read the automatic replies: "), "{url}: {}", out.error);
    }
    let change = mailcraft_model::auto_replies::AutoReplies::default();
    let request = EwsAutoRepliesRequest { url: "not an address".into(), email: "ada@example.org".into(), change: Some(change), ..Default::default() };
    let out = run_auto_replies_with(&request, "pw", &Arc::new(AtomicBool::new(false)));
    assert!(out.error.starts_with("Couldn't change the automatic replies: "), "{}", out.error);
}

#[test]
fn a_change_the_server_took_is_never_said_as_failed_when_only_the_read_after_it_failed() {
    // #2255 review: SetUserOofSettings went through, GetUserOofSettings after it didn't.
    let run = mailcraft_ews::OofRun { changed: true, error: Some(mailcraft_ews::Error::Unexpected), ..Default::default() };
    let out = auto_replies_result(AutoRepliesResult { account: 7, ..Default::default() }, true, run, None, None);
    assert!(out.changed && out.setting.is_none(), "{}", out.error);
    assert!(out.error.starts_with("Couldn't read the automatic replies: "), "{}", out.error);
    // A change the server refused, or one that never went, is a change that failed.
    let run = mailcraft_ews::OofRun {
        error: Some(mailcraft_ews::Error::Server(mailcraft_ews::ResponseCode::Other("ErrorInvalidRequest".into()))),
        ..Default::default()
    };
    let out = auto_replies_result(AutoRepliesResult::default(), true, run, None, None);
    assert!(!out.changed && out.error.starts_with("Couldn't change the automatic replies: "), "{}", out.error);
    let run = mailcraft_ews::OofRun { refused: true, error: Some(mailcraft_ews::Error::TooLarge), ..Default::default() };
    let out = auto_replies_result(AutoRepliesResult::default(), true, run, None, None);
    assert_eq!(out.error, "Couldn't change the automatic replies: a reply is too long for the server");
    // A read alone is a read.
    let run = mailcraft_ews::OofRun { error: Some(mailcraft_ews::Error::Unexpected), ..Default::default() };
    let out = auto_replies_result(AutoRepliesResult::default(), false, run, None, None);
    assert!(out.error.starts_with("Couldn't read the automatic replies: "), "{}", out.error);
}
