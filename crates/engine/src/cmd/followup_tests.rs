// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Follow-up reminders (#948): at a time, and "if nobody replies"; the settle run that raises them
//! once (also late, after a restart), cancels them on a reply from a recipient, and ends them with
//! the flag; Snooze and Dismiss; undo; the composer's plan; what an agent may do; hostile
//! parameters.

use mailcraft_model::{FlagStatus, FolderKind, Id, Mailbox, Message};
use serde_json::{Value, json};

use crate::{Clock, Session};

const NOON: i64 = 1_800_000_000;
const DAY: i64 = 86_400;

struct World {
    s: Session,
    account: Id,
    inbox: Id,
    sent: Id,
    /// A message received.
    got: Id,
    /// A message the owner sent to bob@ and carol@.
    mine: Id,
}

fn at(s: &mut Session, now: i64) {
    s.clock = Clock { now: Some(now), offset: Some(0), zone: None };
}

fn world() -> World {
    let mut s = Session::new(Mailbox::with_local_account("Ann", "ann@example.org"));
    at(&mut s, NOON);
    let account = s.mailbox.accounts[0].id;
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let sent = s.mailbox.folder_of_kind(account, FolderKind::Sent).unwrap();
    let got = s
        .mailbox
        .add_message(Message {
            account,
            folder: inbox,
            subject: "Kickoff".into(),
            message_id: "got@example.org".into(),
            from: mailcraft_model::Address::new("Dan", "dan@example.org"),
            read: true,
            ..Default::default()
        })
        .unwrap();
    let mine = s
        .mailbox
        .add_message(Message {
            account,
            folder: sent,
            subject: "Budget".into(),
            message_id: "mine@example.org".into(),
            from: mailcraft_model::Address::new("Ann", "ann@example.org"),
            to: vec![mailcraft_model::Address::new("Bob", "bob@example.org")],
            cc: vec![mailcraft_model::Address::new("Carol", "Carol@Example.org")],
            read: true,
            ..Default::default()
        })
        .unwrap();
    World { s, account, inbox, sent, got, mine }
}

impl World {
    fn m(&self, id: Id) -> &Message {
        self.s.mailbox.message(id).unwrap()
    }

    fn settle(&mut self, now: i64) -> Value {
        at(&mut self.s, now);
        self.s.run("mail.settleReminders", &json!({})).unwrap()
    }
}

/// The mailbox written to its file and read back, as a restart does.
fn reopen(w: &mut World) {
    let bytes = serde_json::to_vec(&w.s.mailbox).unwrap();
    w.s.mailbox = mailcraft_model::from_json(&bytes, 1_000_000).unwrap();
}

#[test]
fn a_reminder_flags_the_message_and_is_raised_at_its_time() {
    let mut w = world();
    let r = w.s.run("mail.reminder", &json!({"ids": [w.got], "at": NOON + 3_600})).unwrap();
    assert_eq!(r["set"], 1);
    assert_eq!((w.m(w.got).flag, w.m(w.got).flag_due), (FlagStatus::Flagged, Some(NOON + 3_600)));
    // Not yet: nothing is raised, nothing shows.
    assert_eq!(w.settle(NOON + 3_599)["raised"], json!([]));
    assert_eq!(w.s.run("mail.dueReminders", &json!({})).unwrap()["reminders"], json!([]));
    // At its time.
    assert_eq!(w.settle(NOON + 3_600)["raised"], json!([w.got]));
    let due = w.s.run("mail.dueReminders", &json!({})).unwrap();
    assert_eq!(due["reminders"][0]["id"], w.got);
    assert_eq!(due["reminders"][0]["subject"], "Kickoff");
}

#[test]
fn it_is_raised_once_and_dismissing_ends_it() {
    let mut w = world();
    w.s.run("mail.reminder", &json!({"ids": [w.got], "at": NOON + 60})).unwrap();
    assert_eq!(w.settle(NOON + 100)["raised"], json!([w.got]));
    let raised = w.m(w.got).follow_up.unwrap().raised;
    // Later runs raise nothing more, and keep when it was.
    assert_eq!(w.settle(NOON + 200)["raised"], json!([]));
    assert_eq!(w.m(w.got).follow_up.unwrap().raised, raised);
    assert_eq!(w.s.mailbox.due_follow_ups(NOON + 200), vec![w.got]);
    assert_eq!(w.s.run("mail.dismissReminder", &json!({"ids": [w.got]})).unwrap()["dismissed"], 1);
    assert!(w.s.mailbox.due_follow_ups(NOON + 300).is_empty());
    assert_eq!(w.settle(NOON + 400)["raised"], json!([]));
    // Dismissed, it stays flagged until the flag is cleared.
    assert_eq!(w.m(w.got).flag, FlagStatus::Flagged);
}

#[test]
fn one_that_fell_due_while_closed_is_raised_once_at_the_next_start() {
    let mut w = world();
    w.s.run("mail.reminder", &json!({"ids": [w.got], "at": NOON + 3_600})).unwrap();
    w.s.run("mail.reminder", &json!({"ids": [w.mine], "days": 2, "ifNoReply": true})).unwrap();
    reopen(&mut w);
    // Opened two weeks later.
    let r = w.settle(NOON + 14 * DAY);
    let mut raised: Vec<u64> = serde_json::from_value(r["raised"].clone()).unwrap();
    raised.sort_unstable();
    assert_eq!(raised, [w.got, w.mine]);
    assert_eq!(w.m(w.mine).flag, FlagStatus::Flagged);
    // Saved and opened again: not raised again, still showing until dismissed.
    reopen(&mut w);
    assert_eq!(w.settle(NOON + 14 * DAY + 60)["raised"], json!([]));
    assert_eq!(w.s.mailbox.due_follow_ups(NOON + 14 * DAY + 60).len(), 2);
}

#[test]
fn snooze_puts_it_off_and_survives_a_restart() {
    let mut w = world();
    w.s.run("mail.reminder", &json!({"ids": [w.got], "at": NOON + 60})).unwrap();
    w.settle(NOON + 60);
    at(&mut w.s, NOON + 120);
    assert_eq!(w.s.run("mail.postponeReminder", &json!({"ids": [w.got], "minutes": 10})).unwrap()["postponed"], 1);
    assert!(w.s.mailbox.due_follow_ups(NOON + 121).is_empty());
    reopen(&mut w);
    assert!(w.s.mailbox.due_follow_ups(NOON + 120 + 599).is_empty());
    // Back when the time is up, and not raised a second time for it.
    assert_eq!(w.s.mailbox.due_follow_ups(NOON + 120 + 600), vec![w.got]);
    assert_eq!(w.settle(NOON + 800)["raised"], json!([]));
    // Nothing to put off when nothing is showing.
    w.s.run("mail.dismissReminder", &json!({"ids": [w.got]})).unwrap();
    assert!(w.s.run("mail.postponeReminder", &json!({"ids": [w.got], "minutes": 5})).is_err());
}
