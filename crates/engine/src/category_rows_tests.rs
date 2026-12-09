// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A message listed under several categories has several rows: what acts on "the row" acts on the
//! one the owner chose (#327).
use mailcraft_model::Id;
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::*;

fn now() -> i64 {
    DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// The inbox arranged by categories, with four unpinned messages `[a, b, c, d]` newest first:
/// a is under Red and Blue, b under Red, c and d under Blue.
fn arranged() -> (Session, [Id; 4]) {
    let mut s = Session::at(crate::sample::mailbox(now(), 0), now(), 0);
    run(&mut s, "folder.select", json!({"kind": "inbox"}));
    let every: Vec<Id> = s.mailbox.messages.keys().copied().collect();
    for id in every {
        s.mailbox.message_mut(id).unwrap().categories.clear();
    }
    let ids: Vec<Id> = s.rows().iter().map(|r| r.id).filter(|id| s.mailbox.message(*id).is_some_and(|m| !m.pinned)).take(4).collect();
    let ids = [ids[0], ids[1], ids[2], ids[3]];
    let cats: [&[&str]; 4] = [&["Red category", "Blue category"], &["Red category"], &["Blue category"], &["Blue category"]];
    for (k, (id, names)) in ids.iter().zip(cats).enumerate() {
        let m = s.mailbox.message_mut(*id).unwrap();
        m.received = now() + 1000 - k as i64;
        m.categories = names.iter().map(|c| c.to_string()).collect();
    }
    run(&mut s, "view.sort", json!({"by": "categories"}));
    (s, ids)
}

#[test]
fn shift_click_runs_from_the_row_clicked_not_the_first_row_of_the_message() {
    let (mut s, [a, b, ..]) = arranged();
    // a's second row is under Red; b is the row below it.
    run(&mut s, "mail.select", json!({"id": a, "copy": 1}));
    run(&mut s, "mail.select", json!({"id": b, "range": true}));
    let mut picked = s.sel.messages.clone();
    picked.sort_unstable();
    let mut want = vec![a, b];
    want.sort_unstable();
    assert_eq!(picked, want);
    assert_eq!(s.sel.focus(), Some(b));
    // The anchor stays on a range's next extension.
    run(&mut s, "mail.select", json!({"id": b, "range": true}));
    assert_eq!(s.sel.anchor_row, Some((a, 1)));
}

#[test]
fn delete_from_the_second_row_goes_on_from_there() {
    let (mut s, [a, b, ..]) = arranged();
    run(&mut s, "mail.select", json!({"id": a, "copy": 1}));
    run(&mut s, "mail.delete", json!({}));
    assert_eq!(s.sel.messages, vec![b], "the row below the one deleted from");
}
