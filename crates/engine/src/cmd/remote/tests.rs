// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Downloads merged into the sample mailbox. The server's side is written out by hand, as
//! `mailcraft-net` brings it from Microsoft Graph.

use mailcraft_model::contact_sync::ContactChangeKind;
use mailcraft_model::remote::{
    ContactsDownload, EventChange, EventChangeKind, EventFields, EventOp, EventOutcome, EventReminder, EventResult, EventTime, EventsDownload,
    EventsUpload, EventsUploaded, RemoteContact, RemoteEvent, RemoteEventKind,
};
use mailcraft_model::{Address, Attendee, Contact, Event, Freq, Id, Labeled, Origin, Recurrence, Response, ShowAs};
use mailcraft_time::{Date, DateTime, Timestamp};
use proptest::prelude::*;
use serde_json::{Value, json};

use super::{
    EventsWaiting, apply_contacts, apply_event_outcomes, apply_events, event_upload, events_waiting, keeper, merge_contacts, merge_events,
    retry_event_changes,
};
use crate::{CmdError, Session};

/// An instant, by the clock in UTC.
fn at(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> Timestamp {
    clock(year, month, day, hour, minute).to_timestamp(0)
}

/// A wall-clock time.
fn clock(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> DateTime {
    DateTime::new(Date::new(year, month, day).unwrap(), hour, minute, 0).unwrap()
}

/// The sample mailbox on Wednesday 2026-10-14, 16:00 UTC, in a zone four hours behind, with an
/// account that signs in with Microsoft. Its id comes with it.
fn session() -> (Session, Id) {
    let now = at(2026, 10, 14, 16, 0);
    let mut s = Session::at(crate::sample::mailbox(now, -240), now, -240);
    let added = s.run("account.add", &json!({"email": "ada@example.org", "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"})).unwrap();
    (s, added["id"].as_u64().unwrap())
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// Why a command was refused.
fn refused(s: &mut Session, id: &str, params: Value) -> String {
    match s.run(id, &params) {
        Err(e @ (CmdError::Failed(_) | CmdError::Said(_))) => e.to_string(),
        other => panic!("{id} {params}: expected a refusal, got {other:?}"),
    }
}

/// An event of `minutes` as a server has it.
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

fn person(id: &str, first: &str, email: &str) -> RemoteContact {
    RemoteContact {
        id: id.into(),
        change_key: format!("ck-{id}-1"),
        first: first.into(),
        emails: vec![Labeled::new("", email)],
        ..Default::default()
    }
}

fn everybody(account: Id, contacts: Vec<RemoteContact>) -> ContactsDownload {
    ContactsDownload { account, email: "ada@example.org".into(), complete: true, contacts, ..Default::default() }
}

/// The events that came from `account`'s server, by start.
fn from_server(s: &Session, account: Id) -> Vec<Event> {
    let mut events: Vec<Event> = s.mailbox.events.values().filter(|e| e.origin.account == account).map(|e| e.as_ref().clone()).collect();
    events.sort_by_key(|e| (e.start, e.id));
    events
}

fn titles(s: &Session, account: Id) -> Vec<String> {
    from_server(s, account).into_iter().map(|e| e.title).collect()
}

/// The event that the server calls `remote`.
fn event_called(s: &Session, account: Id, remote: &str) -> Event {
    from_server(s, account).into_iter().find(|e| e.origin.id == remote).unwrap_or_else(|| panic!("no event {remote}"))
}

/// Everything in the mailbox that no server keeps.
fn own(s: &Session) -> (Vec<Event>, Vec<Contact>) {
    (
        s.mailbox.events.values().filter(|e| e.origin.is_local()).map(|e| e.as_ref().clone()).collect(),
        s.mailbox.contacts.values().filter(|c| c.origin.is_local()).map(|c| c.as_ref().clone()).collect(),
    )
}

/// The names of the contacts that came from `account`'s server, in order.
fn names(s: &Session, account: Id) -> Vec<String> {
    let mut names: Vec<String> = s.mailbox.contacts.values().filter(|c| c.origin.account == account).map(|c| c.name()).collect();
    names.sort();
    names
}

fn contact_called(s: &Session, account: Id, remote: &str) -> Contact {
    let found = s.mailbox.contacts.values().find(|c| c.origin.account == account && c.origin.id == remote);
    found.map(|c| c.as_ref().clone()).unwrap_or_else(|| panic!("no contact {remote}"))
}

fn names_of(s: &Session, name: &str) -> Id {
    s.mailbox.contacts.values().find(|c| c.name() == name).map(|c| c.id).unwrap_or_else(|| panic!("no contact {name}"))
}

fn counts(merged: &Value) -> (u64, u64, u64, u64, u64) {
    let n = |name: &str| merged[name].as_u64().unwrap();
    (n("added"), n("updated"), n("removed"), n("unchanged"), n("skipped"))
}

#[test]
fn a_download_becomes_events_in_a_calendar_of_the_accounts_own() {
    let (mut s, account) = session();
    let (before, calendars, default) = (own(&s), s.mailbox.calendars.len(), s.mailbox.default_calendar());
    let review = RemoteEvent {
        uid: "040000008200E00074C5B7101A82E008".into(),
        location: "Room 4".into(),
        description: "Agenda:\n1. Numbers".into(),
        organizer: Some(Address::new("Bo Marsh", "bo@example.org")),
        attendees: vec![
            Attendee { address: Address::new("Ada Lovelace", "ADA@example.org"), optional: false, response: Response::None },
            Attendee { address: Address::new("Cy", "cy@example.org"), optional: true, response: Response::Tentative },
        ],
        response: Response::Accepted,
        show_as: ShowAs::Tentative,
        private: true,
        kind: RemoteEventKind::Occurrence,
        series: "series-1".into(),
        reminder_minutes: Some(15),
        modified: at(2026, 10, 1, 8, 0),
        ..remote("e-review", "Budget review", at(2026, 10, 12, 13, 0), 90)
    };
    let holiday = RemoteEvent { all_day: true, cancelled: true, ..remote("e-holiday", "Company holiday", at(2026, 10, 16, 0, 0), 24 * 60) };
    let download = october(account, vec![review, holiday]);
    let (step, rev) = (s.undo_label(), s.rev());
    s.dirty = false;

    let merged = run(&mut s, "sync.applyEvents", json!({"download": download}));
    assert_eq!(counts(&merged), (2, 0, 0, 0, 0));
    assert_eq!(merged["complete"], true);
    // The server's calendar has one of its own here, called what the server calls it: whose it
    // is, the account it is listed under says.
    assert_eq!(s.mailbox.calendars.len(), calendars + 1);
    let calendar = s.mailbox.calendars.last().unwrap().clone();
    assert_eq!(merged["calendar"].as_u64(), Some(calendar.id));
    assert_eq!((calendar.name.as_str(), calendar.visible), ("Calendar", true));
    assert_eq!(calendar.origin, Origin { account, ..Default::default() });
    assert_eq!(keeper(&s.mailbox, &calendar.origin).map(|a| a.email.as_str()), Some("ada@example.org"));
    // The calendar the mailbox had is still its first, and now says where it lives.
    assert_eq!(s.mailbox.default_calendar(), default);
    assert_eq!(s.mailbox.calendar(default.unwrap()).unwrap().name, "On this computer");

    // 13:00 UTC is nine in the morning here; whole days are the days the server names.
    let events = from_server(&s, account);
    assert_eq!(events.len(), 2);
    assert_eq!(
        events[0],
        Event {
            id: events[0].id,
            calendar: calendar.id,
            uid: "040000008200E00074C5B7101A82E008".into(),
            title: "Budget review".into(),
            location: "Room 4".into(),
            description: "Agenda:\n1. Numbers".into(),
            start: clock(2026, 10, 12, 9, 0),
            end: clock(2026, 10, 12, 10, 30),
            organizer: Some(Address::new("Bo Marsh", "bo@example.org")),
            // What the owner answered is said of the owner.
            attendees: vec![
                Attendee { address: Address::new("Ada Lovelace", "ADA@example.org"), optional: false, response: Response::Accepted },
                Attendee { address: Address::new("Cy", "cy@example.org"), optional: true, response: Response::Tentative },
            ],
            reminder_minutes: Some(15),
            show_as: ShowAs::Tentative,
            private: true,
            // Bo organizes it: the owner is a guest.
            origin: Origin {
                account,
                id: "e-review".into(),
                change_key: "ck-e-review-1".into(),
                series: "series-1".into(),
                guest: true,
                occurrence: None,
                original: None,
            },
            ..Default::default()
        }
    );
    let holiday = &events[1];
    assert_eq!((holiday.start, holiday.end, holiday.all_day, holiday.cancelled), (clock(2026, 10, 16, 0, 0), clock(2026, 10, 17, 0, 0), true, true));
    assert_eq!(holiday.origin, Origin { account, id: "e-holiday".into(), change_key: "ck-e-holiday-1".into(), ..Default::default() });
    // The calendar shows them like any other event.
    let listed = run(&mut s, "calendar.list", json!({"from": "2026-10-12", "to": "2026-10-16"}));
    let shown: Vec<&str> = listed["events"].as_array().unwrap().iter().filter_map(|e| e["title"].as_str()).collect();
    assert!(shown.contains(&"Budget review") && shown.contains(&"Company holiday"), "{shown:?}");

    // Nothing that was made here was touched, and what arrived is not an undo step.
    assert_eq!(own(&s), before);
    assert!(s.undo_label() == step && s.dirty && s.rev() > rev);
    assert!(s.mailbox.clone().repair().is_empty());

    // A second time changes nothing at all: not the mailbox, and not whether it needs saving.
    let (snapshot, rev) = (s.mailbox.clone(), s.rev());
    s.dirty = false;
    let again = apply_events(&mut s, &download).unwrap();
    assert_eq!(counts(&again), (0, 0, 0, 2, 0));
    assert!(s.mailbox == snapshot && s.rev() == rev && !s.dirty);
    let again = run(&mut s, "sync.applyEvents", json!({"download": download}));
    assert_eq!((counts(&again), s.mailbox.calendars.len()), ((0, 0, 0, 2, 0), calendars + 1));
    assert!(s.mailbox == snapshot && !s.dirty);
}

#[test]
fn what_changed_is_updated_and_what_is_gone_is_removed_within_the_window() {
    let (mut s, account) = session();
    // September and October, the first time.
    let first = EventsDownload {
        from: at(2026, 9, 1, 0, 0),
        events: vec![
            remote("e-standup", "Stand-up", at(2026, 10, 12, 13, 0), 30),
            remote("e-lunch", "Lunch with Bo", at(2026, 10, 20, 16, 0), 60),
            remote("e-kickoff", "Kick-off", at(2026, 9, 28, 14, 0), 60),
            RemoteEvent { all_day: true, ..remote("e-fair", "Trade fair", at(2026, 10, 1, 0, 0), 24 * 60) },
        ],
        ..october(account, Vec::new())
    };
    assert_eq!(counts(&apply_events(&mut s, &first).unwrap()), (4, 0, 0, 0, 0));
    let before = own(&s);
    let standup = event_called(&s, account, "e-standup").id;
    let lunch = event_called(&s, account, "e-lunch").id;
    // A category from when categories were kept here only (a download that doesn't say what
    // categories the events have leaves them as they are); and the one that will go is selected.
    s.mailbox.event_mut(standup).unwrap().categories = vec!["Blue category".into()];
    run(&mut s, "calendar.select", json!({"id": lunch}));
    let step = s.undo_label();

    // October alone, later: one event moved and renamed, one gone, one new.
    let second = october(
        account,
        vec![
            RemoteEvent {
                change_key: "ck-e-standup-2".into(),
                location: "Room 2".into(),
                ..remote("e-standup", "Daily stand-up", at(2026, 10, 12, 13, 30), 15)
            },
            remote("e-retro", "Retrospective", at(2026, 10, 30, 18, 0), 60),
            RemoteEvent { all_day: true, ..remote("e-fair", "Trade fair", at(2026, 10, 1, 0, 0), 24 * 60) },
        ],
    );
    let merged = apply_events(&mut s, &second).unwrap();
    assert_eq!(counts(&merged), (1, 1, 1, 1, 0));
    // The one in September is outside of what was asked about: the download says nothing of it.
    assert_eq!(titles(&s, account), ["Kick-off", "Trade fair", "Daily stand-up", "Retrospective"]);
    // The event that changed is the same event here, with what was kept here.
    let changed = event_called(&s, account, "e-standup");
    assert_eq!((changed.id, changed.title.as_str(), changed.location.as_str()), (standup, "Daily stand-up", "Room 2"));
    assert_eq!((changed.start, changed.end), (clock(2026, 10, 12, 9, 30), clock(2026, 10, 12, 9, 45)));
    assert_eq!((changed.categories, changed.origin.change_key.as_str()), (vec!["Blue category".to_string()], "ck-e-standup-2"));
    // The one that is gone is no longer selected, and nothing else changed.
    assert!(s.mailbox.event(lunch).is_none() && s.sel.event.is_none());
    assert_eq!(own(&s), before);
    assert_eq!(s.undo_label(), step);
    assert_eq!(counts(&apply_events(&mut s, &second).unwrap()), (0, 0, 0, 3, 0));

    // A download that isn't all there is adds and updates, and removes nothing.
    let partial = EventsDownload { complete: false, ..october(account, vec![remote("e-offsite", "Offsite", at(2026, 10, 22, 13, 0), 480)]) };
    let merged = apply_events(&mut s, &partial).unwrap();
    assert_eq!((counts(&merged), merged["complete"].as_bool()), ((1, 0, 0, 0, 0), Some(false)));
    assert_eq!(titles(&s, account).len(), 5);
    // Nor does one for a stretch of no length, or one that runs backwards.
    for (from, to) in [(at(2026, 10, 1, 0, 0), at(2026, 10, 1, 0, 0)), (at(2026, 11, 1, 0, 0), at(2026, 10, 1, 0, 0)), (i64::MAX, i64::MIN)] {
        let merged = apply_events(&mut s, &EventsDownload { from, to, ..october(account, Vec::new()) }).unwrap();
        assert_eq!(counts(&merged), (0, 0, 0, 0, 0));
    }
    // The edges of the stretch: an event is asked about when it starts in it.
    let edges = EventsDownload { from: at(2026, 10, 12, 13, 30), to: at(2026, 10, 22, 13, 0), ..october(account, Vec::new()) };
    assert_eq!(counts(&apply_events(&mut s, &edges).unwrap()), (0, 0, 1, 0, 0));
    assert_eq!(titles(&s, account), ["Kick-off", "Trade fair", "Offsite", "Retrospective"]);
    // A whole-day event is in the stretch by its days as the server names them.
    let day = EventsDownload { from: at(2026, 10, 1, 0, 0), to: at(2026, 10, 1, 0, 1), ..october(account, Vec::new()) };
    assert_eq!(counts(&apply_events(&mut s, &day).unwrap()), (0, 0, 1, 0, 0));
    // An empty calendar, all of it: everything in the stretch goes, and the calendar stays.
    let everything = EventsDownload { from: at(2026, 1, 1, 0, 0), to: at(2027, 1, 1, 0, 0), ..october(account, Vec::new()) };
    assert_eq!(counts(&apply_events(&mut s, &everything).unwrap()), (0, 0, 3, 0, 0));
    assert!(from_server(&s, account).is_empty() && s.mailbox.calendars.iter().any(|c| c.origin.account == account));
    assert_eq!(own(&s), before);
    assert!(s.mailbox.clone().repair().is_empty());
}

#[test]
fn what_a_server_cannot_be_told_of_an_event_is_refused() {
    let (mut s, account) = session();
    let meeting = RemoteEvent {
        attendees: vec![Attendee { address: Address::new("Ada", "ada@example.org"), ..Default::default() }],
        organizer: Some(Address::new("Bo", "bo@example.org")),
        ..remote("e-1", "Budget review", at(2026, 10, 12, 13, 0), 60)
    };
    let download = october(account, vec![meeting]);
    apply_events(&mut s, &download).unwrap();
    let event = event_called(&s, account, "e-1");
    let (id, calendar) = (event.id, event.calendar);
    assert!(event.origin.guest, "Bo organizes it");
    let snapshot = s.mailbox.clone();

    // What is the organizer's to say is not changed in the owner's copy, and it stays in its
    // calendar; each refusal says why, and nothing changes.
    let theirs = "This meeting is kept by the server of ada@example.org, and somebody else organizes it.";
    for (command, params, why) in [
        ("calendar.edit", json!({"id": id, "attendees": "cy@example.org"}), format!("{theirs} Who is invited is for its organizer to say.")),
        ("calendar.edit", json!({"id": id, "recurrence": {"freq": "weekly"}}), format!("{theirs} How it repeats is for its organizer to say.")),
        (
            "calendar.edit",
            json!({"id": id, "calendar": s.mailbox.default_calendar()}),
            "This event is kept by the server of ada@example.org. It can be moved to another calendar of that account, not out of it: taking it out would delete it there."
                .to_string(),
        ),
    ] {
        assert_eq!(refused(&mut s, command, params.clone()), why, "{command} {params}");
        assert!(s.mailbox == snapshot, "{command} {params}");
    }
    assert_eq!(refused(&mut s, "calendar.delete", json!({"id": id, "occurrence": "2026-10-12"})), "that event doesn't repeat");
    // The calendar itself is the server's to keep.
    let why_calendar =
        "This calendar is kept by the server of ada@example.org. Changes made here are not sent back yet, so it can't be changed or deleted here.";
    assert_eq!(refused(&mut s, "calendar.removeCalendar", json!({"id": calendar})), why_calendar);
    assert!(s.mailbox == snapshot && s.mailbox.event_changes.is_empty());

    // Whether the calendar shows is kept here only, and needs no telling. A category goes to the
    // server (it is the owner's own business: nobody is written to).
    assert_eq!(run(&mut s, "calendar.showCalendar", json!({"id": calendar, "value": false}))["visible"], false);
    assert!(s.mailbox.event_changes.is_empty());
    assert_eq!(run(&mut s, "calendar.categorize", json!({"id": id, "category": "Green category"}))["categories"], json!(["Green category"]));
    let told = ops(&s, account);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].fields, EventFields { categories: Some(vec!["Green category".into()]), ..Default::default() });
    // A download leaves both as they are here.
    assert_eq!(counts(&apply_events(&mut s, &download).unwrap()), (0, 0, 0, 1, 0));
    assert_eq!(event_called(&s, account, "e-1").categories, ["Green category"]);
    assert!(!s.mailbox.calendar(calendar).unwrap().visible);

    // An event whose account is gone (`account.remove` takes it with the account, #325; a file an
    // earlier version wrote may still have one) is the mailbox's own: nothing will ever update it
    // again.
    s.mailbox.remove_account(account).unwrap();
    assert!(keeper(&s.mailbox, &s.mailbox.event(id).unwrap().origin).is_none());
    run(&mut s, "calendar.edit", json!({"id": id, "title": "Mine now", "attendees": ""}));
    run(&mut s, "calendar.delete", json!({"id": id}));
    assert!(s.mailbox.event(id).is_none() && s.mailbox.event_changes.is_empty());
}

/// A session whose account's server has one event, "e-1" (an hour from nine in the morning
/// here on Monday the 12th), and one of the owner's own, "e-2", the day after. With the
/// account, the events' ids here and the server calendar's.
fn served() -> (Session, Id, Id, Id, Id) {
    let (mut s, account) = session();
    let download =
        october(account, vec![remote("e-1", "Budget review", at(2026, 10, 12, 13, 0), 60), remote("e-2", "Dentist", at(2026, 10, 13, 18, 0), 30)]);
    apply_events(&mut s, &download).unwrap();
    let (first, second) = (event_called(&s, account, "e-1"), event_called(&s, account, "e-2"));
    (s, account, first.id, second.id, first.calendar)
}

/// What the server is to be told now.
fn ops(s: &Session, account: Id) -> Vec<EventOp> {
    event_upload(s, account).unwrap().ops
}

/// The answer of a server that did everything it was asked: a new event is `made-n`, and every
/// change key is `ck-new`.
fn all_done(upload: &EventsUpload) -> EventsUploaded {
    let outcome = |(n, op): (usize, &EventOp)| EventOutcome {
        op: op.clone(),
        result: EventResult::Done,
        remote: if op.kind == EventChangeKind::Create { format!("made-{n}") } else { op.remote.clone() },
        change_key: "ck-new".into(),
        ..Default::default()
    };
    EventsUploaded {
        account: upload.account,
        email: upload.email.clone(),
        outcomes: upload.ops.iter().enumerate().map(outcome).collect(),
        ..Default::default()
    }
}

/// Send what waits to a server that does it all, and take its answer in.
fn push_done(s: &mut Session, account: Id) -> super::EventsApplied {
    let upload = event_upload(s, account).unwrap();
    apply_event_outcomes(s, &all_done(&upload)).unwrap()
}

/// Send what waits to a server that says `result` to everything, and take its answer in.
fn push_said(s: &mut Session, account: Id, result: EventResult, error: &str) -> super::EventsApplied {
    let upload = event_upload(s, account).unwrap();
    apply_event_outcomes(s, &all_said(&upload, result, error)).unwrap()
}

/// The answer of a server that said `result` to everything, with `error`.
fn all_said(upload: &EventsUpload, result: EventResult, error: &str) -> EventsUploaded {
    let outcome = |op: &EventOp| EventOutcome { op: op.clone(), result, error: error.into(), ..Default::default() };
    EventsUploaded { account: upload.account, email: upload.email.clone(), outcomes: upload.ops.iter().map(outcome).collect(), ..Default::default() }
}

#[test]
fn what_is_done_to_a_servers_event_is_noted_for_the_server() {
    let (mut s, account, first, second, _) = served();
    assert!(ops(&s, account).is_empty() && events_waiting(&s, account) == EventsWaiting::default());

    // Moved: only the times go, as instants. Nine in the morning on the 14th here is 13:00 UTC.
    run(&mut s, "calendar.move", json!({"id": first, "start": "2026-10-14T09:00"}));
    let moved = ops(&s, account);
    assert_eq!(moved.len(), 1);
    assert_eq!((moved[0].kind, moved[0].event, moved[0].remote.as_str(), moved[0].token.as_str()), (EventChangeKind::Update, first, "e-1", ""));
    let time = EventTime { start: at(2026, 10, 14, 13, 0), end: at(2026, 10, 14, 14, 0), all_day: false };
    assert_eq!(moved[0].fields, EventFields { time: Some(time), ..Default::default() });
    // Changed again before the server heard: still one change, of everything that differs.
    run(&mut s, "calendar.edit", json!({"id": first, "title": "Budget review (moved)", "location": "Room 4"}));
    run(&mut s, "calendar.showAs", json!({"id": first, "value": "tentative"}));
    run(&mut s, "calendar.reminder", json!({"id": first, "minutes": 5}));
    run(&mut s, "calendar.private", json!({"id": first}));
    let changed = ops(&s, account);
    assert_eq!(changed.len(), 1);
    assert_eq!(
        changed[0].fields,
        EventFields {
            title: Some("Budget review (moved)".into()),
            location: Some("Room 4".into()),
            description: None,
            time: Some(time),
            show_as: Some(ShowAs::Tentative),
            private: Some(true),
            reminder: Some(EventReminder { on: true, minutes: 5 }),
            ..Default::default()
        }
    );
    assert_eq!(events_waiting(&s, account), EventsWaiting { due: 1, total: 1, next: None });
    // Its categories go to the server with it, and taking one back leaves nothing more to tell.
    run(&mut s, "calendar.categorize", json!({"id": first, "category": "Green category"}));
    assert_eq!(ops(&s, account)[0].fields.categories, Some(vec!["Green category".to_string()]));
    run(&mut s, "calendar.categorize", json!({"id": first, "category": "Green category"}));
    assert_eq!(ops(&s, account), changed);

    // Deleted: the server is to delete it; the change that waited is overtaken.
    run(&mut s, "calendar.delete", json!({"id": first}));
    let deleted = ops(&s, account);
    assert_eq!(
        deleted.iter().map(|op| (op.kind, op.remote.as_str(), op.fields.is_empty())).collect::<Vec<_>>(),
        [(EventChangeKind::Delete, "e-1", true)]
    );
    // What is put back, should the server refuse, is the event as the server has it.
    assert_eq!(
        s.mailbox.event_changes[0].base.as_ref().map(|base| (base.title.as_str(), base.start)),
        Some(("Budget review", clock(2026, 10, 12, 9, 0)))
    );

    // A whole day: the days as the server names them. And a new event goes whole, with a mark.
    run(&mut s, "calendar.edit", json!({"id": second, "allDay": true}));
    let made =
        run(&mut s, "calendar.new", json!({"title": "Offsite", "start": "2026-10-20", "end": "2026-10-21", "allDay": true}))["id"].as_u64().unwrap();
    let all = ops(&s, account);
    assert_eq!(all.iter().map(|op| op.kind).collect::<Vec<_>>(), [EventChangeKind::Delete, EventChangeKind::Update, EventChangeKind::Create]);
    assert_eq!(
        all[1].fields,
        EventFields { time: Some(EventTime { start: at(2026, 10, 13, 0, 0), end: at(2026, 10, 14, 0, 0), all_day: true }), ..Default::default() }
    );
    let new = &all[2];
    assert_eq!((new.event, new.remote.as_str(), new.token.len()), (made, "", 36));
    assert_eq!(
        new.fields,
        EventFields {
            title: Some("Offsite".into()),
            location: Some(String::new()),
            description: Some(String::new()),
            time: Some(EventTime { start: at(2026, 10, 20, 0, 0), end: at(2026, 10, 22, 0, 0), all_day: true }),
            // As Outlook has a new whole-day event: free, and a reminder the afternoon before.
            show_as: Some(ShowAs::Free),
            private: Some(false),
            reminder: Some(EventReminder { on: true, minutes: 18 * 60 }),
            ..Default::default()
        }
    );
    // The same through the command, as plain data.
    let listed = run(&mut s, "sync.eventChanges", json!({"account": account}));
    assert_eq!(
        (listed["account"].as_u64(), listed["email"].as_str(), listed["ops"].as_array().map(Vec::len)),
        (Some(account), Some("ada@example.org"), Some(3))
    );
    assert_eq!(serde_json::from_value::<EventsUpload>(listed).unwrap().ops, all);
    // A new event that is deleted again never reaches the server.
    run(&mut s, "calendar.delete", json!({"id": made}));
    assert_eq!(ops(&s, account).len(), 2);
    assert!(matches!(s.run("sync.eventChanges", &json!({"account": 424_242})), Err(CmdError::Failed(_) | CmdError::Said(_))));
}

#[test]
fn the_servers_answers_settle_what_was_noted() {
    let (mut s, account, first, second, server) = served();
    run(&mut s, "calendar.move", json!({"id": first, "start": "2026-10-14T09:00"}));
    run(&mut s, "calendar.delete", json!({"id": second}));
    let made = run(&mut s, "calendar.new", json!({"title": "Lunch", "start": "2026-10-15T12:00"}))["id"].as_u64().unwrap();
    assert!(s.can_undo());
    let upload = event_upload(&s, account).unwrap();
    assert_eq!(upload.ops.len(), 3);

    let applied = apply_event_outcomes(&mut s, &all_done(&upload)).unwrap();
    assert_eq!((applied.done, applied.refused, applied.failed, applied.waiting, applied.denied), (3, 0, 0, 0, false));
    assert!(applied.messages.is_empty() && s.mailbox.event_changes.is_empty());
    // The new event has the server's name for it and its change key; the moved one a new key.
    let new = s.mailbox.event(made).unwrap();
    assert_eq!((new.origin.id.as_str(), new.origin.change_key.as_str(), new.origin.account, new.calendar), ("made-2", "ck-new", account, server));
    assert_eq!(s.mailbox.event(first).map(|e| (e.origin.change_key.as_str(), e.start)), Some(("ck-new", clock(2026, 10, 14, 9, 0))));
    assert!(s.mailbox.event(second).is_none());
    // The server was told: what was before is not what it has any more, so there is no undoing it.
    assert!(!s.can_undo() && !s.can_redo());
    assert!(s.mailbox.clone().repair().is_empty());

    // The next download brings the same events: nothing is there twice, nothing comes back.
    let now = october(
        account,
        vec![
            RemoteEvent { change_key: "ck-new".into(), ..remote("e-1", "Budget review", at(2026, 10, 14, 13, 0), 60) },
            RemoteEvent { change_key: "ck-new".into(), reminder_minutes: Some(15), ..remote("made-2", "Lunch", at(2026, 10, 15, 16, 0), 30) },
        ],
    );
    assert_eq!(counts(&apply_events(&mut s, &now).unwrap()), (0, 0, 0, 2, 0));
    assert_eq!(titles(&s, account), ["Budget review", "Lunch"]);

    // The same through the command; and what isn't an answer is refused as parameters.
    run(&mut s, "calendar.edit", json!({"id": made, "title": "Late lunch"}));
    let upload = event_upload(&s, account).unwrap();
    let answer = run(&mut s, "sync.applyEventChanges", json!({"result": all_done(&upload)}));
    assert_eq!((answer["done"].as_u64(), answer["waiting"].as_u64(), answer["denied"].as_bool()), (Some(1), Some(0), Some(false)));
    assert!(matches!(s.run("sync.applyEventChanges", &json!({})), Err(CmdError::Params(_))));
    assert!(matches!(s.run("sync.applyEventChanges", &json!({"result": {"outcomes": 7}})), Err(CmdError::Params(_))));
    let stranger = EventsUploaded { email: "eve@example.org".into(), ..all_done(&upload) };
    assert_eq!(
        refused(&mut s, "sync.applyEventChanges", json!({"result": stranger})),
        "this download was for another account, not for ada@example.org"
    );
}

#[test]
fn undo_before_the_server_hears_cancels_the_change() {
    let (mut s, account, first, second, _) = served();
    run(&mut s, "calendar.move", json!({"id": first, "start": "2026-10-14T09:00"}));
    run(&mut s, "calendar.delete", json!({"id": second}));
    let made = run(&mut s, "calendar.new", json!({"title": "Lunch", "start": "2026-10-15T12:00"}))["id"].as_u64().unwrap();
    assert_eq!(ops(&s, account).len(), 3);
    // Each undo takes its change back, and with it the note that the server was to hear of it.
    assert!(s.undo());
    assert!(s.mailbox.event(made).is_none());
    assert_eq!(ops(&s, account).iter().map(|op| op.kind).collect::<Vec<_>>(), [EventChangeKind::Update, EventChangeKind::Delete]);
    assert!(s.undo());
    assert!(s.mailbox.event(second).is_some());
    assert!(s.undo());
    assert_eq!(s.mailbox.event(first).map(|e| e.start), Some(clock(2026, 10, 12, 9, 0)));
    assert!(ops(&s, account).is_empty() && s.mailbox.event_changes.is_empty());
    // And redo notes it again.
    assert!(s.redo());
    assert_eq!(ops(&s, account).iter().map(|op| (op.kind, op.remote.as_str())).collect::<Vec<_>>(), [(EventChangeKind::Update, "e-1")]);
    // Moved back by hand to where the server has it: nothing is left to tell.
    run(&mut s, "calendar.move", json!({"id": first, "start": "2026-10-12T09:00"}));
    assert!(s.mailbox.event_changes.is_empty());
}

#[test]
fn a_change_that_could_not_be_sent_waits_and_is_tried_later_each_time() {
    let (mut s, account, first, _, _) = served();
    let now = s.now();
    run(&mut s, "calendar.move", json!({"id": first, "start": "2026-10-14T09:00"}));
    let upload = event_upload(&s, account).unwrap();
    // No connection: the change stays as it is here, and waits half a minute.
    let applied = apply_event_outcomes(&mut s, &all_said(&upload, EventResult::Failed, "the server couldn't be reached")).unwrap();
    assert_eq!((applied.done, applied.failed, applied.refused, applied.waiting), (0, 1, 0, 1));
    assert_eq!(s.mailbox.event(first).map(|e| e.start), Some(clock(2026, 10, 14, 9, 0)));
    let change = s.mailbox.event_changes[0].clone();
    assert_eq!((change.failures, change.retry_at, change.error.as_str()), (1, now + 30, "the server couldn't be reached"));
    // Nothing was told: undo still has the change.
    assert!(s.can_undo());
    // Until then nothing is asked for; when the time has come it is.
    assert!(ops(&s, account).is_empty());
    assert_eq!(events_waiting(&s, account), EventsWaiting { due: 0, total: 1, next: Some(now + 30) });
    // Twice as long after every failure, a quarter of an hour at most; a server that says how
    // long to stay away is believed when that is longer.
    for (failures, wait) in [(2, 60), (3, 120), (4, 240), (5, 480), (6, 900), (7, 900)] {
        s.clock.now = Some(now + 100_000 * i64::from(failures));
        let upload = event_upload(&s, account).unwrap();
        assert_eq!(upload.ops.len(), 1, "{failures}");
        apply_event_outcomes(&mut s, &all_said(&upload, EventResult::Failed, "busy")).unwrap();
        let change = &s.mailbox.event_changes[0];
        assert_eq!((change.failures, change.retry_at - s.now()), (failures, wait));
    }
    s.clock.now = Some(now + 10_000_000);
    let mut busy = all_said(&event_upload(&s, account).unwrap(), EventResult::Failed, "busy");
    busy.outcomes[0].retry_after = Some(3_600);
    apply_event_outcomes(&mut s, &busy).unwrap();
    assert_eq!(s.mailbox.event_changes[0].retry_at - s.now(), 3_600);
    // A download meanwhile doesn't put the event back to where the server still has it.
    let stale =
        october(account, vec![remote("e-1", "Budget review", at(2026, 10, 12, 13, 0), 60), remote("e-2", "Dentist", at(2026, 10, 13, 18, 0), 30)]);
    assert_eq!(counts(&apply_events(&mut s, &stale).unwrap()), (0, 0, 0, 2, 0));
    assert_eq!(s.mailbox.event(first).map(|e| e.start), Some(clock(2026, 10, 14, 9, 0)));
    // The owner changes it again: that is something new to say, and it is said at once.
    run(&mut s, "calendar.edit", json!({"id": first, "title": "Budget review, later"}));
    assert_eq!(ops(&s, account).len(), 1);
    // And once it goes through, the waiting is over.
    push_done(&mut s, account);
    assert!(s.mailbox.event_changes.is_empty());
    // A sign-in that changed lets what was held back go at once.
    run(&mut s, "calendar.move", json!({"id": first, "start": "2026-10-15T09:00"}));
    push_said(&mut s, account, EventResult::Failed, "");
    assert!(ops(&s, account).is_empty());
    retry_event_changes(&mut s, account);
    assert_eq!(ops(&s, account).len(), 1);
}

#[test]
fn what_the_server_refuses_for_good_is_put_back_and_says_so() {
    let (mut s, account, first, second, server) = served();
    let local = s.mailbox.calendars.iter().find(|c| c.origin.is_local()).map(|c| c.id).unwrap();
    run(&mut s, "calendar.categorize", json!({"id": first, "category": "Green category"}));
    run(&mut s, "calendar.edit", json!({"id": first, "title": "Renamed", "start": "2026-10-14T09:00"}));
    run(&mut s, "calendar.delete", json!({"id": second}));
    let made = run(&mut s, "calendar.new", json!({"title": "Lunch", "start": "2026-10-15T12:00"}))["id"].as_u64().unwrap();
    assert_eq!(s.mailbox.event(made).map(|e| e.calendar), Some(server));
    let upload = event_upload(&s, account).unwrap();

    let applied =
        apply_event_outcomes(&mut s, &all_said(&upload, EventResult::Refused, "Microsoft Graph answered with status 400 (ErrorInvalidRequest)"))
            .unwrap();
    assert_eq!((applied.done, applied.refused, applied.failed, applied.waiting), (0, 3, 0, 0));
    assert!(s.mailbox.event_changes.is_empty());
    // The change is taken back to what the server has, its categories too.
    let event = s.mailbox.event(first).unwrap();
    assert_eq!((event.title.as_str(), event.start, event.categories.len()), ("Budget review", clock(2026, 10, 12, 9, 0), 0));
    // The deleted event is back, under the id it had.
    assert_eq!(s.mailbox.event(second).map(|e| (e.title.as_str(), e.origin.id.as_str())), Some(("Dentist", "e-2")));
    // The new one is not thrown away: it is kept on this computer.
    assert_eq!(s.mailbox.event(made).map(|e| (e.calendar, e.origin.is_local())), Some((local, true)));
    assert_eq!(
        applied.messages,
        [
            "The server wouldn't take the change to \"Renamed\" (Microsoft Graph answered with status 400 (ErrorInvalidRequest)). It was put back as it was.",
            "The server wouldn't delete \"Dentist\" (Microsoft Graph answered with status 400 (ErrorInvalidRequest)). It is back in the calendar.",
            "The server wouldn't take \"Lunch\" (Microsoft Graph answered with status 400 (ErrorInvalidRequest)). It is kept on this device only.",
        ]
    );
    assert!(s.mailbox.clone().repair().is_empty());

    // The server no longer has an event that was changed here: it goes here too. One that was
    // deleted here is simply done.
    run(&mut s, "calendar.move", json!({"id": first, "start": "2026-10-14T09:00"}));
    run(&mut s, "calendar.delete", json!({"id": second}));
    let applied = push_said(&mut s, account, EventResult::Gone, "");
    assert!(s.mailbox.event(first).is_none() && s.mailbox.event(second).is_none() && s.mailbox.event_changes.is_empty());
    assert_eq!(applied.messages, ["\"Budget review\" is no longer on the server, so it couldn't be changed there. It was removed here too."]);
}

#[test]
fn a_download_does_not_undo_what_waits_or_make_an_event_twice() {
    let (mut s, account, first, second, _) = served();
    run(&mut s, "calendar.move", json!({"id": first, "start": "2026-10-14T09:00"}));
    run(&mut s, "calendar.delete", json!({"id": second}));
    let made = run(&mut s, "calendar.new", json!({"title": "Lunch", "start": "2026-10-15T12:00"}))["id"].as_u64().unwrap();
    let token = s.mailbox.event_changes.iter().find(|c| c.kind == EventChangeKind::Create).map(|c| c.token.clone()).unwrap();
    let snapshot = s.mailbox.clone();

    // The server's copies are the older ones: the moved event stays moved, the deleted one stays
    // deleted, and the new one, which the server doesn't have, is not taken for one it lost.
    let stale = vec![remote("e-1", "Budget review", at(2026, 10, 12, 13, 0), 60), remote("e-2", "Dentist", at(2026, 10, 13, 18, 0), 30)];
    let merged = apply_events(&mut s, &october(account, stale.clone())).unwrap();
    assert_eq!(counts(&merged), (0, 0, 0, 1, 1));
    assert!(s.mailbox == snapshot);

    // The new event reaches the server, but the answer is lost; the next download has it, with
    // the mark it was sent with. It is that event, not a second one.
    let upload = event_upload(&s, account).unwrap();
    apply_event_outcomes(&mut s, &all_said(&upload, EventResult::Failed, "the server closed the connection")).unwrap();
    let mut with_new = stale.clone();
    with_new.push(RemoteEvent { token: token.clone(), reminder_minutes: Some(15), ..remote("made-9", "Lunch", at(2026, 10, 15, 16, 0), 30) });
    let merged = apply_events(&mut s, &october(account, with_new.clone())).unwrap();
    assert_eq!(counts(&merged), (0, 1, 0, 1, 1));
    assert_eq!(s.mailbox.events.values().filter(|e| e.title == "Lunch").count(), 1);
    assert_eq!(s.mailbox.event(made).map(|e| (e.origin.id.as_str(), e.origin.change_key.as_str())), Some(("made-9", "ck-made-9-1")));
    // The server has it as it is here: nothing more to make, and the rest still waits.
    assert_eq!(s.mailbox.event_changes.iter().map(|c| c.kind).collect::<Vec<_>>(), [EventChangeKind::Update, EventChangeKind::Delete]);

    // An event that was changed here and is not in what the server has in the stretch: a
    // download never takes it away while the change waits (it may be elsewhere there than it is
    // here, outside what was asked for). The server says so itself when it is told the change:
    // then it goes, the change with it, and the owner hears of it.
    s.clock.now = Some(s.now() + 10_000);
    let merged = apply_events(&mut s, &october(account, vec![with_new[2].clone()])).unwrap();
    assert_eq!((merged["removed"].as_u64(), merged["dropped"]["count"].as_u64()), (Some(0), Some(0)));
    assert!(s.mailbox.event(first).is_some());
    assert_eq!(s.mailbox.event_changes.iter().map(|c| c.kind).collect::<Vec<_>>(), [EventChangeKind::Update, EventChangeKind::Delete]);
    let applied = push_said(&mut s, account, EventResult::Gone, "");
    assert!(s.mailbox.event(first).is_none() && s.mailbox.event_changes.is_empty());
    assert_eq!(applied.messages, ["\"Budget review\" is no longer on the server, so it couldn't be changed there. It was removed here too."]);
    assert_eq!(
        applied.dropped.iter().map(|d| (d.kind, d.reason)).collect::<Vec<_>>(),
        [(EventChangeKind::Update, "the server no longer has the event")]
    );
    assert!(s.mailbox.clone().repair().is_empty());
}

#[test]
fn hostile_answers_and_notes_change_nothing_they_should_not() {
    let (mut s, account, first, second, _) = served();
    run(&mut s, "calendar.move", json!({"id": first, "start": "2026-10-14T09:00"}));
    let snapshot = s.mailbox.clone();
    let op = |kind: EventChangeKind, remote: &str, token: &str| EventOp {
        kind,
        event: 0,
        remote: remote.into(),
        token: token.into(),
        ..Default::default()
    };
    let done =
        |op: EventOp| EventOutcome { op, result: EventResult::Done, remote: "x\r\ny".into(), change_key: "ck two".into(), ..Default::default() };
    // Answers to what was never asked: about no event, about one of another account's, with
    // names that can't be names. Nothing is made, changed or deleted for them.
    let junk = EventsUploaded {
        account,
        email: "ada@example.org".into(),
        outcomes: vec![
            done(op(EventChangeKind::Update, "", "")),
            done(op(EventChangeKind::Update, "no-such-event", "")),
            done(op(EventChangeKind::Delete, "two words", "")),
            done(op(EventChangeKind::Create, "", "no such mark!")),
            EventOutcome {
                op: op(EventChangeKind::Delete, "e-2", ""),
                result: EventResult::Refused,
                error: "x".repeat(10_000),
                ..Default::default()
            },
            EventOutcome { op: op(EventChangeKind::Create, "", ""), result: EventResult::Refused, ..Default::default() },
        ],
        ..Default::default()
    };
    let applied = apply_event_outcomes(&mut s, &junk).unwrap();
    assert!(applied.messages.iter().all(|line| line.len() < 600));
    assert_eq!(s.mailbox.events, snapshot.events);
    assert_eq!(s.mailbox.event_changes.len(), 1);
    assert!(s.mailbox.event(second).is_some());

    // A file from elsewhere with notes that don't hang together with it: none of them is sent.
    let base = Box::new(s.mailbox.event(second).unwrap().clone());
    let note = |kind: EventChangeKind, event: Id, remote: &str, token: &str| EventChange {
        account,
        kind,
        event,
        remote: remote.into(),
        token: token.into(),
        base: Some(base.clone()),
        ..Default::default()
    };
    s.mailbox.event_changes = vec![
        // Deleting an event that is still here; and one the mailbox never had.
        note(EventChangeKind::Delete, second, "e-2", ""),
        note(EventChangeKind::Delete, 0, "somebody-elses", ""),
        note(EventChangeKind::Delete, 0, "line\r\nbreak", ""),
        // Changing an event under another name than its own, or one that isn't there.
        note(EventChangeKind::Update, first, "e-2", ""),
        note(EventChangeKind::Update, 424_242, "e-1", ""),
        // Making an event the server already has, or with no mark, or for another account.
        note(EventChangeKind::Create, first, "", "mark"),
        note(EventChangeKind::Create, 424_242, "", "mark"),
        EventChange { account: 424_242, ..note(EventChangeKind::Delete, 0, "gone", "") },
    ];
    assert!(ops(&s, account).is_empty() && events_waiting(&s, account).total == 0);
    assert!(event_upload(&s, 424_242).is_err());
    // And the next answer or download clears them out.
    apply_events(
        &mut s,
        &october(account, vec![remote("e-1", "Budget review", at(2026, 10, 12, 13, 0), 60), remote("e-2", "Dentist", at(2026, 10, 13, 18, 0), 30)]),
    )
    .unwrap();
    assert!(s.mailbox.event_changes.is_empty(), "{:?}", s.mailbox.event_changes);
    // Notes in a file read and write with it, and a mailbox without any says nothing of them.
    run(&mut s, "calendar.move", json!({"id": first, "start": "2026-10-16T09:00"}));
    let json = serde_json::to_string(&s.mailbox).unwrap();
    assert!(json.contains(r#""eventChanges":[{"account":"#), "{:.300}", json);
    let read: mailcraft_model::Mailbox = serde_json::from_str(&json).unwrap();
    assert_eq!(read.event_changes, s.mailbox.event_changes);
    assert!(!serde_json::to_string(&snapshot_without_changes(&s)).unwrap().contains("eventChanges"));
    let odd: mailcraft_model::Mailbox =
        serde_json::from_str(r#"{"eventChanges": [7, {"kind": "explode"}, {"account": 3, "kind": "delete", "remote": "x"}]}"#).unwrap();
    assert_eq!(odd.event_changes.len(), 1);
}

/// The mailbox as it is, with nothing waiting for a server.
fn snapshot_without_changes(s: &Session) -> mailcraft_model::Mailbox {
    let mut mailbox = s.mailbox.clone();
    mailbox.event_changes.clear();
    mailbox
}

#[test]
fn contacts_are_merged_and_those_from_a_server_are_not_changed_here() {
    let (mut s, account) = session();
    let before = own(&s);
    let ada = RemoteContact {
        display_name: "Ada Lovelace".into(),
        last: "Lovelace".into(),
        company: "Analytical Engines Ltd".into(),
        title: "Analyst".into(),
        phones: vec![Labeled::new("mobile", "+44 7700 900000")],
        birthday: Date::new(1815, 12, 10),
        notes: "Met at the Royal Society.".into(),
        ..person("c-ada", "Ada", "ada@example.org")
    };
    let download = everybody(account, vec![ada.clone(), person("c-bo", "Bo", "bo@example.org"), person("c-cy", "Cy", "cy@example.org")]);
    let (step, rev) = (s.undo_label(), s.rev());
    let merged = run(&mut s, "sync.applyContacts", json!({"download": download}));
    assert_eq!((counts(&merged), merged["complete"].as_bool(), merged["calendar"].is_null()), ((3, 0, 0, 0, 0), Some(true), true));
    assert_eq!(names(&s, account), ["Ada Lovelace", "Bo", "Cy"]);
    let kept = contact_called(&s, account, "c-ada");
    assert_eq!(
        kept,
        Contact {
            id: kept.id,
            display_name: "Ada Lovelace".into(),
            first: "Ada".into(),
            last: "Lovelace".into(),
            company: "Analytical Engines Ltd".into(),
            title: "Analyst".into(),
            emails: vec![Labeled::new("", "ada@example.org")],
            phones: vec![Labeled::new("mobile", "+44 7700 900000")],
            birthday: Date::new(1815, 12, 10),
            notes: "Met at the Royal Society.".into(),
            origin: Origin { account, id: "c-ada".into(), change_key: "ck-c-ada-1".into(), ..Default::default() },
            // In the account's main contacts folder, made for it.
            folder: s.mailbox.main_contact_folder(account).unwrap(),
            ..Default::default()
        }
    );
    assert!(own(&s) == before && s.undo_label() == step && s.rev() > rev);
    // The list of people shows them.
    let found = run(&mut s, "people.list", json!({"query": "Lovelace"}));
    assert_eq!(found["contacts"][0]["email"], "ada@example.org");

    // A contact from the server is changed here, and the change waits to go up (#1917): an
    // edit taken back is none.
    run(&mut s, "people.edit", json!({"id": kept.id, "first": "Augusta"}));
    assert_eq!(s.mailbox.contact_changes.len(), 1);
    run(&mut s, "people.edit", json!({"id": kept.id, "first": "Ada"}));
    assert!(s.mailbox.contact_changes.is_empty());
    // Its categories go up too; whether it is a favourite is kept here.
    run(&mut s, "people.categorize", json!({"id": kept.id, "category": "Red category"}));
    run(&mut s, "people.favorite", json!({"id": kept.id, "value": true}));
    assert_eq!(
        s.mailbox.contact_changes.iter().map(|c| c.fields.iter().copied().collect::<Vec<_>>()).collect::<Vec<_>>(),
        [[mailcraft_model::contact_sync::ContactField::Categories]]
    );
    assert_eq!(run(&mut s, "people.get", json!({"id": kept.id}))["company"], "Analytical Engines Ltd");
    // And the mailbox's own contacts are changed as ever.
    let mine = run(&mut s, "people.new", json!({"first": "Dee", "email": "dee@example.org", "folder": 0}))["id"].as_u64().unwrap();
    run(&mut s, "people.edit", json!({"id": mine, "last": "Park"}));
    let before = own(&s);

    // Later: one changed, one gone, one new, one said twice, some that can't be kept.
    let later = everybody(
        account,
        vec![
            RemoteContact { change_key: "ck-c-ada-2".into(), company: "Difference Engines Ltd".into(), ..ada.clone() },
            person("c-cy", "Cy", "cy@example.org"),
            person("c-eve", "Eve", "eve@example.org"),
            person("c-eve", "Eve again", "eve@example.org"),
            person("", "Nameless", "x@example.org"),
            RemoteContact { id: "c-blank".into(), ..Default::default() },
        ],
    );
    let merged = apply_contacts(&mut s, &later).unwrap();
    assert_eq!(counts(&merged), (1, 1, 1, 1, 3));
    assert_eq!(names(&s, account), ["Ada Lovelace", "Cy", "Eve"]);
    // The same contact here, with what the server changed and what was kept here.
    let changed = contact_called(&s, account, "c-ada");
    assert_eq!((changed.id, changed.company.as_str(), changed.origin.change_key.as_str()), (kept.id, "Difference Engines Ltd", "ck-c-ada-2"));
    assert_eq!((changed.categories, changed.favorite), (vec!["Red category".to_string()], true));
    assert_eq!(own(&s), before);
    // Again: nothing to do, and nothing to save.
    let (snapshot, rev) = (s.mailbox.clone(), s.rev());
    s.dirty = false;
    assert_eq!(counts(&apply_contacts(&mut s, &later).unwrap()), (0, 0, 0, 3, 3));
    assert!(s.mailbox == snapshot && s.rev() == rev && !s.dirty);

    // A list that isn't all there is removes nobody.
    let partial = ContactsDownload { complete: false, ..everybody(account, vec![person("c-fay", "Fay", "fay@example.org")]) };
    assert_eq!(counts(&apply_contacts(&mut s, &partial).unwrap()), (1, 0, 0, 0, 0));
    assert_eq!(names(&s, account).len(), 4);
    // Somebody else's list, or nobody's, changes nothing.
    let snapshot = s.mailbox.clone();
    let stranger = ContactsDownload { email: "eve@example.org".into(), ..everybody(account, Vec::new()) };
    assert_eq!(
        refused(&mut s, "sync.applyContacts", json!({"download": stranger})),
        "this download was for another account, not for ada@example.org"
    );
    assert!(merge_contacts(&mut s.mailbox, &everybody(424_242, Vec::new())).is_err());
    assert!(s.mailbox == snapshot);
    // An empty list that is all there is: everybody from the server goes, the one that is
    // selected too, and nobody else; but one changed here (Ada's categories) is made again.
    let cy = names_of(&s, "Cy");
    run(&mut s, "people.select", json!({"id": cy}));
    assert_eq!(counts(&apply_contacts(&mut s, &everybody(account, Vec::new())).unwrap()), (0, 1, 3, 0, 0));
    assert!(names(&s, account) == ["Ada Lovelace"] && s.sel.contact.is_none());
    assert_eq!(s.mailbox.contact_changes.iter().map(|c| (c.contact, c.kind)).collect::<Vec<_>>(), [(kept.id, ContactChangeKind::Create)]);
    assert_eq!(own(&s), before);
    assert!(s.mailbox.clone().repair().is_empty());
}

/// #325: an event made in the account's calendar that its server wasn't given yet is the
/// owner's: forgetting the account keeps it, as the mailbox's own, in a calendar of the mailbox's
/// own though another account's calendar comes first in the list, and nothing of it waits to go.
#[test]
fn forgetting_an_account_keeps_what_was_made_here() {
    let (mut s, account) = session();
    let other = run(&mut s, "account.add", json!({"email": "bo@example.org", "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"}))["id"]
        .as_u64()
        .unwrap();
    apply_events(&mut s, &october(account, vec![remote("e-1", "Mine", at(2026, 10, 12, 13, 0), 30)])).unwrap();
    let theirs = EventsDownload { email: "bo@example.org".into(), ..october(other, vec![remote("e-1", "Theirs", at(2026, 10, 12, 13, 0), 30)]) };
    apply_events(&mut s, &theirs).unwrap();
    s.mailbox.calendars.sort_by_key(|c| c.origin.account != other);
    let server = s.mailbox.calendars.iter().find(|c| c.origin.account == account).map(|c| c.id).unwrap();
    let made = run(&mut s, "calendar.new", json!({"title": "Lunch", "start": "2026-10-16T12:00", "calendar": server}))["id"].as_u64().unwrap();
    assert_eq!(ops(&s, account).iter().map(|op| (op.kind, op.event)).collect::<Vec<_>>(), [(EventChangeKind::Create, made)]);

    assert_eq!(run(&mut s, "sync.forgetRemote", json!({"account": account})), json!({"events": 1, "contacts": 0, "calendars": 1}));
    let lunch = s.mailbox.event(made).unwrap();
    assert!(lunch.origin.is_local(), "{:?}", lunch.origin);
    assert!(s.mailbox.calendar(lunch.calendar).is_some_and(|c| c.origin.is_local()), "{:?}", s.mailbox.calendars);
    assert!(from_server(&s, account).is_empty() && !s.mailbox.event_changes.iter().any(|c| c.account == account));
    assert_eq!(titles(&s, other), ["Theirs"]);
    assert!(s.mailbox.clone().repair().is_empty());
}

#[test]
fn hostile_downloads_are_refused_or_cut_to_size() {
    let (mut s, account) = session();
    for junk in [
        json!(null),
        json!({}),
        json!({"download": null}),
        json!({"download": []}),
        json!({"download": "x"}),
        json!({"download": {"account": "one"}}),
        json!({"download": {"account": account, "events": {"id": "e"}, "contacts": 5}}),
        json!({"download": {"account": account, "from": 1e300, "to": "later", "events": [], "contacts": "x"}}),
        json!({"download": {"account": account, "events": [{"id": 5}], "contacts": [{"id": 5}]}}),
        json!({"download": {"account": account, "events": [{"id": "e", "start": "now"}], "contacts": [{"id": "c", "birthday": "soon"}]}}),
        json!({"download": {"account": account, "events": [{"id": "e", "kind": "weekly"}], "contacts": [{"id": "c", "emails": "x"}]}}),
        json!({"download": {"account": -1}}),
        json!({"download": {"account": 18446744073709551615u64, "complete": true}}),
        json!({"download": {"account": account, "email": "\u{0}"}}),
        json!({"download": {"account": account, "calendar": "x".repeat(5_000), "contacts": 7}}),
    ] {
        for command in ["sync.applyEvents", "sync.applyContacts", "sync.forgetRemote"] {
            let result = s.run(command, &junk);
            assert!(result.is_err(), "{command} {junk}: {result:?}");
            // What is said of it is short, whatever was sent.
            assert!(result.unwrap_err().to_string().chars().count() < 400, "{command} {junk}");
        }
    }
    let long = json!({"download": {"account": "x".repeat(100_000)}});
    assert!(s.run("sync.applyEvents", &long).unwrap_err().to_string().chars().count() < 400);
    assert!(from_server(&s, account).is_empty() && names(&s, account).is_empty());

    // What can be read is taken, cut to size, with nothing in it that isn't what it says.
    let odd = json!({"download": {
        "account": account, "complete": true, "from": i64::MIN, "to": i64::MAX,
        "events": [
            {"id": "e-1", "title": "\u{0}Tea\r\ntime", "start": i64::MAX, "end": i64::MIN, "allDay": true, "attendees": [{"address": {"email": "\r\n"}}, {"address": {"name": "Bo", "email": "bo@example.org\r\nBcc: eve@example.org"}}]},
            {"id": "e-2", "start": i64::MIN, "end": i64::MAX, "reminderMinutes": 4294967295u32, "organizer": {"name": "", "email": ""}},
            {"id": "e\u{0}3"}, {"id": ""}, {},
        ],
        "contacts": [
            {"id": "c-1", "displayName": "\u{0}Ada\r\nLovelace", "emails": [{"value": "ada@example.org\r\nBcc: eve@example.org"}, {"label": "\u{0}", "value": "ada@example.org"}], "birthday": {"year": 0, "month": 13, "day": 32}},
            {"id": "c-2", "first": "\u{202e}"}, {"id": "c 3", "first": "Cy"}, {},
        ],
    }});
    assert_eq!(counts(&run(&mut s, "sync.applyEvents", odd.clone())), (2, 0, 0, 0, 3));
    let tea = event_called(&s, account, "e-1");
    assert_eq!((tea.title.as_str(), tea.all_day, tea.start.date.year, tea.attendees.len()), ("Tea  time", true, 9999, 1));
    assert_eq!(tea.attendees[0].address, Address { name: "Bo".into(), email: String::new() });
    let early = event_called(&s, account, "e-2");
    assert_eq!((early.start.date.year, early.end.date.year, early.reminder_minutes, early.organizer.clone()), (1, 9999, Some(40_320), None));
    assert_eq!(counts(&run(&mut s, "sync.applyContacts", odd.clone())), (2, 0, 0, 0, 2));
    let ada = contact_called(&s, account, "c-1");
    assert_eq!((ada.display_name.as_str(), ada.emails.clone(), ada.birthday), ("Ada  Lovelace", vec![Labeled::new("", "ada@example.org")], None));
    assert!(s.mailbox.clone().repair().is_empty());
    // The same again is the same again.
    assert_eq!(counts(&run(&mut s, "sync.applyEvents", odd.clone())), (0, 0, 0, 2, 3));
    assert_eq!(counts(&run(&mut s, "sync.applyContacts", odd)), (0, 0, 0, 2, 2));

    // A file from elsewhere with the same server event twice: a download leaves one.
    let double = Event { id: 0, ..event_called(&s, account, "e-1") };
    let copy = s.mailbox.add_event(double).unwrap();
    let everything = EventsDownload {
        from: i64::MIN,
        to: i64::MAX,
        events: vec![RemoteEvent { all_day: true, ..remote("e-1", "Tea  time", i64::MAX, 0) }],
        ..october(account, Vec::new())
    };
    let merged = apply_events(&mut s, &everything).unwrap();
    assert_eq!((merged["removed"].as_u64(), from_server(&s, account).iter().filter(|e| e.origin.id == "e-1").count()), (Some(2), 1));
    assert!(s.mailbox.event(copy).is_some() != s.mailbox.event(tea.id).is_some());
}

/// An event with anything at all in it.
fn any_remote_event() -> impl Strategy<Value = RemoteEvent> {
    let who = (any::<String>(), "\\PC{0,12}(@example\\.org)?").prop_map(|(name, email)| Address { name, email });
    let people = proptest::collection::vec(
        (who.clone(), any::<bool>()).prop_map(|(address, optional)| Attendee { address, optional, ..Default::default() }),
        0..4,
    );
    let kind = prop_oneof![
        Just(RemoteEventKind::Single),
        Just(RemoteEventKind::Occurrence),
        Just(RemoteEventKind::Exception),
        Just(RemoteEventKind::SeriesMaster)
    ];
    let instant = prop_oneof![any::<i64>(), 1_700_000_000i64..1_900_000_000];
    (
        ("[a-e]{0,2}|\\PC{0,8}", any::<String>(), any::<String>(), instant.clone(), instant),
        (any::<bool>(), proptest::option::of(who), people, kind, proptest::option::of(any::<u32>())),
    )
        .prop_map(|((id, title, description, start, end), (all_day, organizer, attendees, kind, reminder_minutes))| RemoteEvent {
            change_key: title.clone(),
            series: id.clone(),
            id,
            title,
            description,
            start,
            end,
            all_day,
            organizer,
            attendees,
            kind,
            reminder_minutes,
            ..Default::default()
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn any_download_merges_without_panic_and_settles(
        events in proptest::collection::vec(any_remote_event(), 0..12),
        contacts in proptest::collection::vec(("[a-e]{0,2}|\\PC{0,8}", any::<String>(), "\\PC{0,12}(@example\\.org)?"), 0..12),
        complete in any::<bool>(),
        window in (any::<i64>(), any::<i64>()),
        offset in prop_oneof![Just(0i32), Just(-240), Just(840), any::<i32>()],
    ) {
        let (mut s, account) = session();
        let before = own(&s);
        let download = EventsDownload { from: window.0, to: window.1, complete, events, ..october(account, Vec::new()) };
        let merged = merge_events(&mut s.mailbox, &download, &|_| offset).unwrap();
        prop_assert_eq!(merged.added + merged.skipped, download.events.len());
        // What is there is consistent, and the events are where the server's events go.
        prop_assert!(s.mailbox.clone().repair().is_empty());
        for event in from_server(&s, account) {
            prop_assert!(event.end >= event.start && event.calendar == merged.calendar && !event.origin.id.is_empty());
        }
        // A second time adds nothing and changes nothing; it may remove only what a complete download leaves out.
        let again = merge_events(&mut s.mailbox, &download, &|_| offset).unwrap();
        prop_assert_eq!((again.added, again.updated, again.new_calendar), (0, 0, false));
        prop_assert_eq!(again.removed, 0);
        prop_assert_eq!(again.unchanged, merged.added);

        let people = ContactsDownload {
            complete,
            contacts: contacts.into_iter().map(|(id, name, email)| RemoteContact { id, display_name: name.clone(), notes: name, emails: vec![Labeled::new("", email)], ..Default::default() }).collect(),
            ..everybody(account, Vec::new())
        };
        let merged = merge_contacts(&mut s.mailbox, &people).unwrap();
        prop_assert_eq!(merged.added + merged.skipped, people.contacts.len());
        let again = merge_contacts(&mut s.mailbox, &people).unwrap();
        prop_assert_eq!((again.added, again.updated, again.removed, again.unchanged), (0, 0, 0, merged.added));
        // Nothing of the mailbox's own was touched by any of it.
        prop_assert_eq!(own(&s), before);
        prop_assert!(s.mailbox.clone().repair().is_empty());
    }
}

fn day(month: u8, day: u8) -> Date {
    Date::new(2026, month, day).unwrap()
}

/// A series as a server has it: it starts at `start` and repeats by `rule`.
fn master(id: &str, title: &str, start: Timestamp, minutes: i64, rule: Recurrence) -> RemoteEvent {
    let series_day = DateTime::from_timestamp(start, -240).date;
    RemoteEvent { kind: RemoteEventKind::SeriesMaster, recurrence: Some(rule), series_day: Some(series_day), ..remote(id, title, start, minutes) }
}

/// One occurrence of the series `of`, as the series has it.
fn instance(of: &str, title: &str, start: Timestamp, minutes: i64) -> RemoteEvent {
    let id = format!("{of}-{}", DateTime::from_timestamp(start, 0).date.iso());
    RemoteEvent { kind: RemoteEventKind::Occurrence, series: of.into(), original: Some(start), ..remote(&id, title, start, minutes) }
}

/// The stand-up: Monday, Wednesday and Friday at nine in the morning here (13:00 UTC), half an
/// hour, from Monday the 5th of October. With it: its occurrences on `days` of October.
fn standup(days: &[u8]) -> Vec<RemoteEvent> {
    let rule = Recurrence {
        by_day: vec![mailcraft_time::Weekday::Mon, mailcraft_time::Weekday::Wed, mailcraft_time::Weekday::Fri],
        ..Recurrence::every(Freq::Weekly)
    };
    let mut events: Vec<RemoteEvent> = days.iter().map(|d| instance("s-1", "Stand-up", at(2026, 10, *d, 13, 0), 30)).collect();
    events.push(master("s-1", "Stand-up", at(2026, 10, 5, 13, 0), 30, rule));
    events
}

/// The days of October on which the calendar shows an event with this title, with its hour.
fn shown(s: &Session, title: &str) -> Vec<(u8, u8)> {
    let mut on: Vec<(u8, u8)> = s
        .mailbox
        .events
        .values()
        .filter(|e| e.title == title)
        .flat_map(|e| e.occurrences(day(10, 1), day(10, 31)))
        .map(|o| (o.start.date.day, o.start.hour))
        .collect();
    on.sort();
    on
}

#[test]
fn a_series_is_one_event_that_repeats_and_skips_what_the_server_does_not_have() {
    let (mut s, account) = session();
    // The 16th was deleted on the server; the 21st was moved to eleven and renamed there.
    let mut events = standup(&[5, 7, 9, 12, 14, 19, 23, 26, 28, 30]);
    let late = RemoteEvent {
        id: "x-21".into(),
        kind: RemoteEventKind::Exception,
        original: Some(at(2026, 10, 21, 13, 0)),
        ..instance("s-1", "Stand-up (late)", at(2026, 10, 21, 15, 0), 30)
    };
    events.push(late.clone());
    let download = october(account, events);
    assert_eq!(counts(&apply_events(&mut s, &download).unwrap()), (2, 0, 0, 0, 0));
    // One event for the series, with its rule; and one for the day that was changed.
    let series = event_called(&s, account, "s-1");
    assert_eq!(series.recurrence.as_ref().map(|r| r.describe(series.start.date)), Some("Every week on Monday, Wednesday, Friday".to_string()));
    assert_eq!((series.start, series.end), (clock(2026, 10, 5, 9, 0), clock(2026, 10, 5, 9, 30)));
    assert_eq!(series.exceptions, [day(10, 16), day(10, 21)]);
    let changed = event_called(&s, account, "x-21");
    assert_eq!((changed.origin.series.as_str(), changed.origin.occurrence, changed.recurrence.is_some()), ("s-1", Some(day(10, 21)), false));
    assert_eq!(from_server(&s, account).len(), 2);
    // What the calendar shows is what the server has: every day but the 16th, the 21st at eleven.
    let nine: Vec<(u8, u8)> = [5, 7, 9, 12, 14, 19, 23, 26, 28, 30].into_iter().map(|d| (d, 9)).collect();
    assert_eq!(shown(&s, "Stand-up"), nine);
    assert_eq!(shown(&s, "Stand-up (late)"), [(21, 11)]);
    // Doing it again changes nothing.
    assert_eq!(counts(&apply_events(&mut s, &download).unwrap()), (0, 0, 0, 2, 0));

    // The 16th is back on the server, the 21st is as the series has it again, the 30th is gone,
    // and the series was renamed: the same two events here become one, changed.
    let mut events = standup(&[5, 7, 9, 12, 14, 16, 19, 21, 23, 26, 28]);
    events.last_mut().unwrap().title = "Daily".into();
    events.last_mut().unwrap().change_key = "ck-2".into();
    let merged = apply_events(&mut s, &october(account, events)).unwrap();
    assert_eq!(counts(&merged), (0, 1, 1, 0, 0));
    let renamed = event_called(&s, account, "s-1");
    assert_eq!((renamed.id, renamed.title.as_str(), renamed.exceptions.as_slice()), (series.id, "Daily", &[day(10, 30)][..]));
    assert_eq!(from_server(&s, account).len(), 1);

    // November says nothing about October: what October skips stays, and what November skips is added.
    let rule = renamed.recurrence.clone().unwrap();
    let mut november: Vec<RemoteEvent> = [2u8, 4, 6, 9, 13].iter().map(|d| instance("s-1", "Daily", at(2026, 11, *d, 14, 0), 30)).collect();
    november.push(RemoteEvent { change_key: "ck-2".into(), ..master("s-1", "Daily", at(2026, 10, 5, 13, 0), 30, rule.clone()) });
    let stretch = EventsDownload { from: at(2026, 11, 1, 0, 0), to: at(2026, 11, 15, 0, 0), ..october(account, november.clone()) };
    apply_events(&mut s, &stretch).unwrap();
    // (Nine o'clock is 14:00 UTC once the clocks have gone back, but this session's zone is fixed:
    // those occurrences are an hour off the series here, and are kept as what they are.)
    let kept = event_called(&s, account, "s-1");
    assert!(kept.exceptions.contains(&day(10, 30)) && kept.exceptions.contains(&day(11, 11)), "{:?}", kept.exceptions);
    let off: Vec<_> =
        from_server(&s, account).into_iter().filter(|e| e.origin.occurrence.is_some()).map(|e| (e.start.date.day, e.start.hour)).collect();
    assert_eq!(off, [(2, 10), (4, 10), (6, 10), (9, 10), (13, 10)]);
    assert!(off.iter().all(|(d, _)| kept.exceptions.contains(&day(11, *d))));

    // A download that isn't complete takes nothing away: neither events nor days.
    let partial = EventsDownload { complete: false, ..october(account, standup(&[5])) };
    let before = event_called(&s, account, "s-1").exceptions.clone();
    apply_events(&mut s, &partial).unwrap();
    assert_eq!((event_called(&s, account, "s-1").exceptions, event_called(&s, account, "s-1").title.as_str()), (before, "Stand-up"));

    // The series can't be asked for just now, though its occurrences come: it stays as it is,
    // and they are not taken for events of their own.
    let events = from_server(&s, account).len();
    let without: Vec<RemoteEvent> = standup(&[5, 7, 9]).into_iter().filter(|e| e.kind != RemoteEventKind::SeriesMaster).collect();
    apply_events(&mut s, &EventsDownload { complete: false, ..october(account, without) }).unwrap();
    assert_eq!(from_server(&s, account).len(), events);

    // Its rule is changed to one that can't be said here: the series goes, and its occurrences
    // are events of their own, as they were before series came as series.
    let mut ruleless = standup(&[5, 7]);
    ruleless.last_mut().unwrap().recurrence = None;
    apply_events(&mut s, &october(account, ruleless)).unwrap();
    assert!(from_server(&s, account).iter().all(|e| e.recurrence.is_none()));
    assert_eq!(shown(&s, "Stand-up"), [(5, 9), (7, 9)]);
    // And back: the loose ones are the series' own again.
    apply_events(&mut s, &october(account, standup(&[5, 7]))).unwrap();
    assert_eq!(shown(&s, "Stand-up"), [(5, 9), (7, 9)]);
    assert_eq!(from_server(&s, account).iter().filter(|e| e.title == "Stand-up").count(), 1);

    // The server says the series is gone: it goes, with what was kept of its occurrences.
    apply_events(&mut s, &EventsDownload { gone: vec!["s-1".into(), "two words".into()], ..october(account, Vec::new()) }).unwrap();
    assert!(from_server(&s, account).iter().all(|e| e.origin.id != "s-1" && e.origin.series != "s-1"));
    assert!(s.mailbox.clone().repair().is_empty());
}

/// A session whose account's server has a meeting the owner called, "m-1" (Bo and Cy are
/// invited), and one Bo called, "g-1" (the owner and Cy are invited). With the account and the
/// two events' ids here.
fn meetings() -> (Session, Id, Id, Id) {
    let (mut s, account) = session();
    let invite = |name: &str, email: &str| Attendee { address: Address::new(name, email), ..Default::default() };
    let own = RemoteEvent {
        organizer: Some(Address::new("Ada", "ada@example.org")),
        attendees: vec![invite("Bo", "bo@example.org"), invite("Cy", "cy@example.org")],
        is_organizer: Some(true),
        ..remote("m-1", "Planning", at(2026, 10, 12, 13, 0), 60)
    };
    let theirs = RemoteEvent {
        organizer: Some(Address::new("Bo", "bo@example.org")),
        attendees: vec![invite("Ada", "ada@example.org"), invite("Cy", "cy@example.org")],
        is_organizer: Some(false),
        ..remote("g-1", "Board", at(2026, 10, 13, 13, 0), 60)
    };
    apply_events(&mut s, &october(account, vec![own, theirs])).unwrap();
    let (own, theirs) = (event_called(&s, account, "m-1").id, event_called(&s, account, "g-1").id);
    (s, account, own, theirs)
}

#[test]
fn nobody_is_written_to_unless_the_owner_says_so() {
    let (mut s, account, own, _) = meetings();
    let snapshot = s.mailbox.clone();
    let update = "2 people are invited to this meeting, and changing it makes the account's server send them an update by mail. Nothing was changed. Say that this is meant with \"send\": true.";
    let cancel = "2 people are invited to this meeting, and deleting it makes the account's server send them a cancellation by mail. Nothing was changed. Say that this is meant with \"send\": true.";
    // Everything the people invited would hear of is refused without the word, and with a no.
    for (command, params, why) in [
        ("calendar.move", json!({"id": own, "start": "2026-10-12T10:00"}), update),
        ("calendar.move", json!({"id": own, "start": "2026-10-12T10:00", "send": false}), update),
        ("calendar.edit", json!({"id": own, "title": "Planning, again"}), update),
        ("calendar.edit", json!({"id": own, "attendees": "bo@example.org"}), update),
        ("calendar.edit", json!({"id": own, "recurrence": {"freq": "weekly"}, "send": "yes"}), update),
        ("calendar.private", json!({"id": own}), update),
        ("calendar.delete", json!({"id": own}), cancel),
        ("calendar.delete", json!({"id": own, "confirmed": true}), cancel),
    ] {
        assert_eq!(refused(&mut s, command, params.clone()), why, "{command} {params}");
        assert!(s.mailbox == snapshot, "{command} {params}");
    }
    // How it shows in the owner's own calendar is nobody else's business: no word is needed,
    // and none of it is anything the people invited are told.
    run(&mut s, "calendar.showAs", json!({"id": own, "value": "tentative"}));
    run(&mut s, "calendar.reminder", json!({"id": own, "minutes": 5}));
    run(&mut s, "calendar.categorize", json!({"id": own, "category": "Blue category"}));
    assert!(!s.mailbox.event_changes[0].send);
    push_done(&mut s, account);

    // With the word: the change goes, and carries the owner's yes.
    run(&mut s, "calendar.move", json!({"id": own, "start": "2026-10-12T10:00", "send": true}));
    assert!(s.mailbox.event_changes[0].send);
    run(&mut s, "calendar.edit", json!({"id": own, "attendees": "bo@example.org; cy@example.org", "optional": "dee@example.org", "send": true}));
    let told = ops(&s, account);
    assert_eq!(told.len(), 1);
    let people: Vec<_> = told[0].fields.attendees.clone().unwrap().into_iter().map(|a| (a.address.email, a.optional, a.response)).collect();
    assert_eq!(
        people,
        [
            ("bo@example.org".to_string(), false, Response::None),
            ("cy@example.org".to_string(), false, Response::None),
            ("dee@example.org".to_string(), true, Response::None)
        ]
    );
    assert!(told[0].fields.time.is_some() && !told[0].cancel);
    // A mailbox file that says a change is to go, and not that the owner said yes: it doesn't go.
    let noted = s.mailbox.event_changes.clone();
    s.mailbox.event_changes[0].send = false;
    assert!(ops(&s, account).is_empty());
    assert_eq!(events_waiting(&s, account).total, 0);
    s.mailbox.event_changes = noted;
    push_done(&mut s, account);

    // Who answered what comes with every download, and is nothing to send back.
    let answered = |response: Response| Attendee { address: Address::new("Bo", "bo@example.org"), optional: false, response };
    let mut now = RemoteEvent {
        organizer: Some(Address::new("Ada", "ada@example.org")),
        attendees: vec![answered(Response::Declined)],
        is_organizer: Some(true),
        change_key: "ck-3".into(),
        // (As it was sent: an hour later, and tentative.)
        show_as: ShowAs::Tentative,
        ..remote("m-1", "Planning", at(2026, 10, 12, 14, 0), 60)
    };
    apply_events(&mut s, &october(account, vec![now.clone()])).unwrap();
    assert_eq!(s.mailbox.event(own).unwrap().attendees, [answered(Response::Declined)]);
    now.attendees = vec![answered(Response::Accepted)];
    now.change_key = "ck-4".into();
    apply_events(&mut s, &october(account, vec![now])).unwrap();
    assert_eq!(s.mailbox.event(own).unwrap().attendees, [answered(Response::Accepted)]);
    assert!(s.mailbox.event_changes.is_empty());

    // Called off, with a note for the people invited.
    run(&mut s, "calendar.delete", json!({"id": own, "send": true, "comment": " Sorry,\r\nsomething came up. "}));
    let told = ops(&s, account);
    assert_eq!(told.len(), 1);
    assert_eq!(
        (told[0].kind, told[0].remote.as_str(), told[0].cancel, told[0].comment.as_str()),
        (EventChangeKind::Delete, "m-1", true, "Sorry,\nsomething came up.")
    );
    // The server won't: it is back, and says so.
    let applied = push_said(&mut s, account, EventResult::Refused, "no");
    assert_eq!(applied.messages, ["The server wouldn't delete \"Planning\" (no). It is back in the calendar."]);
    assert!(s.mailbox.event(own).is_some());

    // A meeting made here that was taken back while it was on its way is not deleted on the
    // server behind the owner's back (that would be a cancellation in everybody's mail).
    let made = run(&mut s, "calendar.newMeeting", json!({"title": "Sync", "start": "2026-10-15T10:00", "attendees": "bo@example.org", "send": true}));
    let upload = event_upload(&s, account).unwrap();
    assert!(s.undo());
    assert!(s.mailbox.event(made["id"].as_u64().unwrap()).is_none());
    let applied = apply_event_outcomes(&mut s, &all_done(&upload)).unwrap();
    assert!(s.mailbox.event_changes.is_empty() && ops(&s, account).is_empty());
    assert_eq!(applied.messages.len(), 1);
    assert!(applied.messages[0].starts_with("The invitations to \"Sync\" were already sent"), "{}", applied.messages[0]);
}

#[test]
fn an_invitation_is_answered_on_the_server() {
    let (mut s, account, own, theirs) = meetings();
    // The owner's own meeting has nobody to answer.
    assert_eq!(
        refused(&mut s, "calendar.respond", json!({"id": own, "response": "accept"})),
        "You organize this meeting, so there is nobody to send an answer to."
    );
    // Accepted, and the organizer told, with a note.
    let answer = run(&mut s, "calendar.respond", json!({"id": theirs, "response": "accept", "send": true, "comment": "See you there"}));
    assert_eq!((answer["response"].as_str(), answer["sent"].as_bool()), (Some("accepted"), Some(true)));
    let event = s.mailbox.event(theirs).unwrap().clone();
    assert_eq!((event.attendees[0].response, event.attendees[1].response, event.show_as), (Response::Accepted, Response::None, ShowAs::Busy));
    let told = ops(&s, account);
    assert_eq!(told.len(), 1);
    assert_eq!(
        (told[0].kind, told[0].remote.as_str(), told[0].response, told[0].send, told[0].comment.as_str()),
        (EventChangeKind::Respond, "g-1", Response::Accepted, true, "See you there")
    );
    // Until the server has heard, a download leaves the answer as it is here.
    apply_events(&mut s, &october(account, vec![remote("g-1", "Board", at(2026, 10, 13, 13, 0), 60)])).unwrap();
    assert_eq!(s.mailbox.event(theirs).unwrap().attendees.len(), 2);
    push_done(&mut s, account);
    assert!(s.mailbox.event_changes.is_empty());

    // Tentatively, and nobody told: that is what is meant when nothing is said about telling.
    let answer = run(&mut s, "calendar.respond", json!({"id": theirs, "response": "tentative", "comment": "not sent"}));
    assert_eq!(answer["sent"], false);
    assert_eq!(s.mailbox.event(theirs).unwrap().show_as, ShowAs::Tentative);
    let told = ops(&s, account);
    assert_eq!((told[0].response, told[0].send), (Response::Tentative, false));
    push_done(&mut s, account);

    // Declined: it is taken out of the calendar, and a download doesn't bring it back meanwhile.
    run(&mut s, "calendar.respond", json!({"id": theirs, "response": "decline", "send": true}));
    assert!(s.mailbox.event(theirs).is_none());
    let board = RemoteEvent {
        organizer: Some(Address::new("Bo", "bo@example.org")),
        is_organizer: Some(false),
        ..remote("g-1", "Board", at(2026, 10, 13, 13, 0), 60)
    };
    apply_events(&mut s, &october(account, vec![board.clone()])).unwrap();
    assert!(from_server(&s, account).iter().all(|e| e.origin.id != "g-1"));
    // The server won't take the answer: the meeting is back as it was.
    let applied = push_said(&mut s, account, EventResult::Refused, "no");
    assert_eq!(applied.messages, ["The server wouldn't take your answer to \"Board\" (no). It was put back as it was."]);
    assert_eq!(s.mailbox.event(theirs).map(|e| e.show_as), Some(ShowAs::Tentative));

    // Deleting an invitation: only the owner's copy (nobody is told anything), or declining it
    // (and the organizer is told, or not).
    run(&mut s, "calendar.delete", json!({"id": theirs}));
    let told = ops(&s, account);
    assert_eq!((told[0].kind, told[0].cancel, told[0].response), (EventChangeKind::Delete, false, Response::None));
    assert!(s.undo());
    run(&mut s, "calendar.delete", json!({"id": theirs, "decline": true, "send": true, "comment": "Can't make it"}));
    let told = ops(&s, account);
    assert_eq!(
        (told[0].kind, told[0].response, told[0].send, told[0].comment.as_str()),
        (EventChangeKind::Respond, Response::Declined, true, "Can't make it")
    );
    assert!(s.undo());
    run(&mut s, "calendar.delete", json!({"id": theirs, "decline": true}));
    assert_eq!(ops(&s, account).iter().map(|op| (op.response, op.send)).collect::<Vec<_>>(), [(Response::Declined, false)]);
    push_done(&mut s, account);
    assert!(s.mailbox.event_changes.is_empty() && s.mailbox.event(theirs).is_none());
    // An answer that isn't one is no answer.
    apply_events(&mut s, &october(account, vec![board])).unwrap();
    let back = event_called(&s, account, "g-1").id;
    assert!(matches!(s.run("calendar.respond", &json!({"id": back, "response": "maybe"})), Err(CmdError::Params(_))));
}

/// #1050: a download puts the owner's own events that an earlier `.ics` import left in a
/// server's calendar into one on this computer, and nothing that is on its way to the server.
#[test]
fn a_download_rehomes_only_strays_never_what_is_on_its_way_to_the_server() {
    let (mut s, account, _, _, server) = served();
    let october_again = |extra: Vec<RemoteEvent>| {
        let mut events = vec![remote("e-1", "Budget review", at(2026, 10, 12, 13, 0), 60), remote("e-2", "Dentist", at(2026, 10, 13, 18, 0), 30)];
        events.extend(extra);
        october(account, events)
    };
    let in_server = |s: &Session, id: Id| s.mailbox.event(id).map(|e| e.calendar) == Some(server);
    let creating = |s: &Session, id: Id| s.mailbox.event_changes.iter().any(|change| change.event == id && change.kind == EventChangeKind::Create);

    // (a) A new appointment in the account's calendar, with a download before it is sent.
    let made = run(&mut s, "calendar.new", json!({"title": "Planning", "start": "2026-10-20T10:00", "end": "2026-10-20T11:00", "calendar": server}));
    let made = made["id"].as_u64().unwrap();
    assert_eq!(s.mailbox.event(made).unwrap().origin.account, account);
    // (d) One of the mailbox's own moved into the account's calendar, not sent yet either.
    let local = s.mailbox.calendars.iter().find(|c| c.origin.is_local()).map(|c| c.id).unwrap();
    let mine = run(&mut s, "calendar.new", json!({"title": "Haircut", "start": "2026-10-21T10:00", "end": "2026-10-21T11:00", "calendar": local}));
    let mine = mine["id"].as_u64().unwrap();
    run(&mut s, "calendar.edit", json!({"id": mine, "calendar": server}));
    assert!(creating(&s, made) && creating(&s, mine));
    // (c) A stray: the owner's own, in the server's calendar, that nothing will ever send.
    let hour = |day: u8, hour: u8| (clock(2026, 10, day, hour, 0), clock(2026, 10, day, hour + 1, 0));
    let (start, end) = hour(16, 10);
    let stray = s.mailbox.add_event(Event { title: "Grocery delivery".into(), calendar: server, start, end, ..Default::default() }).unwrap();
    let changes = s.mailbox.event_changes.clone();
    let (tasks, contacts) = (s.mailbox.tasks.clone(), s.mailbox.contacts.clone());

    apply_events(&mut s, &october_again(vec![])).unwrap();
    assert!(in_server(&s, made) && in_server(&s, mine), "what is on its way stays in the account's calendar");
    assert_eq!(s.mailbox.event_changes, changes, "and is still to be sent, as it was");
    let home = s.mailbox.event(stray).unwrap().calendar;
    assert!(home != server && s.mailbox.calendar(home).is_some_and(|c| c.origin.is_local()));
    assert!(super::stays_here(&s.mailbox, stray) && s.mailbox.event(stray).unwrap().origin.is_local());
    // Only events: to-dos and contacts are as they were.
    assert!(s.mailbox.tasks == tasks && s.mailbox.contacts == contacts);

    // (b) Once the server has them and a download shows them, they stay where they are too.
    push_done(&mut s, account);
    let there: Vec<RemoteEvent> = [made, mine]
        .iter()
        .filter_map(|id| s.mailbox.event(*id))
        .map(|e| RemoteEvent {
            id: e.origin.id.clone(),
            change_key: "ck-new".into(),
            title: e.title.clone(),
            start: e.start.to_timestamp(-240),
            end: e.end.to_timestamp(-240),
            ..Default::default()
        })
        .collect();
    assert!(there.len() == 2 && there.iter().all(|e| !e.id.is_empty()));
    apply_events(&mut s, &october_again(there)).unwrap();
    assert!(in_server(&s, made) && in_server(&s, mine));
    assert!([made, mine].iter().all(|id| s.mailbox.event(*id).is_some_and(|e| e.origin.account == account && !e.origin.id.is_empty())));
    assert!(!creating(&s, made) && !creating(&s, mine));
}
