// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A shared mailbox's calendars in the mailbox (#70): they are the shared mailbox's own, listed
//! with it, read and not changed here, never reminded of, and gone with it.

use mailcraft_model::remote::{CalendarsDownload, RemoteCalendar};
use mailcraft_model::{CalendarOwner, Id, Rights};
use serde_json::json;

use super::{apply_calendars, ensure_shared_calendars, server_calendar_id};
use crate::Session;
use crate::cmd::calendar_settings::calendar_groups;

const NOW: i64 = 1_791_993_600;
const OWNER: &str = "owner@example.org";
const SHARED: &str = "support@example.org";

/// An owner's account that signs in with Microsoft, with its own calendars listed, and a shared
/// mailbox opened under it. Their ids.
fn served() -> (Session, Id, Id) {
    let mut s = Session::at(mailcraft_model::Mailbox::with_local_account("", ""), NOW, 0);
    let owner = s.run("account.add", &json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let all = vec![RemoteCalendar {
        id: "own-main".into(),
        name: "Calendar".into(),
        main: true,
        rights: Rights::Edit,
        owner: Some(CalendarOwner { address: OWNER.into(), name: "Owner".into() }),
        ..Default::default()
    }];
    apply_calendars(&mut s, &CalendarsDownload { account: owner, email: OWNER.into(), complete: true, calendars: all, ..Default::default() })
        .unwrap();
    let shared = s.run("account.addSharedMailbox", &json!({"address": SHARED})).unwrap()["id"].as_u64().unwrap();
    (s, owner, shared)
}

fn listing(account: Id, rights: Rights) -> CalendarsDownload {
    let owner = Some(CalendarOwner { address: SHARED.into(), name: "Support".into() });
    let all = vec![
        RemoteCalendar { id: "sh-main".into(), name: "Calendar".into(), main: true, rights, owner: owner.clone(), ..Default::default() },
        RemoteCalendar { id: "sh-rota".into(), name: "Rota".into(), rights, owner, ..Default::default() },
    ];
    CalendarsDownload { account, email: SHARED.into(), complete: true, calendars: all, ..Default::default() }
}

fn calendar_named(s: &Session, account: Id, name: &str) -> mailcraft_model::Calendar {
    s.mailbox.calendars.iter().find(|c| c.origin.account == account && c.name == name).cloned().unwrap_or_else(|| panic!("no {name}"))
}

#[test]
fn a_shared_mailbox_has_a_calendar_to_tick_and_its_own_list_is_unticked_under_my_calendars() {
    let (mut s, owner, shared) = served();
    // Added: its main calendar is there to tick, unticked and read only, named for its address.
    let placeholder = calendar_named(&s, shared, SHARED);
    assert!(!placeholder.visible && placeholder.origin.id.is_empty() && placeholder.rights == Rights::Read);
    assert!(!ensure_shared_calendars(&mut s), "once is enough");
    // Only the account's own main calendar is ticked to begin with.
    assert!(calendar_named(&s, owner, "Calendar").visible);

    // The server lists it: the main one is the placeholder as the server names it, and the rest
    // come unticked.
    apply_calendars(&mut s, &listing(shared, Rights::Edit)).unwrap();
    let mine: Vec<(String, bool)> = s.mailbox.calendars.iter().filter(|c| c.origin.account == shared).map(|c| (c.name.clone(), c.visible)).collect();
    assert_eq!(mine, vec![("Calendar".to_string(), false), ("Rota".to_string(), false)]);
    // Listed under My Calendars with the mailbox's address, not under Shared Calendars.
    let groups: Vec<(String, Vec<String>)> = calendar_groups(&s)
        .iter()
        .filter(|g| g.account != 0)
        .map(|g| (g.title.clone(), g.calendars.iter().map(|id| s.mailbox.calendar(*id).map(|c| c.name.clone()).unwrap_or_default()).collect()))
        .collect();
    assert_eq!(
        groups,
        vec![
            ("My Calendars (owner@example.org)".to_string(), vec!["Calendar".to_string()]),
            ("My Calendars (support@example.org)".to_string(), vec!["Calendar".to_string(), "Rota".to_string()]),
        ]
    );
    // A list of the mailbox's is its own: it doesn't take the owner's calendars away, nor the other way.
    apply_calendars(
        &mut s,
        &CalendarsDownload {
            account: owner,
            email: OWNER.into(),
            complete: true,
            calendars: vec![RemoteCalendar { id: "x".into(), name: "Calendar".into(), main: true, ..Default::default() }],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(s.mailbox.calendars.iter().filter(|c| c.origin.account == shared).count(), 2);
    // A list for the wrong address is not taken in.
    let mut stranger = listing(shared, Rights::Edit);
    stranger.email = "other@example.org".into();
    assert!(apply_calendars(&mut s, &stranger).is_err());
}

#[test]
fn a_shared_mailbox_is_never_where_new_items_go() {
    let (mut s, owner, shared) = served();
    apply_calendars(&mut s, &listing(shared, Rights::Edit)).unwrap();
    let main_of = |account: Id| s.mailbox.calendars.iter().find(|c| c.origin.account == account && c.origin.id.is_empty()).map(|c| c.id);
    assert_eq!(server_calendar_id(&s.mailbox), main_of(owner));
    // Even where the owner's own has not been listed (yet): there is nowhere on a server to put it.
    s.mailbox.calendars.retain(|c| c.origin.account != owner);
    assert_eq!(server_calendar_id(&s.mailbox), None);
}
