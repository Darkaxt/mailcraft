// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A conversation opens in the message list (#503): its messages are listed under its row, a
//! reply in Sent Items with them, and each is selected, read, moved or deleted as any row. The
//! row counts what opens under it. Closed, Delete and Move on the row take the messages it stands
//! for in the folder in view, and nothing of it in another folder (#485), as in Outlook.

use mailcraft_model::{FolderKind, Id};
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::list::Row;
use crate::{Session, list, sample};

/// Wednesday 2026-10-14 16:00 UTC.
fn now() -> i64 {
    DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn folder(s: &Session, kind: FolderKind) -> Id {
    s.mailbox.folder_of_kind(s.mailbox.accounts[0].id, kind).unwrap()
}

fn folder_of(s: &Session, id: Id) -> Id {
    s.mailbox.message(id).unwrap().folder
}

/// The sample's Inbox in conversation view, and its "Release checklist" conversation: the row's
/// message (the newer one in the Inbox), the older one in the Inbox, and the reply in Sent Items.
fn release_checklist() -> (Session, Id, Id, Id) {
    let mut s = Session::at(sample::mailbox(now(), 0), now(), 0);
    run(&mut s, "folder.select", json!({"kind": "inbox"}));
    run(&mut s, "view.conversations", json!({"value": true}));
    let row = row_of(&mut s, |r| r.members.len() == 2);
    let (newer, older) = (row.members[0], row.members[1]);
    let sent = folder(&s, FolderKind::Sent);
    let reply = s.mailbox.conversation(newer).into_iter().find(|id| folder_of(&s, *id) == sent).unwrap();
    assert_eq!(s.mailbox.message(newer).unwrap().topic(), "Release checklist");
    (s, newer, older, reply)
}

fn row_of(s: &mut Session, f: impl Fn(&Row) -> bool) -> Row {
    s.rows().iter().find(|r| f(r)).cloned().unwrap()
}

/// The rows listed under the conversation's row `head`, top to bottom.
fn under(s: &mut Session, head: Id) -> Vec<(Id, u16)> {
    s.rows().iter().filter(|r| r.under == Some(head)).map(|r| (r.id, r.copy)).collect()
}

/// The messages of the rows drawn selected, a closed conversation's row standing for its
/// messages, which are what Delete and Move take; sorted.
fn drawn(s: &mut Session) -> Vec<Id> {
    let rows = s.rows();
    let drawn = s.drawn(&rows);
    let mut ids: Vec<Id> =
        rows.iter().filter(|r| drawn.shows(r)).flat_map(|r| if r.under.is_none() && !r.open { r.members.clone() } else { vec![r.id] }).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut acting = s.acting_on();
    acting.sort_unstable();
    assert_eq!(ids, acting, "what is drawn selected is what Delete takes");
    ids
}

#[test]
fn a_conversation_row_counts_its_reply_in_sent_items_as_the_reading_pane_does() {
    let (mut s, newer, older, reply) = release_checklist();
    let row = row_of(&mut s, |r| r.id == newer);
    assert_eq!((row.members.clone(), row.others.clone()), (vec![newer, older], vec![reply]));
    // The count the row shows, and the reading pane's "3 messages in this conversation".
    assert_eq!(row.size(), 3);
    assert_eq!(row.size(), s.mailbox.conversation(newer).len());
    // A conversation whose other message is a draft in Drafts counts it too, as the pane does.
    let drafts = folder(&s, FolderKind::Drafts);
    let rows = s.rows();
    let with_draft = rows.iter().find(|r| r.others.iter().any(|id| folder_of(&s, *id) == drafts)).unwrap();
    assert_eq!(with_draft.size(), s.mailbox.conversation(with_draft.id).len());
}

#[test]
fn a_conversation_opens_and_closes_with_its_messages_listed_under_it() {
    let (mut s, newer, older, reply) = release_checklist();
    let closed: Vec<Row> = s.rows().to_vec();
    let count = list::listed(&closed);
    assert!(under(&mut s, newer).is_empty());
    let opened = run(&mut s, "mail.expandConversation", json!({"id": newer}));
    assert_eq!((opened["open"].as_bool(), opened["messages"].as_u64()), (Some(true), Some(3)));
    // Under the row, every message of it, newest first; the row's own message is its copy 1.
    let listed = under(&mut s, newer);
    let mut by_date = vec![newer, older, reply];
    by_date.sort_by_key(|id| std::cmp::Reverse((list::when(s.mailbox.message(*id).unwrap()), *id)));
    assert_eq!(listed.iter().map(|(id, _)| *id).collect::<Vec<_>>(), by_date);
    assert_eq!(listed.iter().find(|(id, _)| *id == newer).map(|(_, copy)| *copy), Some(1));
    assert!(row_of(&mut s, |r| r.id == newer && r.under.is_none()).open);
    // It is still one conversation of the list, and the rows are the list built afresh.
    assert_eq!(list::listed(&s.rows()), count);
    assert_eq!(*s.rows(), list::rows(&s));
    // Closed again, from the row or from a message under it: the list is as it was.
    run(&mut s, "mail.collapseConversation", json!({"id": older}));
    assert_eq!(*s.rows(), closed);
}

#[test]
fn right_and_left_open_and_close_the_conversation_the_focus_is_on() {
    let (mut s, newer, _, reply) = release_checklist();
    let key = |s: &Session, k: &str| s.registry.by_shortcut(k).map(|c| c.id);
    assert_eq!((key(&s, "ArrowRight"), key(&s, "ArrowLeft")), (Some("mail.expandConversation"), Some("mail.collapseConversation")));
    run(&mut s, "mail.select", json!({"id": newer}));
    assert!(s.enabled("mail.expandConversation") && !s.enabled("mail.collapseConversation"));
    run(&mut s, "mail.expandConversation", json!({}));
    assert_eq!(under(&mut s, newer).len(), 3);
    assert!(!s.enabled("mail.expandConversation") && s.enabled("mail.collapseConversation"));
    // Down steps into it: to the newer message's own row, then the next.
    run(&mut s, "mail.next", json!({}));
    assert_eq!(s.sel.focus_row, Some((newer, 1)));
    run(&mut s, "mail.collapseConversation", json!({}));
    assert!(under(&mut s, newer).is_empty());
    // Without conversations, neither key does anything.
    run(&mut s, "view.conversations", json!({"value": false}));
    assert!(!s.enabled("mail.expandConversation") && !s.enabled("mail.collapseConversation"));
    assert!(s.rows().iter().all(|r| r.id != reply));
}

#[test]
fn a_reply_in_sent_items_is_listed_under_the_conversation_and_selected_in_the_inbox() {
    let (mut s, newer, _, reply) = release_checklist();
    let inbox = s.view.folder;
    run(&mut s, "mail.expandConversation", json!({"id": newer}));
    let row = row_of(&mut s, |r| r.id == reply);
    assert_eq!((row.under, folder_of(&s, reply)), (Some(newer), folder(&s, FolderKind::Sent)));
    // Selected there, it is the message being read, and the list stays the Inbox's.
    run(&mut s, "mail.select", json!({"id": reply}));
    assert_eq!((s.view.folder, s.sel.messages.clone(), s.sel.focus()), (inbox, vec![reply], Some(reply)));
    assert!(s.sel.whole.is_empty());
    // It stays selected while the keys go on from it, and after a command that changes nothing
    // of the list.
    run(&mut s, "mail.markUnread", json!({}));
    assert_eq!(s.sel.messages, [reply]);
    run(&mut s, "mail.previous", json!({}));
    run(&mut s, "mail.next", json!({}));
    assert_eq!((s.view.folder, s.sel.messages.clone()), (inbox, vec![reply]));
}
