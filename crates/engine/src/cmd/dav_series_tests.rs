// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A series on a calendar server changed from here (#209 D6): the whole of it, and a day of it
//! skipped, written into the server's own document; what can't be yet is refused.

use mailcraft_model::Id;
use serde_json::json;

use super::*;
use crate::Session;

const ZONE: &str = "BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nTZNAME:CET\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:19700329T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nTZNAME:CEST\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n";

/// Mondays at nine in Berlin from 2 November 2026, eight of them, the 9th skipped.
const RULE: &str = "RRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=8";

fn weekly() -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\n{ZONE}BEGIN:VEVENT\r\nUID:s\r\nDTSTART;TZID=Europe/Berlin:20261102T090000\r\nDTEND;TZID=Europe/Berlin:20261102T093000\r\n{RULE}\r\nEXDATE;TZID=Europe/Berlin:20261109T090000\r\nSUMMARY:Jour fixe\r\nX-OTHER-PROGRAM:kept\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

/// The series `doc` read in as `s.ics`, with a mailbox file (so its document is kept): the
/// session, the account, the series and the folder.
fn kept(tag: &str, doc: &str) -> (Session, Id, Id, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("mc-dav-series-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (mut s, id) = session();
    s.path = Some(dir.join("mailbox.mailcraft"));
    apply(&mut s, id, Some(listing()), vec![read(vec![change("s.ics", "\"1\"", doc)], true, true, "t1")]);
    let series = s.mailbox.events.values().find(|e| e.recurrence.is_some()).unwrap().id;
    (s, id, series, dir)
}

fn day(iso: &str) -> mailcraft_time::Date {
    mailcraft_time::Date::parse_iso(iso).unwrap()
}

/// What is put is taken, and read back as the server would have it: the series here is as it went.
fn read_back(s: &mut Session, id: Id, body: &str) -> mailcraft_model::Event {
    let server = server_of(s, id);
    let updated = vec![mailcraft_model::DavUpdated { href: format!("{COLLECTION}s.ics"), outcome: mailcraft_model::DavPutOver::Done }];
    let download = mailcraft_model::DavDownload { account: id, email: "ada@example.org".into(), server, updated, ..Default::default() };
    s.run("sync.applyDav", &json!({"result": download})).unwrap();
    apply(s, id, None, vec![read(vec![change("s.ics", "\"2\"", body)], false, true, "t2")]);
    assert!(updates(s, id).is_empty(), "nothing more to send");
    (**s.mailbox.events.values().find(|e| e.recurrence.is_some()).unwrap()).clone()
}

#[test]
fn a_day_deleted_is_skipped_by_the_series_there_and_nothing_else_changes() {
    let (mut s, id, series, dir) = kept("skip", &weekly());
    s.run("calendar.delete", &json!({"id": series, "occurrence": "2026-11-23"})).unwrap();
    let up = updates(&mut s, id);
    assert_eq!(up.len(), 1, "the series is changed, not deleted");
    assert!(super::deletes(&mut s, id).is_empty());
    let body = &up[0].body;
    for kept in [RULE, "SUMMARY:Jour fixe", "X-OTHER-PROGRAM:kept", "DTSTART;TZID=Europe/Berlin:20261102T090000"] {
        assert!(body.contains(kept), "{kept}:\n{body}");
    }
    let back = read_back(&mut s, id, body);
    assert_eq!(back.exceptions, [day("2026-11-09"), day("2026-11-23")]);
    assert_eq!(s.mailbox.events.values().filter(|e| e.origin.account == id).count(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

/// The weekly series with its 16 November moved to ten, there.
fn with_a_changed_day() -> String {
    weekly().replace(
        "END:VEVENT\r\nEND:VCALENDAR",
        "END:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;TZID=Europe/Berlin:20261116T090000\r\nDTSTART;TZID=Europe/Berlin:20261116T100000\r\nDTEND;TZID=Europe/Berlin:20261116T103000\r\nSUMMARY:Jour fixe (später)\r\nEND:VEVENT\r\nEND:VCALENDAR",
    )
}

#[test]
fn what_cant_be_written_yet_is_refused_and_nothing_waits() {
    let (mut s, _, series, dir) = kept("refused", &weekly());
    // One day changed on its own.
    let one = s.run("calendar.edit", &json!({"id": series, "occurrence": "2026-11-16", "title": "Nur heute"}));
    assert!(one.unwrap_err().to_string().contains("can't be changed on its own"));
    assert!(s.mailbox.event_changes.is_empty());
    let _ = std::fs::remove_dir_all(dir);
    // A series with a day changed on its own there: neither it nor a day of it, nor that day, nor
    // the whole of it (its document holds more than one event).
    let (mut s, _, series, dir) = kept("changed-day", &with_a_changed_day());
    let moved = s.mailbox.events.values().find(|e| !e.origin.series.is_empty()).unwrap().id;
    let skipped = s.mailbox.event(series).unwrap().exceptions.clone();
    for (n, v) in [
        json!({"id": series, "title": "Anders"}),
        json!({"id": series, "occurrence": "2026-11-23"}),
        json!({"items": [{"id": series, "day": "2026-11-23"}]}),
        json!({"id": moved, "title": "Anders"}),
        json!({"id": moved}),
        json!({"id": series}),
    ]
    .into_iter()
    .enumerate()
    {
        let cmd = if n == 0 || n == 3 { "calendar.edit" } else { "calendar.delete" };
        let r = s.run(cmd, &v);
        assert!(r.is_err(), "{n}");
    }
    assert!(s.mailbox.event_changes.is_empty() && s.mailbox.event(series).unwrap().exceptions == skipped);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_day_deleted_while_the_last_change_was_on_its_way_goes_up_after_it() {
    let (mut s, id, series, dir) = kept("while-out", &weekly());
    s.run("calendar.delete", &json!({"id": series, "occurrence": "2026-11-16"})).unwrap();
    let sent = updates(&mut s, id);
    // Another day, while the first went: the server takes the first, and the second waits over it.
    s.run("calendar.delete", &json!({"id": series, "occurrence": "2026-11-30"})).unwrap();
    let server = server_of(&s, id);
    let updated = vec![mailcraft_model::DavUpdated { href: format!("{COLLECTION}s.ics"), outcome: mailcraft_model::DavPutOver::Done }];
    let download = mailcraft_model::DavDownload { account: id, email: "ada@example.org".into(), server, updated, ..Default::default() };
    s.run("sync.applyDav", &json!({"result": download})).unwrap();
    apply(&mut s, id, None, vec![read(vec![change("s.ics", "\"2\"", &sent[0].body)], false, true, "t2")]);
    assert_eq!(s.mailbox.event(series).unwrap().exceptions, [day("2026-11-09"), day("2026-11-16"), day("2026-11-30")]);
    let up = updates(&mut s, id);
    assert_eq!(up.len(), 1, "the second day isn't lost");
    assert_eq!(up[0].etag, "\"2\"");
    let back = {
        let server = server_of(&s, id);
        let updated = vec![mailcraft_model::DavUpdated { href: format!("{COLLECTION}s.ics"), outcome: mailcraft_model::DavPutOver::Done }];
        let download = mailcraft_model::DavDownload { account: id, email: "ada@example.org".into(), server, updated, ..Default::default() };
        s.run("sync.applyDav", &json!({"result": download})).unwrap();
        apply(&mut s, id, None, vec![read(vec![change("s.ics", "\"3\"", &up[0].body)], false, true, "t3")]);
        s.mailbox.event(series).unwrap().exceptions.clone()
    };
    assert_eq!(back, [day("2026-11-09"), day("2026-11-16"), day("2026-11-30")]);
    assert!(updates(&mut s, id).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

/// Another program puts another series that reads the same in its place while a change or a deletion
/// waits for its ETag: neither goes to that one.
#[test]
fn what_waits_for_a_series_never_goes_to_another_one_at_its_address() {
    for (cmd, more) in [("calendar.delete", json!({"occurrence": "2026-11-30"})), ("calendar.delete", json!({"scope": "series"}))] {
        let (mut s, id, series, dir) = kept("another", &weekly());
        s.run("calendar.delete", &json!({"id": series, "occurrence": "2026-11-16"})).unwrap();
        let sent = updates(&mut s, id);
        let mut v = json!({"id": series});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        s.run(cmd, &v).unwrap();
        let server = server_of(&s, id);
        let updated = vec![mailcraft_model::DavUpdated { href: format!("{COLLECTION}s.ics"), outcome: mailcraft_model::DavPutOver::Done }];
        let download = mailcraft_model::DavDownload { account: id, email: "ada@example.org".into(), server, updated, ..Default::default() };
        s.run("sync.applyDav", &json!({"result": download})).unwrap();
        let other = sent[0].body.replace("UID:s\r\n", "UID:another\r\n");
        assert_ne!(other, sent[0].body);
        let out = apply(&mut s, id, None, vec![read(vec![change("s.ics", "\"2\"", &other)], false, true, "t2")]);
        assert!(updates(&mut s, id).is_empty() && deletes(&mut s, id).is_empty() && s.mailbox.event_changes.is_empty(), "{more}");
        assert_eq!(out["kept"], json!(["Jour fixe"]), "{more}: the owner is told");
        let theirs = s.mailbox.events.values().find(|e| e.recurrence.is_some()).unwrap();
        assert_eq!((theirs.uid.as_str(), theirs.exceptions.as_slice()), ("another", [day("2026-11-09"), day("2026-11-16")].as_slice()), "{more}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
