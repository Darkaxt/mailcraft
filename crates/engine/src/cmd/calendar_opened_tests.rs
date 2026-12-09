// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #70: calendars opened by address: the commands, what a list from the host does with them, and
//! that nothing but the owner's own list can bring one in.

use mailcraft_model::remote::{CalendarsDownload, OpenedRefusal, OpenedWhy, RemoteCalendar, opened_id};
use mailcraft_model::{CalendarOwner, Id, Rights};
use serde_json::{Value, json};

use crate::Session;
use crate::agent::{Access, Class, access};
use crate::cmd::remote;

const OWNER: &str = "ada@example.org";
const NOW: i64 = 1_791_993_600;

/// A session with a work account that signs in with Microsoft, and its id.
fn served() -> (Session, Id) {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let added = s.run("account.add", &json!({"email": OWNER, "kind": "microsoft", "provider": "microsoft", "tenant": "organizations"})).unwrap();
    (s, added["id"].as_u64().unwrap())
}

fn main_calendar() -> RemoteCalendar {
    RemoteCalendar { id: "c-main".into(), name: "Calendar".into(), main: true, rights: Rights::Edit, ..Default::default() }
}

fn opened(address: &str, name: &str, rights: Rights) -> RemoteCalendar {
    RemoteCalendar {
        id: opened_id(address),
        name: name.into(),
        rights,
        owner: Some(CalendarOwner { address: address.into(), name: name.into() }),
        ..Default::default()
    }
}

fn list(s: &mut Session, account: Id, more: Vec<RemoteCalendar>, refused: Vec<OpenedRefusal>) -> Value {
    let mut calendars = vec![main_calendar()];
    calendars.extend(more);
    let download = CalendarsDownload { account, email: OWNER.into(), complete: true, calendars, refused };
    remote::apply_calendars(s, &download).unwrap()
}

fn open(s: &mut Session, address: &str) -> Result<Value, String> {
    s.run("calendar.openShared", &json!({"address": address})).map_err(|e| e.to_string())
}

fn named(s: &Session, name: &str) -> Option<mailcraft_model::Calendar> {
    s.mailbox.calendars.iter().find(|c| c.name == name).cloned()
}

#[test]
fn an_address_is_opened_and_the_next_list_brings_the_calendar_under_shared_calendars() {
    let (mut s, account) = served();
    let answer = open(&mut s, "cy@example.org").unwrap();
    assert_eq!((answer["address"].as_str(), answer["pending"].as_bool()), (Some("cy@example.org"), Some(true)));
    // Nothing is a calendar yet: the host reads it with the next job.
    assert!(named(&s, "Cy Colleague").is_none());
    assert_eq!(s.mailbox.account(account).unwrap().opened_calendars.len(), 1);
    let picked = s.mailbox.account(account).unwrap().opened_calendars[0].color;
    list(&mut s, account, vec![opened("cy@example.org", "Cy Colleague", Rights::Read)], vec![]);
    let calendar = named(&s, "Cy Colleague").unwrap();
    assert_eq!((calendar.rights, calendar.origin.id.as_str(), calendar.visible, calendar.color), (Rights::Read, "user:cy@example.org", true, picked));
    let groups = crate::cmd::calendar_settings::calendar_groups(&s);
    let shared = groups.iter().find(|g| g.title == "Shared Calendars").expect("a group of Shared Calendars");
    assert_eq!(shared.calendars, [calendar.id]);
    // Its name, colour and tick are kept on the owner's list too.
    let kept = &s.mailbox.account(account).unwrap().opened_calendars[0];
    assert_eq!((kept.name.as_str(), kept.ticked), ("Cy Colleague", true));
    // Changing what is shown, as for any calendar, is kept there as well after the next list.
    s.run("calendar.showCalendar", &json!({"id": calendar.id, "value": false})).unwrap();
    list(&mut s, account, vec![opened("cy@example.org", "Cy Colleague", Rights::Read)], vec![]);
    assert!(!s.mailbox.account(account).unwrap().opened_calendars[0].ticked);
    assert!(!named(&s, "Cy Colleague").unwrap().visible);
}

#[test]
fn a_refusal_adds_nothing_and_a_calendar_that_was_read_before_stays() {
    let (mut s, account) = served();
    open(&mut s, "gus@example.org").unwrap();
    let said = list(&mut s, account, vec![], vec![OpenedRefusal { address: "gus@example.org".into(), why: OpenedWhy::NoRights }]);
    assert_eq!(said["refused"][0]["removed"], true);
    assert_eq!(said["refused"][0]["why"], "noRights");
    assert!(s.mailbox.account(account).unwrap().opened_calendars.is_empty());
    assert!(named(&s, "gus@example.org").is_none());
    // Read once, then refused (the grant was taken back): what is here stays, and so does the entry.
    open(&mut s, "hal@example.org").unwrap();
    list(&mut s, account, vec![opened("hal@example.org", "Hal", Rights::Read)], vec![]);
    let said = list(&mut s, account, vec![], vec![OpenedRefusal { address: "hal@example.org".into(), why: OpenedWhy::NoRights }]);
    assert_eq!(said["refused"][0]["removed"], false);
    assert!(named(&s, "Hal").is_some());
    assert_eq!(s.mailbox.account(account).unwrap().opened_calendars.len(), 1);
    // A refusal about an address that isn't on the list does nothing.
    let said = list(&mut s, account, vec![], vec![OpenedRefusal { address: "stranger@example.org".into(), why: OpenedWhy::NoRights }]);
    assert_eq!(said["refused"].as_array().unwrap().len(), 0);
}

#[test]
fn an_agent_can_open_or_hide_a_calendar_but_removal_needs_delete() {
    for id in ["calendar.openShared", "calendar.hideListedCopy"] {
        assert_eq!(access(id), Some(Access::Safe), "{id}");
    }
    assert_eq!(access("calendar.removeShared"), Some(Access::Owner(Class::Delete)));
    let (s, _) = served();
    let said = crate::agent::describe(&s, "calendar.openShared", &json!({"address": "cy@example.org"}));
    assert!(said.contains("cy@example.org"), "{said}");
    let said = crate::agent::describe(&s, "calendar.hideListedCopy", &json!({"address": "ops@example.org"}));
    assert!(said.starts_with("hide") && said.contains("ops@example.org"), "{said}");
    let said = crate::agent::describe(&s, "calendar.hideListedCopy", &json!({"address": "ops@example.org", "hide": false}));
    assert!(said.starts_with("show again"), "{said}");
}
