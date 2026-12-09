// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pictures in the text of a message being written (#547): put in with Insert › Pictures, deleted
//! like a letter, sent as inline parts the HTML refers to, kept in drafts.

use mailcraft_model::pictures::FIRST_ID;
use mailcraft_model::rich::OBJECT;
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::{Compose, Session, sample};

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn compose(s: &Session) -> &Compose {
    s.compose.as_ref().unwrap()
}

fn png_bytes(extra: usize) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\nIHDR....".to_vec();
    v.resize(v.len() + extra, 7);
    v
}

fn b64(bytes: &[u8]) -> String {
    mailcraft_charset::base64::STANDARD.encode(bytes)
}

/// A new message to somebody, with `Hello world` in it and no signature.
fn message() -> Session {
    let mut s = session();
    run(&mut s, "mail.new", json!({"to": "maya@lumen.example", "subject": "Plan"}));
    let text_end = compose(&s).body.text().len();
    run(&mut s, "compose.select", json!({"from": 0, "to": text_end}));
    run(&mut s, "compose.type", json!({"text": "Hello world"}));
    s
}

fn objects(s: &Session) -> usize {
    compose(s).body.plain().chars().filter(|c| *c == OBJECT).count()
}

#[test]
fn a_picture_goes_in_where_the_caret_is_and_is_one_character() {
    let mut s = message();
    run(&mut s, "compose.select", json!({"from": 5}));
    let out = run(&mut s, "insert.picture", json!({"data": b64(&png_bytes(30)), "file": "chart.png", "alt": "Sales"}));
    assert_eq!(out["id"], FIRST_ID);
    assert!(compose(&s).body.plain().starts_with(&format!("Hello{OBJECT} world")), "{:?}", compose(&s).body.plain());
    assert_eq!(compose(&s).body.selection().head, 6, "the caret is after it");
    assert!(compose(&s).dirty && compose(&s).pictures.len() == 1);
    assert_eq!(compose(&s).pictures[0].name, "chart.png");
    assert_eq!(compose(&s).pictures[0].mime, "image/png");
    // `at` says where.
    run(&mut s, "insert.picture", json!({"data": b64(&png_bytes(8)), "at": 0}));
    assert!(compose(&s).body.plain().starts_with(&format!("{OBJECT}Hello{OBJECT}")));
    assert_eq!(objects(&s), 2);
}

#[test]
fn undo_takes_it_out_and_redo_puts_it_back() {
    let mut s = message();
    run(&mut s, "insert.picture", json!({"data": b64(&png_bytes(8))}));
    assert_eq!(objects(&s), 1);
    // (Undo of the message's text, not of the mailbox.)
    let mailbox_undo = s.can_undo();
    run(&mut s, "compose.undo", json!({}));
    assert_eq!(objects(&s), 0);
    run(&mut s, "compose.redo", json!({}));
    assert_eq!(objects(&s), 1);
    assert_eq!(s.can_undo(), mailbox_undo);
}

#[test]
fn backspace_and_delete_take_it_like_a_letter_and_undo_brings_it_back_whole() {
    let mut s = message();
    run(&mut s, "compose.select", json!({"from": 5}));
    run(&mut s, "insert.picture", json!({"data": b64(&png_bytes(20))}));
    // Backspace right after it.
    run(&mut s, "compose.delete", json!({}));
    assert_eq!(objects(&s), 0);
    assert_eq!(compose(&s).body.plain(), "Hello world");
    run(&mut s, "compose.undo", json!({}));
    assert_eq!(objects(&s), 1);
    // Delete from before it.
    run(&mut s, "compose.select", json!({"from": 5}));
    run(&mut s, "compose.delete", json!({"forward": true}));
    assert_eq!(objects(&s), 0);
    // Undone, the picture is the same one (its bytes were kept).
    run(&mut s, "compose.undo", json!({}));
    assert_eq!(objects(&s), 1);
    let sent = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
    assert_eq!(s.mailbox.message(sent).unwrap().attachments.iter().filter(|a| a.inline && a.content_id.starts_with("pic-")).count(), 1);
}
