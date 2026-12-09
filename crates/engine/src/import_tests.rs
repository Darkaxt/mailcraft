// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a file brought in may and may not do: replace a meeting only for its organizer, and
//! never put mail in a send queue.

use mailcraft_model::Id;
use mailcraft_time::{Date, DateTime, Timestamp};
use serde_json::json;

use crate::Session;

fn now() -> Timestamp {
    DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0)
}

fn session() -> (Session, Id) {
    let mut s = Session::at(crate::sample::mailbox(now(), 0), now(), 0);
    let added = s.run("account.add", &json!({"email": "ada@example.org", "name": "Ada", "incoming": {"host": "imap.example.org"}})).unwrap();
    (s, added["id"].as_u64().unwrap())
}

fn ics(uid: &str, title: &str, organizer: &str) -> Vec<u8> {
    let organizer = if organizer.is_empty() { String::new() } else { format!("ORGANIZER;CN=X:mailto:{organizer}\r\n") };
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nSUMMARY:{title}\r\nDTSTART:20261015T140000Z\r\nDTEND:20261015T150000Z\r\n{organizer}END:VEVENT\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

#[test]
fn an_ics_file_replaces_a_meeting_only_for_the_same_organizer() {
    let (mut s, _) = session();
    crate::io::import(&mut s, "a.ics", &ics("uid-1", "Design review", "bo@example.org"), None).unwrap();
    let first: Vec<_> = s.mailbox.events.values().filter(|e| e.uid == "uid-1").map(|e| (e.id, e.title.clone())).collect();
    assert_eq!(first.len(), 1);
    // Another organizer, same UID: the meeting stays, the file's event is added beside it.
    let said = crate::io::import(&mut s, "b.ics", &ics("uid-1", "Pay the invoice", "mallory@example.org"), None).unwrap();
    assert_eq!(said["updated"], 0);
    let mallory_id = s
        .mailbox
        .events
        .values()
        .find(|e| e.uid == "uid-1" && e.organizer.as_ref().is_some_and(|w| w.email.eq_ignore_ascii_case("mallory@example.org")))
        .unwrap()
        .id;
    let titles: Vec<_> = s.mailbox.events.values().filter(|e| e.uid == "uid-1").map(|e| e.title.clone()).collect();
    assert_eq!(titles.len(), 2, "{titles:?}");
    assert_eq!(s.mailbox.event(first[0].0).unwrap().title, "Design review");
    // Re-importing the second organizer's event updates that copy instead of adding a duplicate.
    let said = crate::io::import(&mut s, "b2.ics", &ics("uid-1", "Pay the invoice 2", "MALLORY@example.org"), None).unwrap();
    assert_eq!(said["updated"], 1);
    assert_eq!(s.mailbox.events.values().filter(|e| e.uid == "uid-1").count(), 2);
    assert_eq!(s.mailbox.event(mallory_id).unwrap().title, "Pay the invoice 2");
    assert_eq!(s.mailbox.event(first[0].0).unwrap().title, "Design review");
    // No organizer in the file does not replace one that has an organizer either.
    crate::io::import(&mut s, "c.ics", &ics("uid-1", "Nobody's", ""), None).unwrap();
    let nobody_id = s.mailbox.events.values().find(|e| e.uid == "uid-1" && e.organizer.is_none()).unwrap().id;
    assert_eq!(s.mailbox.event(first[0].0).unwrap().title, "Design review");
    // Re-importing the organizerless copy updates it in place as well.
    let said = crate::io::import(&mut s, "c2.ics", &ics("uid-1", "Nobody's 2", ""), None).unwrap();
    assert_eq!(said["updated"], 1);
    assert_eq!(s.mailbox.events.values().filter(|e| e.uid == "uid-1").count(), 3);
    assert_eq!(s.mailbox.event(nobody_id).unwrap().title, "Nobody's 2");
    // The same organizer (any case) is an update.
    let said = crate::io::import(&mut s, "d.ics", &ics("uid-1", "Design review 2", "BO@example.org"), None).unwrap();
    assert_eq!(said["updated"], 1);
    assert_eq!(s.mailbox.event(first[0].0).unwrap().title, "Design review 2");
    // The owner's own appointment (no organizer), exported and imported again, is updated.
    crate::io::import(&mut s, "e.ics", &ics("uid-own", "Dentist", ""), None).unwrap();
    let said = crate::io::import(&mut s, "e.ics", &ics("uid-own", "Dentist", ""), None).unwrap();
    assert_eq!(said["updated"], 1);
    // ... but an organizer's meeting does not take it over.
    let said = crate::io::import(&mut s, "f.ics", &ics("uid-own", "Pay", "mallory@example.org"), None).unwrap();
    assert_eq!(said["updated"], 0);
}

#[test]
fn an_ics_file_is_cut_to_size_like_an_invitation() {
    let (mut s, _) = session();
    let long = "x".repeat(5_000);
    crate::io::import(&mut s, "a.ics", &ics("uid-long", &long, "bo@example.org"), None).unwrap();
    let event = s.mailbox.events.values().find(|e| e.uid == "uid-long").unwrap();
    assert!(event.title.chars().count() < 1_000, "{}", event.title.len());
}
