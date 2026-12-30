// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Dismiss and Snooze of an event's reminder, told to the server that keeps the event (#2860).
//! The server's side is written out by hand, as `mailcraft-net` brings it from Microsoft Graph;
//! everyone and everything is invented.

use mailcraft_model::remote::{EventResult, EventsDownload, EventsUploaded, RemoteEvent, RemoteEventKind};
use mailcraft_model::remote_reminders::{ReminderAction, ReminderDo, ReminderOutcome};
use mailcraft_model::{Freq, Id, Mailbox, Recurrence};
use mailcraft_time::{Date, DateTime, Timestamp, Weekday};
use serde_json::{Value, json};

use crate::Session;
use crate::cmd::remote::{apply_event_outcomes, apply_events, event_upload, events_waiting};

/// A zone four hours behind UTC.
const OFFSET: i32 = -240;

/// An instant, by the clock in UTC.
fn at(month: u8, day: u8, hour: u8, minute: u8) -> Timestamp {
    DateTime::new(Date::new(2026, month, day).unwrap(), hour, minute, 0).unwrap().to_timestamp(0)
}

/// Wednesday 2026-10-14, 08:50 here.
fn now() -> Timestamp {
    at(10, 14, 12, 50)
}

struct Rig {
    s: Session,
    account: Id,
    /// "Budget review", once, at nine here today.
    once: Id,
}

/// What the server has in October: "Budget review" and the stand-up, whose occurrence of the day
/// `later` was put off by an hour on its own.
fn october(account: Id, later: Option<u8>) -> EventsDownload {
    let event = |id: &str, title: &str, start: Timestamp| RemoteEvent {
        id: id.into(),
        change_key: format!("ck-{id}"),
        title: title.into(),
        start,
        end: start + 1_800,
        reminder_minutes: Some(15),
        ..Default::default()
    };
    let rule = Recurrence { by_day: vec![Weekday::Mon, Weekday::Wed, Weekday::Fri], ..Recurrence::every(Freq::Weekly) };
    let standup = RemoteEvent {
        kind: RemoteEventKind::SeriesMaster,
        recurrence: Some(rule),
        series_day: Date::new(2026, 10, 5),
        ..event("AAMkSeries-1=", "Stand-up", at(10, 5, 13, 0))
    };
    // Its occurrences, each just as the series has it but for the one put off.
    let instances = [5, 7, 9, 12, 14, 16, 19, 21, 23, 26, 28, 30].map(|day| {
        let (kind, hour) = if later == Some(day) { (RemoteEventKind::Exception, 14) } else { (RemoteEventKind::Occurrence, 13) };
        RemoteEvent {
            kind,
            series: "AAMkSeries-1=".into(),
            original: Some(at(10, day, 13, 0)),
            ..event(&format!("AAMkSeries-1-{day}="), "Stand-up", at(10, day, hour, 0))
        }
    });
    EventsDownload {
        account,
        email: "ada@example.org".into(),
        from: at(10, 1, 0, 0),
        to: at(11, 1, 0, 0),
        complete: true,
        events: [event("AAMkOnce-1=", "Budget review", at(10, 14, 13, 0)), standup].into_iter().chain(instances).collect(),
        ..Default::default()
    }
}

fn rig() -> Rig {
    let mut s = Session::at(Mailbox::with_local_account("Ann", "ann@example.org"), now(), OFFSET);
    let added = s.run("account.add", &json!({"email": "ada@example.org", "kind": "microsoft"})).unwrap();
    let account = added["id"].as_u64().unwrap();
    apply_events(&mut s, &october(account, None)).unwrap();
    let called = |s: &Session, id: &str| s.mailbox.events.values().find(|e| e.origin.id == id).map(|e| e.id).unwrap();
    let once = called(&s, "AAMkOnce-1=");
    // (What made the rig is no step to undo in the tests.)
    s.forget_history();
    Rig { s, account, once }
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// The answer of a server that said `result` to every reminder action of the upload.
fn answer(s: &Session, account: Id, result: EventResult) -> EventsUploaded {
    let upload = event_upload(s, account).unwrap();
    let outcome = |action: &ReminderAction| ReminderOutcome { action: action.clone(), result, error: "said no".into(), ..Default::default() };
    EventsUploaded { account, email: "ada@example.org".into(), reminders: upload.reminders.iter().map(outcome).collect(), ..Default::default() }
}

#[test]
fn a_dismissal_is_noted_and_goes_up_with_the_calendars_changes() {
    let Rig { mut s, account, once } = rig();
    s.dirty = false;
    let said = run(&mut s, "calendar.dismissReminder", json!({"event": once, "occurrence": "2026-10-14T09:00"}));
    assert_eq!(said, json!({"noted": 1, "skipped": 0, "waiting": 1}));
    assert!(s.dirty, "kept in the mailbox file");
    assert!(!s.can_undo(), "not a step of the history: nothing of the event changed");
    let want = ReminderAction { account, remote: "AAMkOnce-1=".into(), start: at(10, 14, 13, 0), at: now(), ..Default::default() };
    assert_eq!(s.mailbox.reminder_actions, std::slice::from_ref(&want));
    // The calendar's next job carries it, though no change to an event waits.
    assert_eq!(events_waiting(&s, account).due, 1);
    let upload = s.calendar_changes(account).expect("something to send");
    assert!(upload.ops.is_empty());
    assert_eq!(upload.reminders, [want]);
    // The server took it: nothing waits any more, and nothing else changed.
    let events = s.mailbox.events.clone();
    let applied = {
        let said = answer(&s, account, EventResult::Done);
        apply_event_outcomes(&mut s, &said)
    }
    .unwrap();
    assert_eq!((applied.reminders.told, applied.reminders.given_up, applied.reminders.failed), (1, 0, 0));
    assert!(applied.messages.is_empty(), "nothing to tell the owner");
    assert!(s.mailbox.reminder_actions.is_empty());
    assert_eq!(s.mailbox.events, events);
    assert!(s.calendar_changes(account).is_none());
}

#[test]
fn a_shared_mailboxs_and_another_kind_of_accounts_reminders_stay_here() {
    let Rig { mut s, account, once } = rig();
    // An account that is no Microsoft one is told nothing.
    s.mailbox.accounts.iter_mut().find(|a| a.id == account).unwrap().oauth = None;
    assert!(!super::told_to_server(&s, once));
    assert!(s.run("calendar.dismissReminder", &json!({"event": once})).is_err());
    // And what waited for it isn't sent.
    s.mailbox.reminder_actions.push(ReminderAction { account, remote: "AAMkOnce-1=".into(), at: now(), ..Default::default() });
    assert!(event_upload(&s, account).unwrap().reminders.is_empty());
    assert_eq!(events_waiting(&s, account).total, 0);
}

#[test]
fn a_snooze_whose_time_came_before_it_could_go_is_not_sent() {
    let Rig { mut s, account, once } = rig();
    run(&mut s, "calendar.snoozeReminder", json!({"event": once, "minutes": 1}));
    assert_eq!(events_waiting(&s, account).due, 1);
    s.clock.now = Some(now() + 61);
    assert!(event_upload(&s, account).unwrap().reminders.is_empty());
    assert_eq!(events_waiting(&s, account).total, 0);
    assert!(s.calendar_changes(account).is_none());
    // A dismissal two weeks old has nothing left to say either.
    run(&mut s, "calendar.dismissReminder", json!({"event": once}));
    s.clock.now = Some(now() + 15 * 86_400);
    assert!(event_upload(&s, account).unwrap().reminders.is_empty());
}

/// CodeRabbit on #2863: a Dismiss or a Snooze is no step to undo, so an undo of something else
/// leaves what the server is still to be told as it is now, never as it was at that step.
#[test]
fn an_undo_leaves_what_the_server_is_still_to_be_told() {
    let Rig { mut s, account, once } = rig();
    run(&mut s, "calendar.snoozeReminder", json!({"event": once, "minutes": 5}));
    run(&mut s, "calendar.new", json!({"title": "Tea", "start": "2026-10-14T16:00", "end": "2026-10-14T16:30"}));
    run(&mut s, "calendar.dismissReminder", json!({"event": once}));
    let waiting = s.mailbox.reminder_actions.clone();
    assert_eq!((waiting.len(), waiting[0].action), (1, ReminderDo::Dismiss));
    let tea = |s: &Session| s.mailbox.events.values().any(|e| e.title == "Tea");
    run(&mut s, "edit.undo", json!({}));
    assert!(!tea(&s));
    assert_eq!(s.mailbox.reminder_actions, waiting, "the dismissal waits, not the snooze it replaced");
    run(&mut s, "edit.redo", json!({}));
    assert!(tea(&s));
    assert_eq!(s.mailbox.reminder_actions, waiting);
    assert_eq!(event_upload(&s, account).unwrap().reminders, waiting);
    // Told since: an undo doesn't bring it back to be told again.
    let said = answer(&s, account, EventResult::Done);
    apply_event_outcomes(&mut s, &said).unwrap();
    run(&mut s, "edit.undo", json!({}));
    assert!(s.mailbox.reminder_actions.is_empty());
}
