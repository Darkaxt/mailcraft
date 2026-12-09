// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Writing in rich text through commands: the selection, typing, formatting, links, lists,
//! alignment and undo inside the message, and messages written before rich text.

use mailcraft_model::rich::{LINE_BREAK, ListKind, Selection};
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

/// What was written above the signature the sample account adds.
fn mine(s: &Session) -> String {
    let text = compose(s).body.plain();
    text.split("\n\nAvery Quinn").next().unwrap_or("").to_string()
}

#[test]
fn composing_body_is_a_newline_where_a_manual_break_is() {
    let mut s = session();
    run(&mut s, "mail.new", json!({}));
    run(&mut s, "compose.type", json!({"text": format!("one{LINE_BREAK}two")}));
    let body = run(&mut s, "view.inspect", json!({}))["composing"]["body"].as_str().unwrap().to_string();
    assert!(body.starts_with("one\ntwo"), "{body:?}");
    assert!(!body.contains(LINE_BREAK), "{body:?}");
}

#[test]
fn typing_and_formatting_have_their_own_undo() {
    let mut s = session();
    run(&mut s, "mail.new", json!({"to": "maya@lumen.example"}));
    let mailbox_undo = s.can_undo();
    for c in ["Hel", "lo"] {
        run(&mut s, "compose.type", json!({"text": c}));
    }
    run(&mut s, "compose.type", json!({"text": "\nworld"}));
    assert!(compose(&s).body.plain().starts_with("Hello\nworld"));
    assert!(compose(&s).dirty);
    let r = run(&mut s, "format.bold", json!({"from": 0, "to": 5}));
    assert_eq!(r["bold"], true);
    assert!(compose(&s).body.text().all(0, 5, |st| st.bold).unwrap());
    run(&mut s, "format.size", json!({"size": 14}));
    run(&mut s, "format.bullets", json!({"from": 6}));
    assert_eq!(compose(&s).body.text().list_at(6), ListKind::Bullet);
    assert_eq!(run(&mut s, "format.numbering", json!({}))["list"], "numbered");
    run(&mut s, "compose.link", json!({"url": "https://example.org", "from": 6, "to": 11}));
    assert_eq!(compose(&s).body.text().link_span(8), Some((6, 11)));
    // Undo walks back through the message, and the mailbox's own history is untouched.
    for _ in 0..5 {
        run(&mut s, "compose.undo", json!({}));
    }
    assert!(!compose(&s).body.text().has_formatting());
    run(&mut s, "compose.undo", json!({}));
    assert_eq!(mine(&s), "Hello");
    run(&mut s, "compose.redo", json!({}));
    assert_eq!(mine(&s), "Hello\nworld");
    assert_eq!(s.can_undo(), mailbox_undo);
    run(&mut s, "compose.undo", json!({}));
    run(&mut s, "compose.undo", json!({}));
    assert!(s.run("compose.undo", &json!({})).is_err());
    assert!(!s.enabled("compose.undo") && s.enabled("compose.redo"));
}

#[test]
fn deleting_and_selecting() {
    let mut s = session();
    run(&mut s, "mail.new", json!({"body": "abc def"}));
    let r = run(&mut s, "compose.select", json!({"from": 7}));
    assert_eq!((r["from"].as_u64(), r["to"].as_u64()), (Some(7), Some(7)));
    run(&mut s, "compose.delete", json!({}));
    assert_eq!(mine(&s), "abc de");
    run(&mut s, "compose.select", json!({"from": 0}));
    run(&mut s, "compose.delete", json!({"forward": true}));
    run(&mut s, "compose.delete", json!({"from": 0, "to": 2}));
    assert_eq!(mine(&s), " de");
    assert_eq!(compose(&s).body.selection(), Selection::caret(0));
}

#[test]
fn a_link_may_go_to_any_scheme_but_the_unsafe_ones() {
    let mut s = session();
    run(&mut s, "mail.new", json!({"to": "maya@lumen.example", "subject": "VPN", "body": "Open the network settings now"}));
    run(&mut s, "compose.link", json!({"url": "ms-settings:network-vpn", "from": 9, "to": 25}));
    assert!(compose(&s).body.text().link_span(10).is_some());
    for bad in ["javascript:alert(1)", "JAVASCRIPT:alert(1)", " vbscript:x", "data:text/html,x", "File:///etc/passwd", "java\tscript:x", "nonsense"] {
        let err = s.run("compose.link", &json!({"url": bad, "from": 0, "to": 4})).unwrap_err().to_string();
        assert!(err.contains("a link goes to an address like"), "{bad}: {err}");
    }
    let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
    let html = s.mailbox.message(id).unwrap().body.html.clone().unwrap();
    assert!(html.contains("<a href=\"ms-settings:network-vpn\">"), "{html}");
}
