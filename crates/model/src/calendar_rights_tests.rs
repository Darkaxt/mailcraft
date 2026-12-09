// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #70: a calendar's owner and rights, and the calendars opened by address: old files, round trips
//! and hostile values.

use serde_json::json;

use crate::calendar::MAX_OWNER_ADDRESS;
use crate::*;

fn calendar(value: serde_json::Value) -> Calendar {
    serde_json::from_value(value).unwrap()
}

#[test]
fn rights_and_owner_survive_a_save_and_reload() {
    let mut mb = Mailbox::with_local_account("Ada", "ada@example.org");
    for (name, rights) in [("Read", Rights::Read), ("Busy", Rights::FreeBusy), ("Edit", Rights::Edit)] {
        let id = mb.alloc_id();
        let owner = Some(CalendarOwner { address: "bo@example.org".into(), name: "Bo".into() });
        mb.calendars.push(Calendar { id, name: name.into(), rights, owner, ..Default::default() });
    }
    let account = mb.accounts[0].id;
    mb.account_mut(account).unwrap().opened_calendars =
        vec![OpenedCalendar { address: "cy@example.org".into(), name: "Cy".into(), color: Rgb(1, 2, 3), ticked: true, ..Default::default() }];
    let bytes = serde_json::to_vec(&mb).unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(!text.contains("read_only"), "the old key is gone");
    let back = from_json(&bytes, 10_000).unwrap();
    assert_eq!(back.calendars, mb.calendars);
    assert_eq!(back.accounts[0].opened_calendars, mb.accounts[0].opened_calendars);
    // The default (edit, no owner) writes nothing.
    let plain = serde_json::to_value(Calendar { id: 1, ..Default::default() }).unwrap();
    assert!(plain.get("rights").is_none() && plain.get("owner").is_none());
}

#[test]
fn hostile_rights_and_owners_are_clamped() {
    assert_eq!(calendar(json!({"id": 1, "rights": "root"})).rights, Rights::Read);
    assert_eq!(calendar(json!({"id": 1, "rights": 7})).rights, Rights::Read);
    assert_eq!(calendar(json!({"id": 1, "rights": " FreeBusy "})).rights, Rights::FreeBusy);
    let huge = "x".repeat(100_000);
    let c = calendar(json!({"id": 1, "owner": {"address": format!("{huge}@example.org"), "name": format!("A\r\nB{huge}")}}));
    let owner = c.owner.unwrap();
    assert!(owner.address.chars().count() <= MAX_OWNER_ADDRESS && owner.name.chars().count() <= MAX_NAME);
    assert!(!owner.name.contains('\n') && !owner.name.contains('\r'));
    assert_eq!(calendar(json!({"id": 1, "owner": {"address": "  ", "name": ""}})).owner, None);
    assert_eq!(calendar(json!({"id": 1, "owner": "bo"})).owner, None);
}
