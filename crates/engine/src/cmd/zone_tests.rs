// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Time zones through the engine: a mailbox from before zones were kept, a computer that is
//! carried to another zone, invitations from elsewhere, and what a server is and is not told.

use mailcraft_model::remote::{EventChangeKind, EventsDownload, RemoteEvent, RemoteEventKind};
use mailcraft_model::{Event, Freq, Id, Mailbox, Recurrence};
use mailcraft_time::{Date, DateTime, Timestamp, Weekday, Zone};
use serde_json::{Value, json};

use super::remote::{apply_events, event_upload, events_waiting};
use super::view::due_reminders;
use crate::Session;

fn zone(name: &str) -> Zone {
    Zone::named(name).unwrap()
}

fn clock(y: i32, m: u8, d: u8, h: u8, min: u8) -> DateTime {
    DateTime::new(Date::new(y, m, d).unwrap(), h, min, 0).unwrap()
}

/// An instant, by the clock in UTC.
fn at(y: i32, m: u8, d: u8, h: u8, min: u8) -> Timestamp {
    clock(y, m, d, h, min).to_timestamp(0)
}

/// Monday 2026-10-12, 15:00 UTC: ten in the morning in Chicago, four in the afternoon in London.
const NOW: Timestamp = 1_791_817_200;

/// A calendar of the mailbox's own, which no server keeps.
fn own_calendar(s: &mut Session) -> Id {
    match s.mailbox.calendars.iter().find(|c| c.origin.is_local()) {
        Some(calendar) => calendar.id,
        None => run(s, "calendar.addCalendar", json!({"name": "On this computer"}))["id"].as_u64().unwrap(),
    }
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// A mailbox as one written before zones were kept: an account that signs in with Microsoft and
/// its calendar as a download left it (a meeting, a whole-day event, a weekly series with a day
/// skipped), an appointment of the owner's own, and a change to the meeting that waits to be
/// sent. Its times are Chicago's, where it was written, and it says nothing of zones.
fn old_mailbox() -> (Mailbox, Id) {
    let chicago = zone("America/Chicago");
    let mut s = Session::in_zone(Mailbox::with_local_account("", ""), NOW, chicago);
    let account =
        run(&mut s, "account.add", json!({"email": "ada@example.org", "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"}))["id"]
            .as_u64()
            .unwrap();
    apply_events(&mut s, &october(account, as_the_server_has_it(false))).unwrap();
    let meeting = s.mailbox.events.values().find(|e| e.origin.id == "meeting").unwrap().id;
    run(&mut s, "calendar.move", json!({"id": meeting, "start": "2026-10-13T10:00"}));
    let own = own_calendar(&mut s);
    run(&mut s, "calendar.new", json!({"title": "Dentist", "start": "2026-10-15T16:30", "end": "2026-10-15T17:30", "calendar": own}));
    assert_eq!(s.mailbox.event_changes.len(), 1);
    // As the file had it: no zone anywhere.
    let mut mailbox = s.mailbox.clone();
    mailbox.zone.clear();
    for event in mailbox.events.values_mut() {
        let event = std::sync::Arc::make_mut(event);
        (event.start_zone, event.end_zone) = (String::new(), String::new());
    }
    let text = serde_json::to_string(&mailbox).unwrap();
    assert!(!text.to_lowercase().contains("zone"), "{text}");
    (serde_json::from_str(&text).unwrap(), account)
}

/// What the server has in October 2026. `zones`: whether it says which zones the events were
/// made in (a server that has always been asked for them does).
fn as_the_server_has_it(zones: bool) -> Vec<RemoteEvent> {
    let named = |name: &str| if zones { name.to_string() } else { String::new() };
    let rule = Recurrence { by_day: vec![Weekday::Mon], ..Recurrence::every(Freq::Weekly) };
    vec![
        // Tuesday at nine in Chicago.
        RemoteEvent {
            id: "meeting".into(),
            change_key: "ck-1".into(),
            title: "Review".into(),
            start: at(2026, 10, 13, 14, 0),
            end: at(2026, 10, 13, 15, 0),
            start_zone: named("Central Standard Time"),
            end_zone: named("Central Standard Time"),
            reminder_minutes: Some(15),
            ..Default::default()
        },
        RemoteEvent {
            id: "day".into(),
            change_key: "ck-1".into(),
            title: "Holiday".into(),
            start: at(2026, 10, 14, 0, 0),
            end: at(2026, 10, 15, 0, 0),
            all_day: true,
            ..Default::default()
        },
        // Mondays at half past ten at night in Chicago, which is Tuesday in UTC; the 19th is skipped.
        RemoteEvent {
            id: "series".into(),
            change_key: "ck-1".into(),
            title: "Late call".into(),
            start: at(2026, 10, 6, 3, 30),
            end: at(2026, 10, 6, 4, 0),
            kind: RemoteEventKind::SeriesMaster,
            recurrence: Some(rule),
            series_day: Date::new(2026, 10, 5),
            start_zone: named("Central Standard Time"),
            ..Default::default()
        },
        RemoteEvent {
            id: "o-1".into(),
            series: "series".into(),
            kind: RemoteEventKind::Occurrence,
            title: "Late call".into(),
            start: at(2026, 10, 6, 3, 30),
            end: at(2026, 10, 6, 4, 0),
            start_zone: named("Central Standard Time"),
            ..Default::default()
        },
        RemoteEvent {
            id: "o-2".into(),
            series: "series".into(),
            kind: RemoteEventKind::Occurrence,
            title: "Late call".into(),
            start: at(2026, 10, 13, 3, 30),
            end: at(2026, 10, 13, 4, 0),
            start_zone: named("Central Standard Time"),
            ..Default::default()
        },
        RemoteEvent {
            id: "o-4".into(),
            series: "series".into(),
            kind: RemoteEventKind::Occurrence,
            title: "Late call".into(),
            start: at(2026, 10, 27, 3, 30),
            end: at(2026, 10, 27, 4, 0),
            start_zone: named("Central Standard Time"),
            ..Default::default()
        },
    ]
}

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

/// When every timed event of the mailbox is, by its id.
fn instants(s: &Session) -> Vec<(Id, Timestamp, Timestamp)> {
    let here = super::remote::offset_of(s);
    s.mailbox.events.values().filter(|e| !e.all_day).map(|e| (e.id, e.instants(&here).0, e.instants(&here).1)).collect()
}

fn by_remote(s: &Session, remote: &str) -> Event {
    s.mailbox.events.values().find(|e| e.origin.id == remote).map(|e| e.as_ref().clone()).unwrap_or_else(|| panic!("no event {remote}"))
}

#[test]
fn a_mailbox_from_before_zones_opens_as_it_was_and_sends_nothing() {
    let (old, account) = old_mailbox();
    let mut s = Session::in_zone(old.clone(), NOW, zone("America/Chicago"));
    // It is the same mailbox, but that it now says which zone its times are in. Opening it
    // made nothing to save and nothing to undo.
    assert_eq!(s.mailbox.zone, "America/Chicago");
    let mut unstamped = s.mailbox.clone();
    unstamped.zone.clear();
    assert_eq!(unstamped, old);
    assert!(!s.dirty && !s.can_undo());
    // What waited for the server before is what waits now, and it says what it said: the
    // meeting moved to ten, as instants.
    let waiting = events_waiting(&s, account);
    assert_eq!((s.mailbox.event_changes.len(), waiting.total, waiting.due), (1, 1, 1));
    let upload = event_upload(&s, account).unwrap();
    assert_eq!(upload.ops.len(), 1);
    assert_eq!((upload.ops[0].kind, upload.ops[0].remote.as_str()), (EventChangeKind::Update, "meeting"));
    assert_eq!(
        serde_json::to_value(&upload.ops[0].fields).unwrap(),
        json!({"time": {"start": at(2026, 10, 13, 15, 0), "end": at(2026, 10, 13, 16, 0), "allDay": false}})
    );
    // Reading, looking around and listing change nothing.
    for (id, params) in [
        ("calendar.list", json!({})),
        ("calendar.calendars", json!({})),
        ("view.reminders", json!({})),
        ("calendar.timeZones", json!({})),
        ("view.timeZone", json!({})),
    ] {
        run(&mut s, id, params);
    }
    assert_eq!(event_upload(&s, account).unwrap(), upload);
    assert!(!s.dirty);
    // The server's calendar comes down as it was left (it doesn't say zones here): nothing is
    // different, and nothing more is to be sent.
    let merged = apply_events(&mut s, &october(account, as_the_server_has_it(false))).unwrap();
    assert_eq!((merged["added"].as_u64(), merged["updated"].as_u64(), merged["removed"].as_u64()), (Some(0), Some(0), Some(0)));
    assert_eq!(event_upload(&s, account).unwrap(), upload);
    // Asked for the zones too, the server says where the series was made: that is taken in
    // (the series was Chicago's all along), and still nothing more is to be sent.
    let before = instants(&s);
    let merged = apply_events(&mut s, &october(account, as_the_server_has_it(true))).unwrap();
    assert_eq!((merged["added"].as_u64(), merged["updated"].as_u64(), merged["removed"].as_u64()), (Some(0), Some(1), Some(0)));
    assert_eq!(by_remote(&s, "series").start_zone, "America/Chicago");
    assert_eq!(by_remote(&s, "meeting").start_zone, "");
    assert_eq!((instants(&s), event_upload(&s, account).unwrap()), (before, upload));
}

#[test]
fn a_computer_carried_to_another_zone_keeps_every_meeting_at_its_instant() {
    let (old, account) = old_mailbox();
    let (chicago, london) = (zone("America/Chicago"), zone("Europe/London"));
    let mut s = Session::in_zone(old, NOW, chicago);
    let (before, upload) = (instants(&s), event_upload(&s, account).unwrap());
    let whole_day = by_remote(&s, "day");
    let reminders = |s: &Session| -> Vec<(Id, i64)> { due_reminders(s, s.local_now()).into_iter().map(|r| (r.event, r.minutes)).collect() };
    s.clock.now = Some(at(2026, 10, 13, 14, 50));
    let due = reminders(&s);
    assert_eq!(due.len(), 1);
    s.clock.now = Some(NOW);

    // The computer is in London now. The next thing that looks at the mailbox finds it there.
    s.clock.zone = Some(london);
    assert!(s.settle_zone());
    assert_eq!((s.mailbox.zone.as_str(), s.zone()), ("Europe/London", london));
    // Every timed event is at the instant it was at, and reads six hours later on the clock.
    assert_eq!(instants(&s), before);
    assert_eq!((by_remote(&s, "meeting").start, by_remote(&s, "meeting").end), (clock(2026, 10, 13, 16, 0), clock(2026, 10, 13, 17, 0)));
    // The whole-day event is the same day.
    assert_eq!(by_remote(&s, "day"), whole_day);
    // The series goes on by Chicago's clock: Monday night there is Tuesday morning here, and
    // the Monday it skips is named by its Tuesday.
    let series = by_remote(&s, "series");
    assert_eq!(
        (series.start, series.start_zone.as_str(), series.exceptions.clone()),
        (clock(2026, 10, 6, 4, 30), "America/Chicago", vec![Date::new(2026, 10, 20).unwrap()])
    );
    let listed = run(&mut s, "calendar.list", json!({"from": "2026-10-20", "to": "2026-11-11"}));
    let late: Vec<&str> =
        listed["events"].as_array().unwrap().iter().filter(|e| e["title"] == "Late call").map(|e| e["start"].as_str().unwrap()).collect();
    // London puts its clocks back on October 25, Chicago on November 1: half past three for a
    // week, then half past four again.
    assert_eq!(late, ["2026-10-27T03:30:00", "2026-11-03T04:30:00", "2026-11-10T04:30:00"]);
    // Nothing more waits for the server than before, and what waits says the same (the upload
    // itself names the zone the calendar is shown in, which is another).
    assert_eq!(event_upload(&s, account).unwrap().ops, upload.ops);
    // The reminder is due at the same instant.
    s.clock.now = Some(at(2026, 10, 13, 14, 50));
    assert_eq!(reminders(&s), due);
    s.clock.now = Some(NOW);
    // "Today" and "now" are London's.
    assert_eq!(s.local_now(), clock(2026, 10, 12, 16, 0));
    // It was a change to save, not one to undo.
    assert!(s.dirty && !s.can_undo());

    // The server's calendar, as it is: everything is as the server has it. (It names the zone
    // the meeting was made in, which is another than this computer's now.)
    let merged = apply_events(&mut s, &october(account, as_the_server_has_it(true))).unwrap();
    assert_eq!((merged["added"].as_u64(), merged["removed"].as_u64()), (Some(0), Some(0)));
    assert_eq!(instants(&s), before);
    assert_eq!(by_remote(&s, "series"), series);
    // (The meeting has a change waiting, so the server's copy of it is the older one.)
    assert_eq!(event_upload(&s, account).unwrap().ops, upload.ops);

    // A new appointment is at the time it is typed, in London; and an undo doesn't carry the
    // mailbox back to Chicago's clock.
    let own = own_calendar(&mut s);
    let id = run(&mut s, "calendar.new", json!({"title": "Tea", "start": "2026-10-14T16:00", "calendar": own}))["id"].as_u64().unwrap();
    assert_eq!(london.instant(s.mailbox.event(id).unwrap().start), at(2026, 10, 14, 15, 0));
    s.clock.zone = Some(chicago);
    run(&mut s, "edit.undo", json!({}));
    assert!(s.mailbox.event(id).is_none());
    assert_eq!((s.mailbox.zone.as_str(), instants(&s)), ("America/Chicago", before.clone()));
    assert_eq!(by_remote(&s, "meeting").start, clock(2026, 10, 13, 10, 0));
    // Home again, the series is where it was, and still says where it was made.
    let home = by_remote(&s, "series");
    assert_eq!(
        (home.start, home.exceptions.clone(), home.start_zone.as_str()),
        (clock(2026, 10, 5, 22, 30), vec![Date::new(2026, 10, 19).unwrap()], "America/Chicago")
    );
    assert_eq!(event_upload(&s, account).unwrap().ops, upload.ops);
}
