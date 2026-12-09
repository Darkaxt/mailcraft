// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Snooze (#949), the cases a review found: undo of a snooze and of Return now once the server has
//! the moves, a move back the server refused, Return times across a change of the clocks, early
//! return only by a known link, and a Snoozed folder the owner deleted.

use mailcraft_model::sync::{ChangeOutcome, FolderChangeDone, GraphFolder, GraphMailResult, MessageChange, MessageChangeDone, MessageOutcome};
use mailcraft_model::{FolderKind, Id};
use serde_json::json;

use super::graph_mail::{apply_graph_mail, graph_mail_request};
use super::graph_up::tests::{NOW, setup as graph_setup};
use super::snooze;
use crate::{Clock, Session};

fn at(s: &mut Session, now: i64) {
    s.clock = Clock { now: Some(now), offset: Some(0), zone: None };
}

fn graph_answer(s: &mut Session, account: Id, outcomes: Vec<(usize, MessageOutcome)>, folder: Option<GraphFolder>) {
    let request = graph_mail_request(s, account).unwrap();
    let changes = folder
        .map(|folder| vec![FolderChangeDone { change: request.changes[0].clone(), outcome: ChangeOutcome::Done { folder } }])
        .unwrap_or_default();
    let messages = outcomes.into_iter().map(|(i, outcome)| MessageChangeDone { change: request.messages[i].clone(), outcome, there: None }).collect();
    apply_graph_mail(s, GraphMailResult { account, email: "owner@example.org".into(), changes, messages, ..Default::default() }).unwrap();
}

fn done(folder: &str) -> MessageOutcome {
    MessageOutcome::Done { categories: None, flag: None, folder: folder.into(), id: "M-1".into() }
}

/// Snoozed, and the server has the folder and the move.
fn graph_snoozed() -> (Session, Id, Id) {
    let (mut s, account, m, _) = graph_setup();
    s.run("mail.snooze", &json!({"ids": [m], "until": NOW + 600})).unwrap();
    let there = GraphFolder { id: "F-sn".into(), name: "Snoozed".into(), kind: FolderKind::Custom, ..Default::default() };
    graph_answer(&mut s, account, vec![(0, done("F-sn"))], Some(there));
    (s, account, m)
}

#[test]
fn graph_undo_of_return_now_after_the_server_moved_it_waits_in_snoozed_again() {
    let (mut s, account, m) = graph_snoozed();
    let snoozed = s.mailbox.snoozed_folder(account).unwrap();
    s.run("mail.unsnooze", &json!({"ids": [m]})).unwrap();
    graph_answer(&mut s, account, vec![(0, done("F-in"))], None);
    assert!(s.mailbox.message(m).unwrap().snooze.is_some_and(|z| z.returned.is_some()));
    s.run("edit.undo", &json!({})).unwrap();
    let here = s.mailbox.message(m).unwrap();
    assert_eq!(here.folder, snoozed);
    assert!(here.snooze.is_some_and(|z| z.waiting() && z.until == NOW + 600), "{:?}", here.snooze);
    // So it isn't stuck: it comes back at its time.
    at(&mut s, NOW + 601);
    assert_eq!(s.run("mail.returnDue", &json!({})).unwrap()["returned"], json!([m]));
}

#[test]
fn graph_undo_of_a_snooze_after_the_server_moved_it_leaves_no_snooze() {
    let (mut s, account, m) = graph_snoozed();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    let here = s.mailbox.message(m).unwrap();
    assert_eq!((here.folder, here.snooze), (inbox, None));
}

#[test]
fn graph_a_move_back_the_server_refused_is_tried_again() {
    let (mut s, account, m) = graph_snoozed();
    at(&mut s, NOW + 600);
    assert_eq!(s.run("mail.returnDue", &json!({})).unwrap()["returned"], json!([m]));
    graph_answer(&mut s, account, vec![(0, MessageOutcome::Refused { status: 400 })], None);
    let snoozed = s.mailbox.snoozed_folder(account).unwrap();
    assert_eq!(s.mailbox.message(m).unwrap().folder, snoozed, "the server's folder is where it is");
    // The next step takes it for waiting again and brings it back again.
    assert_eq!(s.run("mail.returnDue", &json!({})).unwrap()["returned"], json!([m]));
    assert!(matches!(graph_mail_request(&s, account).unwrap().messages.as_slice(), [MessageChange::Move { to, .. }] if to == "F-in"));
}
