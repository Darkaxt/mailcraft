// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A selected message stays in the list while it is selected (#428): one opened in the Unread tab,
//! by a click or a key, or whose flag is cleared in the Flagged tab, is still listed, and the keys
//! that move in the list go on from it; several picked with Ctrl or Shift all stay. One deleted or
//! moved leaves at once.
use mailcraft_model::Id;
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::*;

/// Wednesday 2026-10-14 16:00 UTC.
fn now() -> i64 {
    DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// The rows of the list, which are those of a list built afresh: the one kept is never stale.
fn ids(s: &mut Session) -> Vec<Id> {
    let shown: Vec<Id> = s.rows().iter().map(|r| r.id).collect();
    assert_eq!(shown, list::rows(s).iter().map(|r| r.id).collect::<Vec<_>>(), "the list kept for the window is stale");
    shown
}

fn read(s: &Session, id: Id) -> bool {
    s.mailbox.message(id).unwrap().read
}

/// The sample's inbox in the Unread tab, and the unread messages it lists, top to bottom.
fn unread_tab() -> (Session, Vec<Id>) {
    let mut s = Session::at(sample::mailbox(now(), 0), now(), 0);
    run(&mut s, "folder.select", json!({"kind": "inbox"}));
    run(&mut s, "view.filter", json!({"value": "unread"}));
    let listed = ids(&mut s);
    assert!(listed.len() >= 4, "the sample has unread mail: {listed:?}");
    assert!(listed.iter().all(|id| !read(&s, *id)));
    (s, listed)
}

#[test]
fn an_opened_message_stays_in_the_unread_tab_and_down_goes_to_the_next() {
    let (mut s, listed) = unread_tab();
    let inbox = s.view.folder;
    let unread = s.mailbox.unread_count(inbox);
    run(&mut s, "mail.select", json!({"id": listed[1]}));
    // Read, counted as read, and still listed where it was.
    assert!(read(&s, listed[1]));
    assert_eq!(s.mailbox.unread_count(inbox), unread - 1);
    assert_eq!(ids(&mut s), listed);
    // Down opens the one below it, not the first; the one read before leaves then.
    run(&mut s, "mail.next", json!({}));
    assert_eq!(s.sel.focus(), Some(listed[2]));
    let mut rest = listed.clone();
    rest.remove(1);
    assert_eq!(ids(&mut s), rest);
}

#[test]
fn up_goes_on_from_the_opened_message() {
    let (mut s, listed) = unread_tab();
    run(&mut s, "mail.select", json!({"id": listed[2]}));
    run(&mut s, "mail.previous", json!({}));
    assert_eq!(s.sel.focus(), Some(listed[1]));
    let mut rest = listed.clone();
    rest.remove(2);
    assert_eq!(ids(&mut s), rest);
}

#[test]
fn home_keeps_the_message_it_opens() {
    let (mut s, listed) = unread_tab();
    run(&mut s, "mail.select", json!({"id": listed[2]}));
    run(&mut s, "mail.first", json!({}));
    assert_eq!(s.sel.focus(), Some(listed[0]));
    assert!(read(&s, listed[0]));
    let mut rest = listed.clone();
    rest.remove(2);
    assert_eq!(ids(&mut s), rest);
}

// Guards: what isn't kept.
