// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use mailcraft_i18n::Lang;
use mailcraft_model::Id;
use mailcraft_time::Date;
use serde_json::json;

use super::Busy;
use super::free_busy::*;
use crate::Session;

/// Wednesday 2026-10-14 16:00 UTC, and the midnight that day began with.
const NOW: i64 = 1_791_993_600;

/// A session with a Microsoft account that keeps the calendar.
fn session() -> (Session, Id, Id) {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let added = s.run("account.add", &json!({"email": "ada@example.org", "kind": "microsoft"})).unwrap();
    let account = added["id"].as_u64().unwrap();
    let calendar = s.mailbox.calendars[0].id;
    s.mailbox.calendars[0].origin.account = account;
    (s, account, calendar)
}

fn facts(in_flight: Option<&Key>) -> FreeBusyFacts<'_> {
    FreeBusyFacts { reachable: true, busy: Busy::default(), in_flight, lang: Lang::English }
}

fn day() -> Date {
    Date::new(2026, 10, 14).unwrap()
}

fn people() -> Vec<String> {
    vec!["Maya@Lumen.example".into(), "tomas@lumen.example".into(), "maya@lumen.example".into(), "nobody".into()]
}

#[test]
fn a_look_asks_once_and_not_again_before_its_time() {
    let (mut s, account, calendar) = session();
    let (look, ask) = s.free_busy_look(calendar, &people(), day(), &facts(None), 0.0);
    assert_eq!((look.pending, look.people.len(), look.note.as_str()), (false, 0, ""));
    let ask = ask.expect("due at first");
    assert_eq!((ask.account.id, ask.key.account), (account, account));
    assert_eq!(ask.key.people, vec!["maya@lumen.example".to_string(), "tomas@lumen.example".to_string()], "lower case, each once, only addresses");
    assert!(ask.ask.is_ok());
    // The host started it: pending while it is in flight, and not asked again.
    s.free_busy_noted(ask.key.clone(), 0.0, String::new());
    let (look, again) = s.free_busy_look(calendar, &people(), day(), &facts(Some(&ask.key)), 1_000.0);
    assert!(look.pending && again.is_none());
    let (_, again) = s.free_busy_look(calendar, &people(), day(), &facts(None), REFRESH_MS - 1.0);
    assert!(again.is_none());
    let (_, again) = s.free_busy_look(calendar, &people(), day(), &facts(None), REFRESH_MS);
    assert!(again.is_some(), "an answer is good for five minutes");
    // Another day is another question.
    assert!(s.free_busy_look(calendar, &people(), day().add_days(1), &facts(None), 1.0).1.is_some());
}

#[test]
fn a_question_that_came_to_nothing_is_tried_again_after_half_a_minute() {
    let (mut s, _, calendar) = session();
    let (_, ask) = s.free_busy_look(calendar, &people(), day(), &facts(None), 0.0);
    let key = ask.unwrap().key;
    s.free_busy_noted(key.clone(), 0.0, "no token".into());
    let (look, again) = s.free_busy_look(calendar, &people(), day(), &facts(None), RETRY_MS - 1.0);
    assert!(again.is_none() && look.note == "no token");
    assert!(s.free_busy_look(calendar, &people(), day(), &facts(None), RETRY_MS).1.is_some());
}
