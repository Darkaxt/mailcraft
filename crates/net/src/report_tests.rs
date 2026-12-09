// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sending a problem report, against a stand-in relay on this machine: each of the relay's
//! answers, an answer that never comes, and answers that aren't one. Nothing here reaches the
//! real relay or GitHub.

use mailcraft_model::report::{Field, NotSent, ProblemReport};
use proptest::prelude::*;
use serde_json::Value;

use crate::fake::{FakeHttp, json_answer};
use crate::report::*;

fn report() -> ProblemReport {
    ProblemReport::new("Search stops", "I searched and it stopped", "0.9.0", "testos testarch", "@octocat", Some("### MailCraft diagnostics\n"))
}

/// The stand-in relay, answering every request with `status` and `body`.
fn stand_in(status: &str, body: &str) -> FakeHttp {
    FakeHttp::answering(json_answer(status, body))
}

fn send(fake: &FakeHttp) -> Result<u64, NotSent> {
    send_to(&fake.url("/api/report"), &report())
}

#[test]
fn an_accepted_report_answers_its_reference_and_sends_the_report_alone() {
    let fake = stand_in("200 OK", r#"{"reference":42}"#);
    assert_eq!(send(&fake), Ok(42));
    assert_eq!(fake.asked(), 1);
    let request = fake.request(0);
    let (head, body) = request.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("POST /api/report HTTP/1.1\r\n"), "{head}");
    assert!(head.contains("Content-Type: application/json\r\n"), "{head}");
    // No cookie, no credential, no referrer, and nothing of this machine in the User-Agent.
    for never in ["cookie:", "authorization:", "referer:", "x-forwarded"] {
        assert!(!head.to_ascii_lowercase().contains(never), "{never} in {head}");
    }
    assert!(head.contains("User-Agent: MailCraft\r\n"), "{head}");
    let json: Value = serde_json::from_str(body).unwrap();
    assert_eq!(json["title"], "Search stops");
    assert_eq!(json["text"], "I searched and it stopped");
    assert_eq!(json["version"], "0.9.0");
    assert_eq!(json["platform"], "testos testarch");
    assert_eq!(json["username"], "octocat");
    assert_eq!(json["diagnostics"], "### MailCraft diagnostics\n");
    assert_eq!(json["website"], "");
    assert_eq!(json.as_object().unwrap().len(), 7);
}

#[test]
fn only_https_leaves_this_machine_and_a_bad_report_sends_nothing() {
    // Plain http to anywhere but this machine isn't spoken.
    assert_eq!(send_to("http://relay.example/api/report", &report()), Err(NotSent::Unreachable));
    assert_eq!(send_to("ftp://relay.example/", &report()), Err(NotSent::Unreachable));
    // A report the relay would refuse never goes.
    let fake = stand_in("200 OK", r#"{"reference":42}"#);
    let mut bad = report();
    bad.username = Some("not a name".into());
    assert_eq!(send_to(&fake.url("/api/report"), &bad), Err(NotSent::Refused(Field::Username)));
    bad = report();
    bad.text.clear();
    assert_eq!(send_to(&fake.url("/api/report"), &bad), Err(NotSent::Refused(Field::Text)));
    assert_eq!(fake.asked(), 0);
}

#[test]
fn a_relay_whose_certificate_isnt_trusted_is_sent_nothing() {
    use std::io::Read as _;
    let config = crate::tls_test_support::Authority::new("Untrusted Test Authority").server(&["localhost"]);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let got = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = got.clone();
    std::thread::spawn(move || {
        if let Ok((tcp, _)) = listener.accept() {
            let conn = rustls::ServerConnection::new(config).unwrap();
            let mut tls = rustls::StreamOwned::new(conn, tcp);
            let mut buf = [0u8; 1024];
            if let Ok(n) = tls.read(&mut buf) {
                kept.lock().unwrap().extend_from_slice(&buf[..n]);
            }
        }
    });
    assert_eq!(send_to(&format!("https://localhost:{port}/api/report"), &report()), Err(NotSent::Unreachable));
    assert!(got.lock().unwrap().is_empty(), "not a byte of the report went");
}
