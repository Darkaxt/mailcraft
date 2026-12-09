// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Snooze (#949) on a mailbox kept on this computer: snoozing, the return at the Return time (also
//! after MailCraft was closed past it), the early return on a reply, the snooze called off by a
//! move, Return now, the undo steps, a source folder that is gone, and hostile parameters. The
//! servers' side is in `snooze_servers_tests`.

use mailcraft_model::{FolderKind, Id, Mailbox, Message};
use serde_json::json;

use super::snooze;
use crate::{Clock, Session};

const NOON: i64 = 1_800_000_000;

struct World {
    s: Session,
    account: Id,
    inbox: Id,
    a: Id,
    b: Id,
}

fn at(s: &mut Session, now: i64) {
    s.clock = Clock { now: Some(now), offset: Some(0), zone: None };
}

fn world() -> World {
    let mut s = Session::new(Mailbox::with_local_account("Ann", "ann@example.org"));
    at(&mut s, NOON);
    let account = s.mailbox.accounts[0].id;
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let mut add = |subject: &str, id: &str| {
        let m = Message {
            account,
            folder: inbox,
            subject: subject.into(),
            message_id: id.into(),
            read: true,
            received: NOON - 5_000,
            ..Default::default()
        };
        s.mailbox.add_message(m).unwrap()
    };
    let (a, b) = (add("Kickoff", "a@example.org"), add("Budget", "b@example.org"));
    World { s, account, inbox, a, b }
}

fn folder_of(s: &Session, id: Id) -> Id {
    s.mailbox.message(id).unwrap().folder
}

#[test]
fn snoozing_moves_the_message_into_a_snoozed_folder_named_in_the_interface_language() {
    let mut w = world();
    let r = w.s.run("mail.snooze", &json!({"ids": [w.a], "until": NOON + 3_600})).unwrap();
    assert_eq!(r["snoozed"], 1);
    let snoozed = w.s.mailbox.snoozed_folder(w.account).unwrap();
    assert_eq!(folder_of(&w.s, w.a), snoozed);
    assert_eq!(w.s.mailbox.folder(snoozed).unwrap().name, "Snoozed");
    let z = w.s.mailbox.message(w.a).unwrap().snooze.unwrap();
    assert_eq!((z.until, z.from, z.returned), (NOON + 3_600, w.inbox, None));
    // The other stays; a second snooze uses the same folder.
    assert_eq!(folder_of(&w.s, w.b), w.inbox);
    w.s.run("mail.snooze", &json!({"ids": [w.b], "until": "2027-01-20T09:00"})).unwrap();
    assert_eq!(folder_of(&w.s, w.b), snoozed);
    assert_eq!(w.s.mailbox.folders.iter().filter(|f| f.name == "Snoozed").count(), 1);
}

#[test]
fn it_comes_back_at_its_return_time_unread_and_marked_with_its_received_date_as_it_was() {
    let mut w = world();
    w.s.run("mail.snooze", &json!({"ids": [w.a], "until": NOON + 600})).unwrap();
    at(&mut w.s, NOON + 599);
    assert_eq!(w.s.run("mail.returnDue", &json!({})).unwrap()["returned"], json!([]));
    assert_ne!(folder_of(&w.s, w.a), w.inbox);
    at(&mut w.s, NOON + 600);
    assert_eq!(w.s.run("mail.returnDue", &json!({})).unwrap()["returned"], json!([w.a]));
    let m = w.s.mailbox.message(w.a).unwrap();
    assert_eq!((m.folder, m.read, m.received), (w.inbox, false, NOON - 5_000));
    assert_eq!(m.snooze.unwrap().returned, Some(NOON + 600));
    // Once: the next step finds nothing due.
    assert_eq!(w.s.run("mail.returnDue", &json!({})).unwrap()["returned"], json!([]));
}

#[test]
fn after_a_restart_past_the_time_it_comes_back_marked_with_when_it_came_back() {
    let mut w = world();
    w.s.run("mail.snooze", &json!({"ids": [w.a], "until": NOON + 600})).unwrap();
    let saved = serde_json::to_string(&w.s.mailbox).unwrap();
    let mut again = Session::new(serde_json::from_str::<Mailbox>(&saved).unwrap());
    at(&mut again, NOON + 90_000);
    assert_eq!(again.run("mail.returnDue", &json!({})).unwrap()["returned"], json!([w.a]));
    let m = again.mailbox.message(w.a).unwrap();
    assert_eq!((m.folder, m.read), (w.inbox, false));
    let z = m.snooze.unwrap();
    // Due at one time, came back at another.
    assert_eq!((z.until, z.returned), (NOON + 600, Some(NOON + 90_000)));
}
