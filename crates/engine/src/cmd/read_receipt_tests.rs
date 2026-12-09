// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Request a Read Receipt: the message being written asks for one, to its sender, by every way it
//! goes; it is kept with its draft; and a request in mail that comes in is never taken up.

use mailcraft_mime_model::WriteOptions;
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::{Session, sample};

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn asked(s: &Session) -> bool {
    s.compose.as_ref().unwrap().read_receipt
}

fn written(s: &mut Session) {
    run(s, "mail.new", json!({}));
    run(s, "compose.set", json!({"to": "ada@example.org", "subject": "Tell me", "body": "Did this arrive?"}));
}

#[test]
fn it_turns_on_and_off_and_takes_only_true_or_false() {
    let mut s = session();
    assert!(s.run("compose.readReceipt", &json!({})).is_err(), "nothing is being written");
    written(&mut s);
    assert!(!asked(&s));
    assert_eq!(run(&mut s, "compose.readReceipt", json!({}))["readReceipt"], true);
    assert!(asked(&s) && s.compose.as_ref().unwrap().dirty);
    assert_eq!(run(&mut s, "compose.readReceipt", json!({}))["readReceipt"], false);
    run(&mut s, "compose.readReceipt", json!({"value": true}));
    run(&mut s, "compose.readReceipt", json!({"value": true}));
    assert!(asked(&s));
    for wrong in [json!({"value": "yes"}), json!({"value": 1}), json!({"value": true, "to": "x@example.org"})] {
        assert!(s.run("compose.readReceipt", &wrong).is_err(), "{wrong}");
    }
    assert!(asked(&s));
}

#[test]
fn the_message_sent_asks_its_sender_for_the_receipt() {
    let mut s = session();
    written(&mut s);
    run(&mut s, "compose.readReceipt", json!({"value": true}));
    let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
    let sent = s.loaded_message(id).unwrap();
    assert!(sent.read_receipt);
    let mime = String::from_utf8(mailcraft_mime_model::write(&sent, &WriteOptions::default())).unwrap();
    let line = mime.lines().find(|l| l.starts_with("Disposition-Notification-To: ")).unwrap_or_default();
    assert!(!sent.from.email.is_empty() && line.contains(&sent.from.email), "{mime}");
    assert_eq!(mime.matches("Disposition-Notification-To").count(), 1);
}
