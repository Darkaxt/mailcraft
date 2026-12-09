// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #70: an appointment moved between the owner's calendar and a shared mailbox's (or one opened
//! by address): made in the target's mailbox first, the original deleted at its own only once the
//! copy has been seen; a meeting stays where it is; nothing is lost when either half fails.

use mailcraft_model::remote::{
    CalendarsDownload, EventChangeKind, EventOp, EventOutcome, EventResult, EventsDownload, EventsUpload, EventsUploaded, RemoteCalendar, RemoteEvent,
};
use mailcraft_model::{CalendarOwner, Event, Id, Rights};
use serde_json::json;

use super::{apply_calendars, apply_event_outcomes, apply_events, event_upload, events_waiting};
use crate::Session;

const NOW: i64 = 1_791_993_600;
const OWNER: &str = "owner@example.org";
const SHARED: &str = "support@example.org";
const OTHER: &str = "help@example.org";

struct Setup {
    s: Session,
    owner: Id,
    shared: Id,
    own_main: Id,
    shared_main: Id,
}

fn calendars_of(account: Id, email: &str, rights: Rights) -> CalendarsDownload {
    let owner = Some(CalendarOwner { address: email.into(), name: "Someone".into() });
    let all = vec![
        RemoteCalendar { id: "main".into(), name: "Calendar".into(), main: true, rights, owner: owner.clone(), ..Default::default() },
        RemoteCalendar { id: "rota".into(), name: "Rota".into(), rights: Rights::Read, owner, ..Default::default() },
    ];
    CalendarsDownload { account, email: email.into(), complete: true, calendars: all, ..Default::default() }
}

fn download(account: Id, email: &str, calendar: &str, events: Vec<RemoteEvent>) -> EventsDownload {
    EventsDownload {
        account,
        email: email.into(),
        calendar: calendar.into(),
        from: NOW - 86_400,
        to: NOW + 7 * 86_400,
        complete: true,
        events,
        ..Default::default()
    }
}

fn event(id: &str, title: &str, start: i64) -> RemoteEvent {
    RemoteEvent {
        id: id.into(),
        change_key: format!("ck-{id}"),
        title: title.into(),
        start,
        end: start + 3_600,
        is_organizer: Some(true),
        ..Default::default()
    }
}

/// The owner's account with an appointment, a shared mailbox (edit rights) with one.
fn setup() -> Setup {
    let mut s = Session::at(mailcraft_model::Mailbox::with_local_account("", ""), NOW, 0);
    let owner = s.run("account.add", &json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    apply_calendars(&mut s, &calendars_of(owner, OWNER, Rights::Edit)).unwrap();
    let shared = s.run("account.addSharedMailbox", &json!({"address": SHARED})).unwrap()["id"].as_u64().unwrap();
    apply_calendars(&mut s, &calendars_of(shared, SHARED, Rights::Edit)).unwrap();
    apply_events(&mut s, &download(owner, OWNER, "", vec![event("mine", "Mine", NOW + 600)])).unwrap();
    apply_events(&mut s, &download(shared, SHARED, "", vec![event("theirs", "Theirs", NOW + 7_200)])).unwrap();
    let main = |account: Id| s.mailbox.calendars.iter().find(|c| c.origin.account == account && c.origin.id.is_empty()).map(|c| c.id).unwrap();
    let (own_main, shared_main) = (main(owner), main(shared));
    Setup { s, owner, shared, own_main, shared_main }
}

fn titled(s: &Session, title: &str) -> Event {
    s.mailbox.events.values().find(|e| e.title == title).map(|e| e.as_ref().clone()).unwrap_or_else(|| panic!("no {title}"))
}

fn count(s: &Session, title: &str) -> usize {
    s.mailbox.events.values().filter(|e| e.title == title).count()
}

fn ops(s: &Session, account: Id) -> Vec<EventOp> {
    event_upload(s, account).unwrap().ops
}

/// What the server said to everything in `upload`: a new event is `made-` and its number here.
fn said(upload: &EventsUpload, result: EventResult, error: &str) -> EventsUploaded {
    let outcome = |op: &EventOp| EventOutcome {
        op: op.clone(),
        result,
        remote: match (result, op.kind) {
            (EventResult::Done, EventChangeKind::Create) => format!("made-{}", op.event),
            (EventResult::Done, _) => op.remote.clone(),
            _ => String::new(),
        },
        change_key: if result == EventResult::Done { "ck-new".into() } else { String::new() },
        error: error.into(),
        ..Default::default()
    };
    EventsUploaded { account: upload.account, email: upload.email.clone(), outcomes: upload.ops.iter().map(outcome).collect(), ..Default::default() }
}

fn kinds(s: &Session) -> Vec<(EventChangeKind, Id)> {
    s.mailbox.event_changes.iter().map(|c| (c.kind, c.account)).collect()
}

#[test]
fn an_appointment_goes_into_a_shared_mailbox_copy_first_and_the_original_only_when_the_copy_is_seen() {
    let Setup { mut s, owner, shared, shared_main, own_main } = setup();
    let mine = titled(&s, "Mine");
    let done = s.run("calendar.edit", &json!({"id": mine.id, "calendar": shared_main})).unwrap();
    assert_eq!(done, json!({"id": mine.id, "moved": true}));
    let here = s.mailbox.event(mine.id).unwrap();
    assert_eq!((here.calendar, here.origin.account, here.origin.id.as_str()), (shared_main, shared, ""));
    assert_eq!(kinds(&s), [(EventChangeKind::Create, shared)]);
    // Made at the shared mailbox's address; the owner's own server hears nothing yet.
    let upload = event_upload(&s, shared).unwrap();
    assert_eq!((upload.email.as_str(), upload.ops.len(), upload.ops[0].kind), (SHARED, 1, EventChangeKind::Create));
    assert!(ops(&s, owner).is_empty());
    // The original, still on the owner's server, doesn't come back as a second one.
    apply_events(&mut s, &download(owner, OWNER, "", vec![event("mine", "Mine", NOW + 600)])).unwrap();
    assert_eq!(count(&s, "Mine"), 1);
    // The server says it made it: the original still stays, and is not deleted on that word.
    apply_event_outcomes(&mut s, &said(&upload, EventResult::Done, "")).unwrap();
    assert_eq!(kinds(&s), [(EventChangeKind::Delete, owner)]);
    assert!(ops(&s, owner).is_empty() && ops(&s, shared).is_empty());
    assert_eq!((events_waiting(&s, owner).due, events_waiting(&s, owner).total), (0, 1));
    // A look at the owner's calendar still shows the original, which is still left out.
    apply_events(&mut s, &download(owner, OWNER, "", vec![event("mine", "Mine", NOW + 600)])).unwrap();
    assert_eq!(count(&s, "Mine"), 1);
    // The copy is there, in the shared mailbox's calendar: now the original goes, at its own.
    let copy = format!("made-{}", mine.id);
    let seen = vec![event("theirs", "Theirs", NOW + 7_200), RemoteEvent { change_key: "ck-new".into(), ..event(&copy, "Mine", NOW + 600) }];
    apply_events(&mut s, &download(shared, SHARED, "", seen)).unwrap();
    let upload = event_upload(&s, owner).unwrap();
    assert_eq!(upload.email, OWNER);
    assert_eq!(
        upload.ops.iter().map(|op| (op.kind, op.remote.as_str(), op.calendar.as_str())).collect::<Vec<_>>(),
        [(EventChangeKind::Delete, "mine", "")]
    );
    assert!(ops(&s, shared).is_empty(), "nothing more is told to the shared mailbox");
    apply_event_outcomes(&mut s, &said(&upload, EventResult::Done, "")).unwrap();
    assert!(s.mailbox.event_changes.is_empty());
    // A look from before the deletion doesn't bring the original back as a second one.
    apply_events(&mut s, &download(owner, OWNER, "", vec![event("mine", "Mine", NOW + 600)])).unwrap();
    assert_eq!(count(&s, "Mine"), 1);
    apply_events(&mut s, &download(owner, OWNER, "", Vec::new())).unwrap();
    assert_eq!(s.mailbox.events.values().filter(|e| e.title == "Mine").map(|e| e.calendar).collect::<Vec<_>>(), [shared_main]);
    assert!(s.mailbox.event_checks.is_empty() && s.mailbox.clone().repair().is_empty());
    let _ = own_main;
}

#[test]
fn an_appointment_comes_out_of_a_shared_mailbox_into_the_owners_calendar_and_between_two_shared_ones() {
    let Setup { mut s, owner, shared, own_main, .. } = setup();
    let theirs = titled(&s, "Theirs");
    s.run("calendar.edit", &json!({"id": theirs.id, "calendar": own_main})).unwrap();
    assert_eq!(kinds(&s), [(EventChangeKind::Create, owner)]);
    // Made at the owner's own server; the shared mailbox hears nothing until the copy is seen.
    let upload = event_upload(&s, owner).unwrap();
    assert_eq!((upload.email.as_str(), upload.ops[0].kind), (OWNER, EventChangeKind::Create));
    assert!(ops(&s, shared).is_empty());
    apply_event_outcomes(&mut s, &said(&upload, EventResult::Done, "")).unwrap();
    let copy = format!("made-{}", theirs.id);
    apply_events(&mut s, &download(owner, OWNER, "", vec![event("mine", "Mine", NOW + 600), event(&copy, "Theirs", NOW + 7_200)])).unwrap();
    // The original is deleted at the shared mailbox's own address.
    let upload = event_upload(&s, shared).unwrap();
    assert_eq!(
        (upload.email.as_str(), upload.ops.iter().map(|op| (op.kind, op.remote.as_str())).collect::<Vec<_>>()),
        (SHARED, vec![(EventChangeKind::Delete, "theirs")])
    );
    assert!(ops(&s, owner).is_empty());
    apply_event_outcomes(&mut s, &said(&upload, EventResult::Done, "")).unwrap();
    assert!(s.mailbox.event_changes.is_empty());

    // Between two shared mailboxes: made in the second, deleted in the first.
    let other = s.run("account.addSharedMailbox", &json!({"address": OTHER})).unwrap()["id"].as_u64().unwrap();
    apply_calendars(&mut s, &calendars_of(other, OTHER, Rights::Edit)).unwrap();
    let other_main = s.mailbox.calendars.iter().find(|c| c.origin.account == other && c.origin.id.is_empty()).map(|c| c.id).unwrap();
    apply_events(&mut s, &download(shared, SHARED, "", vec![event("again", "Again", NOW + 9_000)])).unwrap();
    let again = titled(&s, "Again");
    s.run("calendar.edit", &json!({"id": again.id, "calendar": other_main})).unwrap();
    assert_eq!(kinds(&s), [(EventChangeKind::Create, other)]);
    assert_eq!(event_upload(&s, other).unwrap().email, OTHER);
    assert!(ops(&s, shared).is_empty() && ops(&s, owner).is_empty());
}
