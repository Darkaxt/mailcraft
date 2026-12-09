// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Undo and redo put back the events their step changed and nothing else (#1674): what a
//! download brought for the other events since the step stays, and the server is told nothing
//! of them. The server's side is written out by hand, as `mailcraft-net` brings it from
//! Microsoft Graph, and goes in through `sync.applyEvents` as a host's download does.

use mailcraft_model::remote::{EventChangeKind, EventsDownload, RemoteEvent};
use mailcraft_model::{Event, Id};
use mailcraft_time::{Date, DateTime, Timestamp};
use serde_json::{Value, json};

use super::event_upload;
use crate::Session;

/// An instant, by the clock in UTC.
fn at(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> Timestamp {
    clock(year, month, day, hour, minute).to_timestamp(0)
}

/// A wall-clock time.
fn clock(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> DateTime {
    DateTime::new(Date::new(year, month, day).unwrap(), hour, minute, 0).unwrap()
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// An event of `minutes` as a server has it, at its first version.
fn remote(id: &str, title: &str, start: Timestamp, minutes: i64) -> RemoteEvent {
    RemoteEvent { id: id.into(), change_key: format!("ck-{id}-1"), title: title.into(), start, end: start + minutes * 60, ..Default::default() }
}

/// All of October 2026 for `account`, complete.
fn october(account: Id, events: Vec<RemoteEvent>) -> EventsDownload {
    EventsDownload {
        account,
        email: "ada@example.org".into(),
        from: at(2026, 10, 1, 0, 0),
        to: at(2026, 11, 1, 0, 0),
        complete: true,
        events,
        ..Default::default()
    }
}

/// A download taken in as a host hands it over; answers what it did, as the command says it.
fn download(s: &mut Session, events: EventsDownload) -> (u64, u64, u64, u64, u64) {
    let merged = run(s, "sync.applyEvents", json!({ "download": events }));
    let n = |name: &str| merged[name].as_u64().unwrap();
    (n("added"), n("updated"), n("removed"), n("unchanged"), n("skipped"))
}

/// The sample mailbox on Wednesday 2026-10-14, 16:00 UTC, four hours behind, with an account
/// that signs in with Microsoft and whose calendar has two events: "Budget review" (`e-1`) and
/// "Dentist" (`e-2`). Answers the session, the account and the two events' ids here.
fn served() -> (Session, Id, Id, Id) {
    let now = at(2026, 10, 14, 16, 0);
    served_by(Session::at(crate::sample::mailbox(now, -240), now, -240))
}

fn served_by(mut s: Session) -> (Session, Id, Id, Id) {
    let added = s.run("account.add", &json!({"email": "ada@example.org", "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"})).unwrap();
    let account = added["id"].as_u64().unwrap();
    download(&mut s, october(account, vec![budget(), dentist()]));
    let (first, second) = (called(&s, account, "e-1").id, called(&s, account, "e-2").id);
    // What was there before the owner did anything is not a step to undo.
    s.forget_history();
    (s, account, first, second)
}

fn budget() -> RemoteEvent {
    remote("e-1", "Budget review", at(2026, 10, 12, 13, 0), 60)
}

fn dentist() -> RemoteEvent {
    remote("e-2", "Dentist", at(2026, 10, 13, 18, 0), 30)
}

/// "Dentist" as the server has it after it was moved there (on another device), at version `n`.
fn dentist_moved(n: u32) -> RemoteEvent {
    RemoteEvent { change_key: format!("ck-e-2-{n}"), ..remote("e-2", "Dentist (moved)", at(2026, 10, 13, 19, 0), 30) }
}

/// The event that `account`'s server calls `remote`.
fn called(s: &Session, account: Id, remote: &str) -> Event {
    let found = s.mailbox.events.values().find(|e| e.origin.account == account && e.origin.id == remote);
    found.map(|e| e.as_ref().clone()).unwrap_or_else(|| panic!("no event {remote}"))
}

fn title(s: &Session, id: Id) -> Option<String> {
    s.mailbox.event(id).map(|e| e.title.clone())
}

/// What the server is to be told now: each change's kind and the server's name of its event.
fn ops(s: &Session, account: Id) -> Vec<(EventChangeKind, String)> {
    event_upload(s, account).unwrap().ops.into_iter().map(|op| (op.kind, op.remote)).collect()
}

/// The title, start and change key of the event the server calls `remote`.
fn shown(s: &Session, account: Id, remote: &str) -> (String, DateTime, String) {
    let e = called(s, account, remote);
    (e.title, e.start, e.origin.change_key)
}

#[test]
fn undo_keeps_what_a_download_changed_in_another_event() {
    let (mut s, account, first, second) = served();
    run(&mut s, "calendar.edit", json!({"id": first, "title": "Mine"}));
    assert_eq!(ops(&s, account), [(EventChangeKind::Update, "e-1".to_string())]);
    // The server moved "Dentist" meanwhile; the change waiting for "Budget review" keeps it here.
    assert_eq!(download(&mut s, october(account, vec![budget(), dentist_moved(2)])), (0, 1, 0, 1, 0));
    assert_eq!(shown(&s, account, "e-2"), ("Dentist (moved)".to_string(), clock(2026, 10, 13, 15, 0), "ck-e-2-2".to_string()));
    assert_eq!(s.undo_label(), Some("Edit Event"));

    assert!(s.undo());
    // The edit is undone, and with it the note for the server.
    assert_eq!(title(&s, first).as_deref(), Some("Budget review"));
    // "Dentist" is as the download left it, with the server's change key: nothing to tell.
    assert_eq!(s.mailbox.event(second).map(|e| e.id), Some(second));
    assert_eq!(shown(&s, account, "e-2"), ("Dentist (moved)".to_string(), clock(2026, 10, 13, 15, 0), "ck-e-2-2".to_string()));
    assert!(ops(&s, account).is_empty() && s.mailbox.event_changes.is_empty());
    // The next download finds everything as the server has it.
    assert_eq!(download(&mut s, october(account, vec![budget(), dentist_moved(2)])), (0, 0, 0, 2, 0));
    assert!(s.mailbox.clone().repair().is_empty());
}

#[test]
fn undo_keeps_an_event_a_download_added_and_leaves_out_one_it_removed() {
    let (mut s, account, first, second) = served();
    run(&mut s, "calendar.edit", json!({"id": first, "title": "Mine"}));
    // The server has a new event, "Standup", and no longer has "Dentist".
    let standup = remote("e-3", "Standup", at(2026, 10, 15, 13, 0), 15);
    assert_eq!(download(&mut s, october(account, vec![budget(), standup.clone()])), (1, 0, 1, 1, 0));
    let made = called(&s, account, "e-3").id;

    assert!(s.undo());
    assert_eq!(title(&s, first).as_deref(), Some("Budget review"));
    // What came down stays; what the server took away stays away, and nothing is sent for either.
    assert_eq!(s.mailbox.event(made).map(|e| (e.title.as_str(), e.origin.change_key.as_str())), Some(("Standup", "ck-e-3-1")));
    assert!(s.mailbox.event(second).is_none());
    assert!(s.mailbox.events.values().all(|e| e.origin.id != "e-2"));
    assert!(ops(&s, account).is_empty() && s.mailbox.event_changes.is_empty());
    // Nothing is there twice, and nothing comes back.
    assert_eq!(download(&mut s, october(account, vec![budget(), standup])), (0, 0, 0, 2, 0));
    assert_eq!(s.mailbox.events.values().filter(|e| e.origin.account == account).count(), 2);
    assert!(s.mailbox.clone().repair().is_empty());
}

#[test]
fn undo_of_a_deletion_brings_back_only_that_event() {
    let (mut s, account, first, second) = served();
    run(&mut s, "calendar.delete", json!({"id": first}));
    assert_eq!(ops(&s, account), [(EventChangeKind::Delete, "e-1".to_string())]);
    download(&mut s, october(account, vec![budget(), dentist_moved(2)]));
    assert!(s.mailbox.event(first).is_none());

    assert!(s.undo());
    assert_eq!(shown(&s, account, "e-1"), ("Budget review".to_string(), clock(2026, 10, 12, 9, 0), "ck-e-1-1".to_string()));
    assert_eq!(s.mailbox.event(second).map(|e| e.origin.change_key.as_str()), Some("ck-e-2-2"));
    assert!(ops(&s, account).is_empty() && s.mailbox.event_changes.is_empty());
}
