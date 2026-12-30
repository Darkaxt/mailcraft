// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The groups of new-mail notifications (#3401): one for each account, told again in place with
//! the total, a message read leaves, an empty group goes, and the privacy switch says nothing
//! of the mail. Every address and message is invented.

use mailcraft_engine::Session;
use mailcraft_engine::arrivals::Arrival;
use mailcraft_model::{FolderKind, Message};
use serde_json::json;

use crate::notices::Notices;
use crate::{Event, NotificationRecord};

/// Two accounts, each with an Inbox; the ids of their Inboxes.
fn two_accounts() -> (Session, [(u64, u64); 2]) {
    let mut s = Session::empty();
    let mut out = [(0, 0); 2];
    for (n, email) in ["one@example.org", "two@example.org"].iter().enumerate() {
        let account = s.run("account.add", &json!({"email": email, "kind": "local"})).unwrap()["id"].as_u64().unwrap();
        out[n] = (account, s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap());
    }
    (s, out)
}

/// `n` unread messages in the Inbox, as arrivals.
fn arrive(s: &mut Session, (account, inbox): (u64, u64), n: usize, tag: &str) -> Vec<Arrival> {
    (0..n)
        .map(|i| {
            let m = Message { account, folder: inbox, subject: format!("{tag} {i}"), ..Message::default() };
            let id = s.mailbox.add_message(m).unwrap();
            Arrival { message: id, account, folder: inbox, sender: "Ada Lovelace".into(), subject: format!("{tag} {i}"), rule: false }
        })
        .collect()
}

fn told(events: &[Event]) -> Vec<NotificationRecord> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Notification { notification } => Some(notification.clone()),
            _ => None,
        })
        .collect()
}

fn summaries(events: &[Event]) -> Vec<NotificationRecord> {
    told(events).into_iter().filter(|n| n.group.as_ref().is_some_and(|g| g.summary)).collect()
}

fn cancelled(events: &[Event]) -> Vec<(u64, Option<u64>)> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::NoticeCancelled { account, message } => Some((*account, *message)),
            _ => None,
        })
        .collect()
}

#[test]
fn only_the_newest_few_have_a_notification_of_their_own_and_the_rest_are_taken_away() {
    let (mut s, [one, _]) = two_accounts();
    let mut notices = Notices::default();
    let found = arrive(&mut s, one, 5, "a");
    let first = notices.add(&s, &found, false);
    let own: Vec<_> = told(&first).into_iter().filter(|n| n.message.is_some()).collect();
    assert_eq!(own.len(), 3, "{first:?}");
    assert!(own.iter().all(|n| !n.group.as_ref().unwrap().summary && !n.group.as_ref().unwrap().quiet));
    let found = arrive(&mut s, one, 2, "b");
    let second = notices.add(&s, &found, false);
    assert_eq!(cancelled(&second).len(), 2, "two of the older three make room: {second:?}");
    assert!(summaries(&second)[0].group.as_ref().unwrap().quiet, "the summary's update does not sound; the new ones do");
    assert_eq!(summaries(&second)[0].body, "7 new messages");
    // The same arrivals again change nothing.
    assert_eq!(told(&notices.add(&s, &found, false)).len(), 0);
}

#[test]
fn a_restart_gives_the_group_back_and_nothing_is_counted_twice() {
    let (mut s, [one, _]) = two_accounts();
    let mut first = Notices::default();
    let found = arrive(&mut s, one, 4, "a");
    let state = summaries(&first.add(&s, &found, false))[0].group.as_ref().unwrap().state.clone();
    // A new process: the app gives back what the summary carried; one message was read meanwhile.
    s.run("mail.markRead", &json!({"ids": [found[0].message]})).unwrap();
    let mut second = Notices::default();
    second.resume(one.0, &state);
    second.resume(one.0, "garbage");
    let after = second.settle(&s, false);
    assert_eq!(summaries(&after)[0].body, "3 new messages");
    // The same arrivals told of again after the restart are not counted twice.
    assert!(summaries(&second.add(&s, &found[1..], false)).is_empty());
    // A state that is not one is nothing.
    let mut third = Notices::default();
    third.resume(one.0, "x|1.2");
    third.resume(one.0, &"9".repeat(300_000));
    assert!(third.settle(&s, false).is_empty());
}

#[test]
fn the_privacy_switch_says_new_mail_and_nothing_else_in_the_group_too() {
    let (mut s, [one, _]) = two_accounts();
    let mut notices = Notices::default();
    let found = arrive(&mut s, one, 5, "Secret plan");
    let events = notices.add(&s, &found, true);
    let all = told(&events);
    assert_eq!(all.len(), 1, "{events:?}");
    assert_eq!((all[0].title.as_str(), all[0].body.as_str(), all[0].message), ("New mail", "", None));
    assert!(!all[0].group.as_ref().unwrap().quiet);
    let text = format!("{all:?}");
    assert!(!text.contains("Ada") && !text.contains("Secret") && !text.contains("example.org") && !text.contains('5'), "{text}");
    s.run("mail.markRead", &json!({"ids": [found[0].message]})).unwrap();
    let again = told(&notices.settle(&s, true));
    assert_eq!((again[0].title.as_str(), again[0].body.as_str()), ("New mail", ""));
    assert!(again[0].group.as_ref().unwrap().quiet);
}

#[test]
fn a_state_beyond_its_limit_keeps_the_newest_and_is_never_read_back_larger() {
    let (mut s, [one, _]) = two_accounts();
    let found = arrive(&mut s, one, 40_000, "flood");
    let state = summaries(&Notices::default().add(&s, &found, false))[0].group.as_ref().unwrap().state.clone();
    assert!(state.len() <= 256 * 1024, "{}", state.len());
    let mut second = Notices::default();
    second.resume(one.0, &state);
    let last = found.last().unwrap().message;
    s.run("mail.markRead", &json!({"ids": [last]})).unwrap();
    assert!(second.settle(&s, false).iter().any(|e| matches!(e, Event::NoticeCancelled { message: Some(m), .. } if *m == last)));
}

#[test]
fn a_swipe_of_a_summary_leaves_the_mail_that_came_after_it() {
    let (mut s, [one, _]) = two_accounts();
    let mut notices = Notices::default();
    let first = arrive(&mut s, one, 3, "a");
    let swiped = summaries(&notices.add(&s, &first, false))[0].group.as_ref().unwrap().state.clone();
    // More mail came, and the swipe reaches the core only now.
    let later = arrive(&mut s, one, 2, "b");
    notices.add(&s, &later, false);
    let after = notices.forget(&s, one.0, &swiped, false);
    let told = summaries(&after);
    assert_eq!((told[0].body.as_str(), told[0].group.as_ref().unwrap().quiet), ("2 new messages", true));
    assert!(cancelled(&after).is_empty(), "{after:?}");
    // A swipe of what it stood for again changes nothing; the rest is still followed.
    assert!(notices.forget(&s, one.0, &swiped, false).is_empty());
    s.run("mail.markRead", &json!({"ids": [later[0].message, later[1].message]})).unwrap();
    assert_eq!(cancelled(&notices.settle(&s, false)).last(), Some(&(one.0, None)));
}
