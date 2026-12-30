// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Writing to the calendar of a Microsoft 365 group opened by address (#2353), held against
//! the stand-in: every change goes to `/groups/{id}/…` and nowhere else, is asked again once (and
//! only once) when Graph calls a just-made event's id malformed, waits to be tried later when it
//! still does, and is denied when the token may only read groups or the owner isn't a member; no
//! event id climbs the path. Which groups the owner is a member of is asked in one request, and an
//! answer that isn't one is no answer. Every address is invented.

use mailcraft_model::remote::{EventReminder, opened_id};
use mailcraft_time::Timestamp;

use super::standin::{StandIn, TOKEN};
use super::*;

const NOW: Timestamp = 1_790_100_000;
const TEAM: &str = "team@example.org";

fn made(title: &str, token: &str) -> EventOp {
    EventOp {
        kind: EventChangeKind::Create,
        event: 1,
        token: token.into(),
        calendar: opened_id(TEAM),
        fields: EventFields {
            title: Some(title.into()),
            time: Some(EventTime { start: NOW + 3_600, end: NOW + 7_200, all_day: false }),
            reminder: Some(EventReminder { on: true, minutes: 15 }),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn push(server: &StandIn, group: &str, ops: Vec<EventOp>) -> Vec<EventOutcome> {
    let upload = EventsUpload { account: 4, email: "ada@example.org".into(), ops, ..Default::default() };
    let uploaded = push_events_at(&server.url(), TOKEN, &upload, &EventOptions { group: group.into(), ..Default::default() });
    assert!(!uploaded.token_refused);
    uploaded.outcomes
}

fn writes(server: &StandIn) -> Vec<String> {
    server.state().requests.iter().filter(|a| a.method != "GET").map(|a| format!("{} /{}", a.method, a.path.join("/"))).collect()
}

#[test]
fn an_id_that_climbs_the_path_is_never_sent() {
    let server = StandIn::start().unwrap();
    let id = server.state().add_group(TEAM, "Team", true);
    let up = EventOp { kind: EventChangeKind::Delete, remote: "..".into(), calendar: opened_id(TEAM), ..Default::default() };
    let series = EventOp { kind: EventChangeKind::Delete, series: ".".into(), occurrence: NOW, calendar: opened_id(TEAM), ..Default::default() };
    let outcomes = push(&server, &id, vec![up, series]);
    assert!(outcomes.iter().all(|outcome| outcome.result == EventResult::Refused), "{outcomes:?}");
    assert!(server.state().requests.is_empty(), "{:?}", writes(&server));
}

#[test]
fn a_groups_upload_writes_nothing_but_the_groups_calendar() {
    let server = StandIn::start().unwrap();
    let id = server.state().add_group(TEAM, "Team", true);
    // The owner's own calendar: not from a group's upload.
    let own = EventOp { calendar: String::new(), ..made("Mine", "0f3c1d2e-aaaa-4bbb-8ccc-000000000006") };
    assert_eq!(push(&server, &id, vec![own])[0].result, EventResult::Refused);
    // An id that isn't a group's writes nothing either.
    let outcomes = push(&server, "../users/ada@example.org", vec![made("Off", "0f3c1d2e-aaaa-4bbb-8ccc-000000000008")]);
    assert_eq!(outcomes[0].result, EventResult::Refused);
    assert!(server.state().requests.is_empty(), "{:?}", writes(&server));
}
