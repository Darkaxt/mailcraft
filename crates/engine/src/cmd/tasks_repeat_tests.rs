// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tasks that repeat (#3122): completing one makes the next.

use mailcraft_model::{Freq, Id, LocalTasks, Recurrence, Task, TaskRepeat};
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use super::tasks_remote::local_task_count;
use crate::Session;

fn d(year: i32, month: u8, day: u8) -> Date {
    Date::new(year, month, day).unwrap()
}

/// The sample at noon on `day`, UTC.
fn session(day: Date) -> Session {
    let now = DateTime { hour: 12, ..DateTime::at_midnight(day) }.to_timestamp(0);
    Session::at(crate::sample::mailbox(now, 0), now, 0)
}

fn on(s: &mut Session, day: Date) {
    s.clock.now = Some(DateTime { hour: 12, ..DateTime::at_midnight(day) }.to_timestamp(0));
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn made(s: &mut Session, params: Value) -> Id {
    let mut params = params;
    params["account"] = json!(0);
    run(s, "tasks.new", params)["id"].as_u64().unwrap()
}

/// Completes it; the task that follows, if one does.
fn complete(s: &mut Session, id: Id) -> Option<Id> {
    run(s, "tasks.complete", json!({"id": id, "value": true}))["next"].as_u64()
}

fn due(s: &Session, id: Id) -> Date {
    s.mailbox.task(id).unwrap().due.unwrap()
}

#[test]
fn completing_a_task_that_repeats_makes_the_next_one() {
    let mut s = session(d(2026, 12, 14));
    let id = made(
        &mut s,
        json!({"title": "Water the plants", "notes": "All of them", "due": "2026-12-14", "start": "2026-12-12", "reminder": "2026-12-14T09:00",
            "importance": "high", "categories": ["Blue category"], "recurrence": {"freq": "weekly"}}),
    );
    let before = s.mailbox.tasks.len();
    let next = complete(&mut s, id).unwrap();
    assert_eq!(s.mailbox.tasks.len(), before + 1);
    let (old, new) = (s.mailbox.task(id).unwrap(), s.mailbox.task(next).unwrap());
    assert!(old.is_complete() && old.repeat.is_none() && old.due == Some(d(2026, 12, 14)));
    assert_eq!((new.due, new.start, new.completed), (Some(d(2026, 12, 21)), Some(d(2026, 12, 19)), None));
    assert_eq!((&new.title, &new.notes, new.importance, &new.categories), (&old.title, &old.notes, old.importance, &old.categories));
    assert_eq!(s.local(new.reminder.unwrap()).iso(), "2026-12-21T09:00:00");
    // What the answer says of it.
    let told = run(&mut s, "tasks.get", json!({"id": next}));
    assert_eq!((&told["recurrence"]["rule"]["freq"], &told["recurrence"]["text"]), (&json!("weekly"), &json!("Every week on Monday")));
    // Done with already: marked incomplete and complete again, it makes no other.
    run(&mut s, "tasks.complete", json!({"id": id, "value": false}));
    assert_eq!(complete(&mut s, id), None);
    assert_eq!(s.mailbox.tasks.len(), before + 1);
}

#[test]
fn days_no_calendar_has_in_a_file_never_panic() {
    let mut s = session(d(2026, 12, 16));
    let odd = |year: i32| Date { year, month: 1, day: 1 };
    for freq in [Freq::Daily, Freq::Weekly, Freq::Monthly, Freq::Yearly] {
        for (first, day) in [(i32::MIN, 2026), (i32::MAX, 2026), (2026, i32::MIN), (2026, 9999), (i32::MIN, i32::MIN)] {
            let repeat = Some(TaskRepeat { rule: Recurrence::every(freq), first: odd(first), day: odd(day), remind_at: Some(u16::MAX) });
            let id = s.mailbox.add_task(Task { title: "Odd".into(), repeat, ..Default::default() });
            run(&mut s, "tasks.complete", json!({"id": id}));
        }
    }
}

#[test]
fn only_a_task_on_this_computer_repeats_and_it_stays_here() {
    let mut s = session(d(2026, 12, 16));
    let account = json!({"email": "work@example.org", "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"});
    let account = run(&mut s, "account.add", account)["id"].as_u64().unwrap();
    let there = json!({"title": "There", "account": account, "recurrence": {"freq": "daily"}});
    assert!(s.run("tasks.new", &there).is_err());
    let id = run(&mut s, "tasks.new", json!({"title": "There", "account": account}))["id"].as_u64().unwrap();
    assert!(s.run("tasks.edit", &json!({"id": id, "recurrence": {"freq": "daily"}})).is_err());
    run(&mut s, "tasks.edit", json!({"id": id, "recurrence": null}));
    // The offer to send the tasks of this computer leaves it out, and so does the yes.
    s.mailbox.tasks.clear();
    s.mailbox.local_tasks = LocalTasks::Unasked;
    let daily = s.mailbox.add_task(Task {
        title: "Here".into(),
        due: Some(d(2026, 12, 16)),
        repeat: TaskRepeat::starting(Recurrence::every(Freq::Daily), d(2026, 12, 16)),
        ..Default::default()
    });
    let once = s.mailbox.add_task(Task { title: "Once".into(), ..Default::default() });
    assert_eq!(local_task_count(&s.mailbox), 1);
    run(&mut s, "tasks.sendLocal", json!({"account": account}));
    assert_eq!((s.mailbox.task(once).unwrap().origin.account, s.mailbox.task(daily).unwrap().origin.account), (account, 0));
    // The next one is of this computer too.
    let next = complete(&mut s, daily).unwrap();
    assert!(s.mailbox.task(next).unwrap().origin.is_local());
}
