// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Selecting in the message list from the keyboard (#426): Up, Down, Home, End, Page Up and Page
//! Down move the focus, and with Shift (`extend`) the selection runs from its anchor to it.

use mailcraft_model::Id;
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::{Session, sample};

fn now() -> i64 {
    DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// The sample's Inbox, with nothing selected.
fn inbox() -> (Session, Vec<Id>) {
    let mut s = Session::at(sample::mailbox(now(), 0), now(), 0);
    run(&mut s, "folder.select", json!({"kind": "inbox"}));
    s.sel.messages.clear();
    s.sel.anchor_row = None;
    s.sel.focus_row = None;
    let ids: Vec<Id> = s.rows().iter().map(|r| r.id).collect();
    assert!(ids.len() >= 6, "the sample's Inbox has rows enough: {}", ids.len());
    (s, ids)
}

const SHIFT: fn() -> Value = || json!({"extend": true});

fn sorted(mut v: Vec<Id>) -> Vec<Id> {
    v.sort_unstable();
    v
}

#[test]
fn shift_down_runs_from_the_anchor_and_back_makes_it_smaller() {
    let (mut s, ids) = inbox();
    run(&mut s, "mail.select", json!({"id": ids[1]}));
    run(&mut s, "mail.next", SHIFT());
    run(&mut s, "mail.next", SHIFT());
    assert_eq!(s.sel.messages, ids[1..=3].to_vec(), "the anchor first, the focus last");
    assert_eq!(s.sel.focus(), Some(ids[3]));
    run(&mut s, "mail.previous", SHIFT());
    assert_eq!(s.sel.messages, ids[1..=2].to_vec(), "going back takes the last one out");
    // Past the anchor, the range runs the other way from it.
    run(&mut s, "mail.previous", SHIFT());
    run(&mut s, "mail.previous", SHIFT());
    assert_eq!(sorted(s.sel.messages.clone()), sorted(ids[0..=1].to_vec()));
    assert_eq!(s.sel.focus(), Some(ids[0]));
    assert_eq!(s.sel.anchor_row.map(|(id, _)| id), Some(ids[1]), "the anchor stays");
    // Down without Shift is one message again, and the next range runs from it.
    run(&mut s, "mail.next", json!({}));
    assert_eq!(s.sel.messages, vec![ids[1]]);
    run(&mut s, "mail.next", SHIFT());
    assert_eq!(s.sel.messages, ids[1..=2].to_vec());
}

#[test]
fn a_shift_click_range_goes_on_from_the_keyboard() {
    let (mut s, ids) = inbox();
    run(&mut s, "mail.select", json!({"id": ids[2]}));
    run(&mut s, "mail.select", json!({"id": ids[4], "range": true}));
    run(&mut s, "mail.next", SHIFT());
    assert_eq!(s.sel.messages, ids[2..=5].to_vec());
}
