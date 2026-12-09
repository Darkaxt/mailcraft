// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Request a Delivery Receipt: the message being written asks for one, kept with its draft, and
//! a request in mail that comes in is never taken up. The receipt itself is not a header.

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
    s.compose.as_ref().unwrap().delivery_receipt
}

fn written(s: &mut Session) {
    run(s, "mail.new", json!({}));
    run(s, "compose.set", json!({"to": "ada@example.org", "subject": "Tell me", "body": "Did this arrive?"}));
}

#[test]
fn it_turns_on_and_off_and_takes_only_true_or_false() {
    let mut s = session();
    assert!(s.run("compose.deliveryReceipt", &json!({})).is_err(), "nothing is being written");
    written(&mut s);
    assert!(!asked(&s));
    assert_eq!(run(&mut s, "compose.deliveryReceipt", json!({}))["deliveryReceipt"], true);
    assert!(asked(&s) && s.compose.as_ref().unwrap().dirty);
    assert_eq!(run(&mut s, "compose.deliveryReceipt", json!({}))["deliveryReceipt"], false);
    run(&mut s, "compose.deliveryReceipt", json!({"value": true}));
    run(&mut s, "compose.deliveryReceipt", json!({"value": true}));
    assert!(asked(&s));
    for wrong in [json!({"value": "yes"}), json!({"value": 1}), json!({"value": true, "to": "x@example.org"})] {
        assert!(s.run("compose.deliveryReceipt", &wrong).is_err(), "{wrong}");
    }
    assert!(asked(&s));
}

#[test]
fn the_message_sent_keeps_the_request_and_adds_no_header_for_it() {
    let mut s = session();
    written(&mut s);
    run(&mut s, "compose.deliveryReceipt", json!({"value": true}));
    let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
    let sent = s.loaded_message(id).unwrap();
    assert!(sent.delivery_receipt);
    assert!(!sent.read_receipt);
    let mime = String::from_utf8(mailcraft_mime_model::write(&sent, &WriteOptions::default())).unwrap();
    assert!(!mime.to_ascii_lowercase().contains("disposition-notification-to"), "{mime}");
    assert!(!mime.to_ascii_lowercase().contains("return-receipt"), "{mime}");
}
