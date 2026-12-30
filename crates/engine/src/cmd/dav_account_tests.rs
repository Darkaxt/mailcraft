// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An account's calendar and contacts servers (#209): the switch, the settings, the refusals.

use mailcraft_model::{DavCollectionState, Id};
use serde_json::json;

use crate::agent::{Access, Class, classify};
use crate::{CmdError, Session};

const SYNC: [&str; 4] = ["sync.davRequest", "sync.applyDav", "sync.davChanges", "sync.applyDavUploaded"];

/// A session with an IMAP account and the feature switched on.
fn session() -> (Session, Id) {
    let mut s = Session::empty();
    s.dav_enabled = true;
    let id = s
        .run("account.add", &json!({"email": "ada@example.org", "incoming": {"host": "imap.example.org"}, "outgoing": {"host": "smtp.example.org"}}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    (s, id)
}

fn set(s: &mut Session, id: Id) {
    let said = s
        .run(
            "account.davSet",
            &json!({"id": id, "calendarHomes": ["https://dav.example.org/cal/ada/"], "contactHomes": ["https://cards.example.org/ada/"], "username": " ada "}),
        )
        .unwrap();
    assert_eq!((said["origins"].clone(), said["changedServer"].clone()), (json!(2), json!(false)));
}

#[test]
fn the_commands_are_there_and_switched_off_until_the_host_says() {
    let mut s = Session::empty();
    assert!(!s.dav_enabled, "off until a host switches it on");
    let id = s.run("account.add", &json!({"email": "ada@example.org", "incoming": {"host": "imap.example.org"}})).unwrap()["id"].as_u64().unwrap();
    for command in ["account.davSet", "sync.davRequest", "sync.applyDav", "sync.davChanges", "sync.applyDavUploaded"] {
        assert!(s.registry.get(command).is_some(), "{command}");
        assert!(!s.enabled(command), "{command}");
        let said = s.run(command, &json!({"id": id, "calendarHomes": ["https://dav.example.org/"]}));
        assert!(matches!(said, Err(CmdError::Disabled(_))), "{command}: {said:?}");
    }
    assert!(s.mailbox.account(id).unwrap().dav.is_none(), "nothing was kept");
    // Turning it off is always allowed: settings a file brought can be put away.
    assert!(s.enabled("account.davOff"));
    assert_eq!(s.run("account.davOff", &json!({"id": id})).unwrap()["off"], false);
    s.dav_enabled = true;
    assert!(s.enabled("account.davSet"));
}

#[test]
fn the_desktop_app_lets_each_account_say_unless_it_is_told_to_read_only_or_nothing() {
    let mut s = Session::empty();
    assert!(!s.dav_may_send());
    for (said, reads, writes) in [
        (None, true, true),
        (Some(""), true, true),
        (Some("yes"), true, false),
        (Some("read"), true, false),
        (Some("0"), false, false),
        (Some("1"), true, true),
    ] {
        s.switch_dav(said);
        assert_eq!((s.dav_enabled, s.dav_may_send()), (reads, writes), "{said:?}");
    }
    s.dav_enabled = false;
    assert!(!s.dav_may_send(), "nothing goes up to a server that isn't read");
}

#[test]
fn settings_are_kept_changed_and_put_away() {
    let (mut s, id) = session();
    set(&mut s, id);
    let dav = s.mailbox.account(id).unwrap().dav.clone().unwrap();
    assert_eq!((dav.calendar_homes.len(), dav.contact_homes.len(), dav.username.as_str()), (1, 1, "ada"));
    // What isn't named stays; the password flag is no other server.
    s.mailbox
        .account_mut(id)
        .unwrap()
        .dav
        .as_mut()
        .unwrap()
        .collections
        .push(DavCollectionState { href: "https://dav.example.org/cal/ada/w/".into(), ..Default::default() });
    let said = s.run("account.davSet", &json!({"id": id, "separatePassword": true})).unwrap();
    assert_eq!(said["changedServer"], false);
    let dav = s.mailbox.account(id).unwrap().dav.clone().unwrap();
    assert!(dav.separate_password && dav.collections.len() == 1 && dav.calendar_homes.len() == 1);
    // Another home is another server: what was known of the old one's collections is forgotten.
    let said = s.run("account.davSet", &json!({"id": id, "calendarHomes": ["https://dav2.example.org/cal/"]})).unwrap();
    assert_eq!(said["changedServer"], true);
    let dav = s.mailbox.account(id).unwrap().dav.clone().unwrap();
    assert!(dav.collections.is_empty() && dav.contact_homes.len() == 1);
    // Away it goes, and it was one.
    assert_eq!(s.run("account.davOff", &json!({"id": id})).unwrap()["off"], true);
    assert!(s.mailbox.account(id).unwrap().dav.is_none());
    assert_eq!(s.run("account.davOff", &json!({"id": id})).unwrap()["off"], false);
}

#[test]
fn an_agent_may_not_choose_where_a_password_goes() {
    let (s, id) = session();
    assert_eq!(classify(&s, "account.davSet", &json!({"id": id})), Access::Owner(Class::Accounts));
    // Turning DAV off sends nothing anywhere and is undone by turning it on (the fork's policy).
    assert_eq!(classify(&s, "account.davOff", &json!({"id": id})), Access::Safe);
    for command in SYNC {
        assert_eq!(classify(&s, command, &json!({})), Access::Never, "{command}");
    }
}
