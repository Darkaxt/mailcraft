// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Find and Replace in the message being written.

use mailcraft_model::rich::Selection;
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

fn writing(text: &str) -> Session {
    let mut s = session();
    run(&mut s, "mail.new", json!({"body": text}));
    run(&mut s, "compose.select", json!({"from": 0}));
    s
}

#[test]
fn find_selects_the_next_place_and_goes_round() {
    let mut s = writing("one Two two\nthree two");
    let r = run(&mut s, "edit.find", json!({"text": "two"}));
    assert_eq!((r["found"].as_bool(), r["from"].as_u64(), r["to"].as_u64(), r["count"].as_u64()), (Some(true), Some(4), Some(7), Some(3)));
    assert_eq!(compose(&s).body.selection(), Selection { anchor: 4, head: 7 });
    assert_eq!(run(&mut s, "edit.find", json!({"text": "two"}))["from"], 8);
    assert_eq!(run(&mut s, "edit.find", json!({"text": "two"}))["from"], 18);
    // Round to the first.
    assert_eq!(run(&mut s, "edit.find", json!({"text": "two"}))["from"], 4);
    // Backward, round to the last.
    assert_eq!(run(&mut s, "edit.find", json!({"text": "two", "backward": true}))["from"], 18);
    // Letter case, when asked.
    let r = run(&mut s, "edit.find", json!({"text": "two", "matchCase": true}));
    assert_eq!((r["from"].as_u64(), r["count"].as_u64()), (Some(8), Some(2)));
    // Not there: nothing selected anew, and no error.
    let before = compose(&s).body.selection();
    let r = run(&mut s, "edit.find", json!({"text": "four"}));
    assert_eq!(r["found"], false);
    assert_eq!(compose(&s).body.selection(), before);
    // Finding changes nothing written.
    assert!(!compose(&s).dirty);
}

#[test]
fn replace_takes_the_selection_when_it_is_the_text_then_finds_the_next() {
    let mut s = writing("cat and cat and Cat");
    // Nothing selected that is the text: only finds it.
    let r = run(&mut s, "edit.replace", json!({"text": "cat", "with": "dog"}));
    assert_eq!((r["replaced"].as_u64(), r["from"].as_u64()), (Some(0), Some(0)));
    assert_eq!(mine(&s), "cat and cat and Cat");
    let r = run(&mut s, "edit.replace", json!({"text": "cat", "with": "dog"}));
    assert_eq!((r["replaced"].as_u64(), r["from"].as_u64(), r["to"].as_u64()), (Some(1), Some(8), Some(11)));
    assert_eq!(mine(&s), "dog and cat and Cat");
    assert!(compose(&s).dirty);
    run(&mut s, "edit.replace", json!({"text": "cat", "with": "dog"}));
    run(&mut s, "edit.replace", json!({"text": "cat", "with": "dog"}));
    assert_eq!(mine(&s), "dog and dog and dog");
    // Each one its own step.
    run(&mut s, "compose.undo", json!({}));
    assert_eq!(mine(&s), "dog and dog and Cat");
}
