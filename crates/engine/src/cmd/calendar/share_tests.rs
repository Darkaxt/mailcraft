// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Email Calendar, Insert › Calendar, Contact Attendees, Reply by Email, Tracking and Search
//! Calendar: a message is opened and nothing is sent; a summary says no more than the owner chose
//! and nothing of a private appointment but that the owner is busy. Invented people at `.example`.

use mailcraft_model::{Address, Attendee, Event, Id, Response, ShowAs};
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::{Session, sample};

/// The sample mailbox on Wednesday 2026-10-14, 16:00 UTC.
fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn at(day: u8, hour: u8) -> DateTime {
    DateTime::new(Date::new(2026, 10, day).unwrap(), hour, 0, 0).unwrap()
}

/// A calendar of the test's own, the only one shown: the sample's appointments are hidden.
fn calendar(s: &mut Session) -> Id {
    if let Some(c) = s.mailbox.calendars.iter().find(|c| c.name == "Share tests") {
        return c.id;
    }
    let id = run(s, "calendar.addCalendar", json!({"name": "Share tests"}))["id"].as_u64().unwrap();
    for c in &mut s.mailbox.calendars {
        c.visible = c.id == id;
    }
    id
}

fn add(s: &mut Session, e: Event) -> Id {
    let calendar = calendar(s);
    s.mailbox.add_event(Event { calendar, ..e }).unwrap()
}

/// An appointment, a private one, and somebody else's meeting with three people invited, on
/// 2026-10-20.
fn week(s: &mut Session) -> (Id, Id, Id) {
    let budget = add(
        s,
        Event {
            title: "Budget review".into(),
            location: "Room 4".into(),
            description: "Bring the numbers".into(),
            start: at(20, 9),
            end: at(20, 10),
            ..Default::default()
        },
    );
    let dentist = add(
        s,
        Event { title: "Dentist".into(), location: "Harbour Street".into(), start: at(20, 11), end: at(20, 12), private: true, ..Default::default() },
    );
    let planning = add(
        s,
        Event {
            title: "Planning".into(),
            start: at(20, 14),
            end: at(20, 15),
            show_as: ShowAs::Tentative,
            organizer: Some(Address::new("Dana Fern", "dana@partner.example")),
            attendees: vec![
                Attendee { address: Address::new("Eli Moss", "eli@partner.example"), optional: false, response: Response::Accepted },
                Attendee { address: Address::new("Avery Quinn", "avery@lumen.example"), optional: false, response: Response::Tentative },
                Attendee { address: Address::new("Fay Lin", "fay@partner.example"), optional: true, response: Response::Declined },
            ],
            origin: mailcraft_model::Origin { guest: true, ..Default::default() },
            ..Default::default()
        },
    );
    (budget, dentist, planning)
}

fn body(s: &Session) -> String {
    s.compose.as_ref().unwrap().body.text().text()
}

#[test]
fn email_calendar_opens_a_message_with_the_days_and_sends_nothing() {
    let mut s = session();
    week(&mut s);
    let messages = s.mailbox.messages.len();
    let answer = run(&mut s, "calendar.email", json!({"from": "2026-10-19", "to": "2026-10-23", "detail": "full"}));
    assert_eq!(answer["events"], json!(3));
    let c = s.compose.as_ref().unwrap();
    assert!(c.subject.starts_with("Calendar: "), "{}", c.subject);
    assert!(c.to.is_empty(), "the owner says who it is for");
    let text = body(&s);
    for said in ["Budget review", "Room 4", "Bring the numbers", "Tuesday, October 20, 2026", "Tentative: Planning"] {
        assert!(text.contains(said), "{said} in {text}");
    }
    // A private appointment is the time it takes, and nothing else.
    assert!(!text.contains("Dentist") && !text.contains("Harbour"), "{text}");
    assert!(text.contains("Busy\n") || text.contains("Busy "), "{text}");
    // Nobody invited is named.
    assert!(!text.contains("Eli") && !text.contains("dana@"), "{text}");
    let c = s.compose.as_ref().unwrap();
    let ics = c.attachments.iter().find(|a| a.name == "calendar.ics").expect("the file goes along");
    let ics = String::from_utf8(ics.data.to_vec()).unwrap();
    assert!(ics.contains("BEGIN:VCALENDAR") && ics.contains("METHOD:PUBLISH") && ics.contains("SUMMARY:Budget review"), "{ics}");
    assert!(!ics.contains("Dentist") && !ics.contains("ATTENDEE") && !ics.contains("ORGANIZER"), "{ics}");
    assert_eq!(s.mailbox.messages.len(), messages, "nothing was sent or saved");
}

/// #2843: a link to join a call is often longer than 200 characters, and stands below more than a
/// dozen lines: it reaches the message and the file whole, from the notes and from the place.
#[test]
fn a_long_link_in_the_notes_or_the_place_is_not_cut() {
    let mut s = session();
    let link = |host: &str| format!("https://{host}.example/join/{}", "a1B2".repeat(100));
    let (notes, place) = (link("notes"), link("place"));
    let description = format!("{}{notes}", "One more line\n".repeat(20));
    add(&mut s, Event { title: "Call".into(), location: place.clone(), description, start: at(20, 9), end: at(20, 10), ..Default::default() });
    run(&mut s, "calendar.email", json!({"from": "2026-10-20", "to": "2026-10-20", "detail": "full"}));
    let text = body(&s);
    assert!(text.lines().any(|l| l.trim() == notes), "{text}");
    assert!(text.contains(&format!("({place})")), "{text}");
    let file = String::from_utf8(s.compose.as_ref().unwrap().attachments[0].data.to_vec()).unwrap().replace("\r\n ", "");
    assert!(file.contains(&notes) && file.contains(&place), "{file}");
}

/// Notes without end stop between two lines, never inside one.
#[test]
fn endless_notes_stop_at_the_end_of_a_line() {
    let mut s = session();
    let line = "n".repeat(3_000);
    let description = [line.as_str(); 5].join("\n");
    add(&mut s, Event { title: "Call".into(), description, start: at(20, 9), end: at(20, 10), ..Default::default() });
    run(&mut s, "calendar.email", json!({"from": "2026-10-20", "to": "2026-10-20", "detail": "full"}));
    let text = body(&s);
    let notes: Vec<&str> = text.lines().map(str::trim).filter(|l| l.starts_with('n') || *l == "…").collect();
    assert_eq!(notes, [line.as_str(), &line, &line, "…"]);
}

#[test]
fn availability_alone_is_the_default_and_limited_adds_the_titles() {
    let mut s = session();
    week(&mut s);
    run(&mut s, "calendar.email", json!({"from": "2026-10-20", "to": "2026-10-20", "ics": false}));
    let text = body(&s);
    assert!(!text.contains("Budget") && !text.contains("Planning"), "{text}");
    assert!(text.contains("Busy") && text.contains("Tentative"), "{text}");
    assert!(s.compose.as_ref().unwrap().attachments.is_empty());
    run(&mut s, "calendar.email", json!({"from": "2026-10-20", "to": "2026-10-20", "detail": "limited", "discard": true}));
    let text = body(&s);
    assert!(text.contains("Budget review") && !text.contains("Room 4") && !text.contains("Dentist"), "{text}");
}
