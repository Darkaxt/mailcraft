// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #209: a subscribed calendar's events are written by the refresh and by nothing else. One
//! sweep tries every command against a subscribed calendar and one of its events; the rest are
//! the ways in that are not a command's params (a file, an invitation, an undo, an account that
//! goes) and what the review of the first version found.

use mailcraft_model::Id;
use serde_json::{Value, json};

use crate::Session;

const NOW: i64 = 1_791_993_600;
const ADDRESS: &str = "https://cal.example.org/private/T0KEN-s3cret-9f2a/basic.ics";

fn session() -> Session {
    Session::at(crate::sample::mailbox(NOW, 0), NOW, 0)
}

fn feed(events: &[(&str, &str)]) -> String {
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:Club fixtures\r\n");
    for (uid, summary) in events {
        text.push_str(&format!(
            "BEGIN:VEVENT\r\nUID:{uid}\r\nSUMMARY:{summary}\r\nDTSTART:20261114T150000Z\r\nDTEND:20261114T160000Z\r\nEND:VEVENT\r\n"
        ));
    }
    text.push_str("END:VCALENDAR\r\n");
    text
}

fn came(s: &mut Session, calendar: Id, text: &str) {
    let outcome = json!({"kind": "changed", "text": text, "etag": "", "lastModified": ""});
    s.run("sync.applySubscription", &json!({"calendar": calendar, "outcome": outcome})).unwrap();
}

/// A subscribed calendar with one event from its feed.
fn subscribed(s: &mut Session) -> (Id, Id) {
    let calendar = s.run("calendar.subscribe", &json!({"address": ADDRESS})).unwrap()["id"].as_u64().unwrap();
    came(s, calendar, &feed(&[("a@example.org", "Home match")]));
    let event = s.mailbox.events.values().find(|e| e.calendar == calendar).map(|e| e.id).unwrap();
    (calendar, event)
}

/// Everything there is of subscribed calendars: the calendars and every event in them.
fn held(s: &Session) -> Value {
    let calendars: Vec<_> = s.mailbox.calendars.iter().filter(|c| c.is_subscribed()).collect();
    let ids: Vec<Id> = calendars.iter().map(|c| c.id).collect();
    let events: Vec<_> = s.mailbox.events.values().filter(|e| ids.contains(&e.calendar)).collect();
    json!({"calendars": calendars, "events": events})
}

/// What a command could be given to name the calendar or its event, however it spells it.
fn params(calendar: Id, event: Id) -> Vec<Value> {
    let words = json!({
        "title": "Changed", "start": "2026-11-20T10:00", "end": "2026-11-20T11:00", "location": "Elsewhere", "description": "x",
        "response": "accept", "send": false, "value": true, "name": "Renamed", "category": "Red category", "categories": ["Red category"],
        "minutes": 10, "reminder": 10, "showAs": "free", "private": true, "scope": "series", "keep": true, "force": true,
    });
    let mut all = Vec::new();
    for (id, to) in [(event, calendar), (calendar, calendar), (event, 0), (0, calendar)] {
        let mut one = words.clone();
        one["id"] = json!(id);
        one["ids"] = json!([id]);
        one["event"] = json!(event);
        one["calendar"] = json!(to);
        one["to"] = json!(to);
        one["calendarId"] = json!(to);
        one["target"] = json!(to);
        one["from"] = json!(calendar);
        all.push(one);
    }
    all
}

#[test]
fn no_command_puts_an_event_into_a_subscribed_calendar_or_changes_one_there() {
    // A fresh session for every try, so that no command works on what another left: the feed's
    // event selected, its calendar the one being worked in, and an event of the owner's own.
    let fresh = || {
        let mut s = session();
        let (calendar, event) = subscribed(&mut s);
        let own = s.run("calendar.new", &json!({"title": "Dentist", "start": "2026-11-20T10:00"})).unwrap()["id"].as_u64().unwrap();
        s.run("calendar.setCurrent", &json!({"id": calendar})).unwrap();
        s.run("calendar.select", &json!({"id": event})).unwrap();
        (s, calendar, event, own)
    };
    let (s, calendar, event, own) = fresh();
    let before = held(&s);
    // What a refresh, the owner's choice of a name and interval, and the calendar's being shown
    // are for: not events, and the refresh is the one way in.
    let mine = [
        "calendar.subscribe",
        "calendar.unsubscribe",
        "calendar.refreshSubscribed",
        "calendar.subscriptionSettings",
        "sync.applySubscription",
        "calendar.showCalendar",
    ];
    let ids: Vec<&'static str> = s.registry.all().iter().map(|c| c.id).filter(|id| !id.starts_with("file.") && !mine.contains(id)).collect();
    let mut shapes = vec![json!({}), json!({"calendar": calendar}), json!({"id": event, "calendar": calendar}), json!({"id": calendar})];
    shapes.extend(params(calendar, event));
    shapes.extend(params(calendar, own));
    let mut tried = 0;
    for id in ids {
        for p in &shapes {
            let (mut s, ..) = fresh();
            let _ = s.run(id, p);
            tried += 1;
            assert_eq!(held(&s), before, "{id} {p}");
        }
    }
    assert!(tried > 3_000, "the sweep ran {tried} calls");
}

#[test]
fn an_ics_file_does_not_replace_what_a_feed_brought_and_never_goes_into_the_calendar() {
    let mut s = session();
    let (calendar, event) = subscribed(&mut s);
    let before = held(&s);
    // The same uid, the same (no) organizer: an import that finds its match among the owner's own.
    let file = feed(&[("a@example.org", "Mine, imported")]);
    crate::io::import(&mut s, "club.ics", file.as_bytes(), None).unwrap();
    assert_eq!(held(&s), before);
    let imported = s.mailbox.events.values().find(|e| e.title == "Mine, imported").unwrap();
    assert_ne!((imported.id, imported.calendar), (event, calendar));
    assert!(!s.mailbox.calendar(imported.calendar).unwrap().is_subscribed());
}
