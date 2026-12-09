// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Calendars opened by address (#70), held against the stand-in: what is asked at
//! `/users/{address}/calendar…`, what the owner may do with it, and that nothing of it is asked
//! at `/me`.

use mailcraft_model::Rights;
use mailcraft_model::remote::{EventChangeKind, EventFields, EventOp, EventResult, EventsUpload, opened_id};
use mailcraft_time::Timestamp;

use super::people::open_calendar_at;
use super::standin::{Access, StandIn, TOKEN};
use super::*;

const NOW: Timestamp = 1_790_100_000;

fn opened(server: &StandIn, address: &str) -> Opened {
    open_calendar_at(&server.url(), TOKEN, address)
}

/// What of the requests the stand-in has seen reached the owner's own `/me`, apart from the
/// schedule question (which asks about any address and is the one thing that does).
fn on_me(server: &StandIn) -> Vec<String> {
    let seen = server.state().requests.clone();
    seen.iter()
        .filter(|asked| {
            asked.path.get(1).is_some_and(|piece| piece == "me") && asked.path.get(2..) != Some(&["calendar".to_string(), "getSchedule".to_string()])
        })
        .map(|asked| format!("{} /{}", asked.method, asked.path.join("/")))
        .collect()
}

#[test]
fn a_calendar_that_is_shared_for_reading_is_opened_with_its_owners_name_and_read_rights() {
    let server = StandIn::start().unwrap();
    server.state().add_person("cy@example.org", "Cy Colleague", Access::Read);
    let Opened::Read(calendar) = opened(&server, "cy@example.org") else { panic!("not opened") };
    assert_eq!(calendar.id, "user:cy@example.org");
    assert_eq!((calendar.name.as_str(), calendar.rights, calendar.main), ("Cy Colleague", Rights::Read, false));
    assert_eq!(calendar.owner.as_ref().map(|owner| owner.address.as_str()), Some("cy@example.org"));
    assert!(on_me(&server).is_empty(), "{:?}", on_me(&server));
    let seen = server.state().requests.clone();
    assert!(seen.iter().all(|asked| asked.path[1] == "users" && asked.method == "GET"));
}

fn new_event(mark: &str, calendar: &str, title: &str) -> EventOp {
    let time = mailcraft_model::remote::EventTime { start: NOW + 3_600, end: NOW + 7_200, all_day: false };
    let fields = EventFields { title: Some(title.into()), time: Some(time), ..Default::default() };
    EventOp { kind: EventChangeKind::Create, event: 1, token: mark.into(), calendar: calendar.into(), fields, ..Default::default() }
}

#[test]
fn a_change_to_a_calendar_that_can_only_be_read_is_denied() {
    let server = StandIn::start().unwrap();
    server.state().add_person("max@example.org", "Max", Access::Read);
    let upload = EventsUpload {
        account: 1,
        email: "owner@example.org".into(),
        ops: vec![new_event("0f8fad5b-d9cb-469f-a165-70867728950e", &opened_id("max@example.org"), "Nope")],
        ..Default::default()
    };
    let outcomes = push_events_at(&server.url(), TOKEN, &upload, &EventOptions::default()).outcomes;
    assert_eq!(outcomes[0].result, EventResult::Denied);
    assert!(on_me(&server).is_empty(), "{:?}", on_me(&server));
}
