// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #209: subscribed calendars: the commands, what a look from the host does to the calendar, and
//! that the address (which may hold a secret) is never kept.

use mailcraft_model::Id;
use serde_json::{Value, json};

use crate::Session;
use crate::agent::{Access, Class, access};

const NOW: i64 = 1_791_993_600;
const SECRET: &str = "T0KEN-s3cret-9f2a";
const ADDRESS: &str = "webcal://cal.example.org/private/T0KEN-s3cret-9f2a/basic.ics";

fn session() -> Session {
    Session::at(crate::sample::mailbox(NOW, 0), NOW, 0)
}

fn ics(events: &[(&str, &str, &str)]) -> String {
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nX-WR-CALNAME:Club fixtures\r\n");
    for (uid, summary, start) in events {
        text.push_str(&format!("BEGIN:VEVENT\r\nUID:{uid}\r\nSUMMARY:{summary}\r\nDTSTART:{start}\r\nDTEND:{start}\r\nEND:VEVENT\r\n"));
    }
    text.push_str("END:VCALENDAR\r\n");
    text
}

fn subscribe(s: &mut Session) -> Id {
    s.run("calendar.subscribe", &json!({"address": ADDRESS})).unwrap()["id"].as_u64().unwrap()
}

fn came(s: &mut Session, calendar: Id, text: &str, etag: &str) -> Value {
    let outcome = json!({"kind": "changed", "text": text, "etag": etag, "lastModified": "Tue, 03 Nov 2026 10:00:00 GMT"});
    s.run("sync.applySubscription", &json!({"calendar": calendar, "outcome": outcome})).unwrap()
}

fn titles(s: &Session, calendar: Id) -> Vec<String> {
    let mut titles: Vec<String> = s.mailbox.events.values().filter(|e| e.calendar == calendar).map(|e| e.title.clone()).collect();
    titles.sort();
    titles
}

#[test]
fn a_subscription_is_a_read_only_calendar_under_other_calendars_and_nothing_is_fetched() {
    let mut s = session();
    let before = s.mailbox.calendars.len();
    let answer = s.run("calendar.subscribe", &json!({"address": ADDRESS})).unwrap();
    assert_eq!(
        (answer["host"].as_str(), answer["name"].as_str(), answer["pending"].as_bool()),
        (Some("cal.example.org"), Some("cal.example.org"), Some(true))
    );
    assert_eq!(s.mailbox.calendars.len(), before + 1);
    let id = answer["id"].as_u64().unwrap();
    let calendar = s.mailbox.calendar(id).unwrap();
    assert!(calendar.is_subscribed() && !calendar.can_edit() && calendar.visible);
    assert_eq!(calendar.group, "Other Calendars");
    // Its colour is its own: not the one of any calendar before it.
    assert!(s.mailbox.calendars.iter().filter(|c| c.id != id).all(|c| c.color != calendar.color));
    // It is listed under Other Calendars, read-only.
    let listed = s.run("calendar.calendars", &json!({})).unwrap();
    let group = listed["groups"].as_array().unwrap().iter().find(|g| g["title"] == "Other Calendars").unwrap();
    let row = &group["calendars"].as_array().unwrap()[0];
    assert_eq!((row["id"].as_u64(), row["readOnly"].as_bool()), (Some(id), Some(true)));
    assert_eq!(row["subscription"]["host"], "cal.example.org");
}

#[test]
fn the_address_is_checked_as_text_and_never_echoed_or_kept() {
    let mut s = session();
    let before = s.mailbox.calendars.len();
    for (address, wanted) in [
        (format!("http://cal.example.org/{SECRET}.ics"), "https://"),
        (format!("https://user:{SECRET}@cal.example.org/x.ics"), "user name"),
        (format!("ftp://cal.example.org/{SECRET}"), "https:// or webcal://"),
        (format!("https://cal.example.org/{SECRET}/{}", "a".repeat(2_100)), "too long"),
        (format!("https://cal.example.org/{SECRET} x"), "web address"),
    ] {
        let error = s.run("calendar.subscribe", &json!({"address": address})).unwrap_err().to_string();
        assert!(error.contains(wanted), "{error}");
        assert!(!error.contains(SECRET) && !error.contains("cal.example.org"), "{error}");
    }
    assert!(s.run("calendar.subscribe", &json!({})).is_err());
    assert_eq!(s.mailbox.calendars.len(), before);

    let id = subscribe(&mut s);
    came(&mut s, id, &ics(&[("a", "Home match", "20261114T150000Z")]), "\"v1\"");
    // Nowhere in what the mailbox would write, nor in what any command says back.
    let file = serde_json::to_string(&s.mailbox).unwrap();
    assert!(!file.contains(SECRET) && !file.contains("/private/"), "the address is in the mailbox file");
    assert!(file.contains("cal.example.org"));
    for command in ["calendar.calendars", "calendar.list", "engine.state"] {
        if let Ok(said) = s.run(command, &json!({})) {
            assert!(!said.to_string().contains(SECRET), "{command}");
        }
    }
}

#[test]
fn agents_need_the_owners_yes_to_subscribe_and_never_see_the_host_protocol() {
    // The fork asks only about what removes something (the owner's policy, 2026-11-10):
    // subscribing and its settings are undone by unsubscribing; unsubscribing removes events.
    assert_eq!(access("calendar.subscribe"), Some(Access::Safe));
    assert_eq!(access("calendar.unsubscribe"), Some(Access::Owner(Class::Delete)));
    assert_eq!(access("calendar.subscriptionSettings"), Some(Access::Safe));
    assert_eq!(access("calendar.refreshSubscribed"), Some(Access::Safe));
    assert_eq!(access("sync.subscriptionRequest"), Some(Access::Never));
    assert_eq!(access("sync.applySubscription"), Some(Access::Never));
}
