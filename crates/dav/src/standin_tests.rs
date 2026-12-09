// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The stand-in held against the client side of this crate, and the stand-in's own strictness.
use super::*;

const USER: &str = "owner@example.org";
use crate::answer::{Collections, Multistatus};
use crate::request::Endpoint;
use crate::status::{Verdict, classify};

fn event(uid: &str, start: &str) -> String {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nDTSTART:{start}\r\nSUMMARY:x\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n")
}

fn server() -> (StandIn, Endpoint) {
    let s = StandIn::new("https://dav.example.org", USER, "test-only-not-a-secret").unwrap();
    s.add_calendar("work", "Work", false);
    s.add_calendar("shared", "Shared", true);
    s.add_task_list("tasks", "Tasks");
    s.add_address_book("people", "People", false);
    let e = s.endpoint();
    (s, e)
}

fn run(s: &StandIn, r: crate::http::HttpRequest) -> HttpResponse {
    s.exchange(&r).unwrap()
}

#[test]
fn discovery_walk_finds_the_collections() {
    let (s, e) = server();
    s.set_quirks(Quirks { sogo_plain_in_home: true, ..Quirks::default() });
    let root = s.root_url();
    let r = run(&s, e.propfind_principal(&root).unwrap());
    assert_eq!(classify(&r, 0), Verdict::Multistatus);
    let m = Multistatus::parse(r.body(), s.origin(), &root).unwrap();
    let principal = m.entries[0].principal.clone().unwrap();
    let r = run(&s, e.propfind_homes(&principal).unwrap());
    let m = Multistatus::parse(r.body(), s.origin(), &principal).unwrap();
    let (cal_home, card_home) = (m.entries[0].calendar_homes[0].clone(), m.entries[0].addressbook_homes[0].clone());
    let r = run(&s, e.propfind_collections(&cal_home).unwrap());
    let c = Collections::from_listing(Multistatus::parse(r.body(), s.origin(), &cal_home).unwrap());
    let names: Vec<_> = c.calendars.iter().map(|c| c.display_name.clone().unwrap()).collect();
    assert_eq!(names, ["Work", "Shared"]);
    assert_eq!(c.calendars[0].read_only, Some(false));
    assert_eq!(c.calendars[1].read_only, Some(true));
    assert_eq!(c.calendars[0].color, Some([0x33, 0x66, 0xcc]));
    assert!(c.calendars[0].supports_sync() && c.calendars[0].ctag.is_some());
    assert_eq!(c.passed_over, 3, "the home itself, the task list and personal.ics");
    let r = run(&s, e.propfind_collections(&card_home).unwrap());
    let c = Collections::from_listing(Multistatus::parse(r.body(), s.origin(), &card_home).unwrap());
    assert_eq!(c.address_books.len(), 1);
    assert_eq!(c.address_books[0].address_data, ["text/vcard;3.0", "text/vcard;4.0"]);
    assert!(s.violations().is_empty());
}

#[test]
fn a_calendar_syncs_from_nothing_then_by_token_with_removals() {
    let (s, e) = server();
    let c = s.collection_url("work");
    s.put_directly("work", "a.ics", &event("a", "20260301T100000Z")).unwrap();
    s.put_directly("work", "b.ics", &event("b", "20260302T100000Z")).unwrap();
    let r = run(&s, e.sync_collection(&c, None, None).unwrap());
    let m = Multistatus::parse(r.body(), s.origin(), &c).unwrap();
    assert_eq!(m.members().count(), 2);
    let token = m.sync_token.clone().unwrap();
    assert!(!m.truncated);
    s.put_directly("work", "c.ics", &event("c", "20260303T100000Z")).unwrap();
    s.remove_directly("work", "a.ics");
    let r = run(&s, e.sync_collection(&c, Some(&token), None).unwrap());
    let m = Multistatus::parse(r.body(), s.origin(), &c).unwrap();
    assert_eq!(m.entries.len(), 2);
    assert_eq!(m.members().count(), 1);
    assert_eq!(m.entries.iter().filter(|x| x.is_gone()).count(), 1);
    assert_eq!(m.sync_token, s.token("work"));
    assert!(s.violations().is_empty());
}
