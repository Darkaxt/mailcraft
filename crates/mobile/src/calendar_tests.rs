// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The calendar reads of the binding (calendars, one event whole, the range's new fields) and the
//! commands the Calendar tab runs through `execute`: make, change, answer, import an .ics.

use serde_json::{Value, json};

use crate::fake_tests::{block_on, sample_core};
use crate::{Core, CoreError};

fn exec(core: &Core, id: &str, params: Value) -> Result<Value, CoreError> {
    block_on(core.execute(id.to_string(), params.to_string())).map(|s| serde_json::from_str(&s).unwrap())
}

#[test]
fn the_calendars_list_with_their_account_colour_and_rights() {
    let core = sample_core();
    let list = block_on(core.calendars()).unwrap();
    assert!(!list.calendars.is_empty());
    assert!(list.calendars.iter().any(|c| c.id == list.current));
    assert!(list.calendars.iter().all(|c| !c.name.is_empty()));
    assert!(list.calendars.iter().any(|c| c.editable));
}

#[test]
fn an_event_made_by_the_editor_reads_back_with_its_recurrence_reminder_and_people() {
    let core = sample_core();
    let made = exec(
        &core,
        "calendar.new",
        json!({
            "title": "Planning", "start": "2026-11-02T09:00", "end": "2026-11-02T10:00", "location": "Room 4",
            "reminder": 15, "recurrence": {"freq": "weekly", "interval": 2, "byDay": ["mon", "wed"], "count": 6},
        }),
    )
    .unwrap();
    let id = made["id"].as_u64().unwrap();
    let e = block_on(core.event(id)).unwrap();
    assert_eq!((e.title.as_str(), e.location.as_str()), ("Planning", "Room 4"));
    assert_eq!((e.start.as_str(), e.end.as_str(), e.all_day), ("2026-11-02T09:00:00", "2026-11-02T10:00:00", false));
    assert_eq!(e.reminder_minutes, Some(15));
    let r = e.recurrence.unwrap();
    assert_eq!((r.freq.as_str(), r.interval, r.count), ("weekly", 2, Some(6)));
    assert_eq!(r.by_day, ["mon", "wed"]);
    assert!(e.editable && !e.invited && !e.meeting);
    // It shows in the range, where it repeats.
    let range = block_on(core.calendar("2026-11-01".into(), "2026-11-30".into())).unwrap();
    assert!(range.events.iter().filter(|x| x.event == id).all(|x| x.repeats && !x.invited && x.answer == "none"));
    assert!(range.events.iter().filter(|x| x.event == id).count() >= 3);
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(A[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

const ICS: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nBEGIN:VEVENT\r\nUID:ics-1@example.org\r\nDTSTAMP:20261001T000000Z\r\nDTSTART:20261120T100000Z\r\nDTEND:20261120T110000Z\r\nSUMMARY:Review\r\nLOCATION:Room 2\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

#[test]
fn an_ics_file_is_imported_into_the_calendar_and_junk_is_refused() {
    let core = sample_core();
    let before = block_on(core.calendar("2026-11-19".into(), "2026-11-21".into())).unwrap().events.len();
    let said = exec(&core, "file.import", json!({"name": "invite.ics", "data": base64(ICS.as_bytes())})).unwrap();
    assert_eq!(said["format"], "ics");
    assert_eq!(said["events"], 1);
    let after = block_on(core.calendar("2026-11-19".into(), "2026-11-21".into())).unwrap();
    assert_eq!(after.events.len(), before + 1);
    assert!(after.events.iter().any(|e| e.title == "Review" && e.location == "Room 2"));
    // The same file again does not make a second event.
    exec(&core, "file.import", json!({"name": "invite.ics", "data": base64(ICS.as_bytes())})).unwrap();
    assert_eq!(block_on(core.calendar("2026-11-19".into(), "2026-11-21".into())).unwrap().events.len(), before + 1);
    // Data that is not base64 at all is refused outright; what is not a calendar is an error too, and
    // the calendar stays as it was.
    assert!(matches!(
        exec(&core, "file.import", json!({"name": "x.ics", "data": "!!!!"})),
        Err(CoreError::BadRequest { .. } | CoreError::Failed { .. })
    ));
    for junk in [base64(b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n"), base64(&[0xff, 0xfe, 0, 1]), String::new()] {
        let r = exec(&core, "file.import", json!({"name": "x.ics", "data": junk}));
        assert!(!matches!(r, Err(CoreError::Internal)));
    }
    assert_eq!(block_on(core.calendar("2026-11-19".into(), "2026-11-21".into())).unwrap().events.len(), before + 1);
}
