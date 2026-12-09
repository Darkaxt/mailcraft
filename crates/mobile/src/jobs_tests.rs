// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The calendar and Microsoft To Do kept in step by the phone on its own (MB3.18): a core over a
//! fake platform, a Microsoft account, and runners that play the Graph stand-in (they ask no
//! server). Nothing here leaves this machine.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use mailcraft_engine::sync_driver::Permission as Perm;
use mailcraft_host::graph::{GraphRequest, GraphResult};
use mailcraft_host::tasks::{TasksJob, TasksResult};
use mailcraft_model::remote::{EventsDownload, RemoteEvent};
use mailcraft_model::remote_tasks::{RemoteTask, RemoteTaskList, TasksDownload};
use serde_json::json;

use crate::fake_tests::{FakePlatform, block_on};
use crate::jobs::Runners;
use crate::sync_tests::{drain, signed_in, stand_in};
use crate::{Core, Event, NetworkKind};

/// What the runners were handed.
#[derive(Default)]
struct Seen {
    calendar: Mutex<Vec<GraphRequest>>,
    tasks: Mutex<Vec<TasksJob>>,
}

/// An event two hours from now with a reminder, and a to-do: what the stand-in has. `consent`: the
/// sign-in doesn't cover the to-dos.
fn runners(seen: Arc<Seen>, consent: bool) -> Runners {
    let (calendar_seen, tasks_seen) = (seen.clone(), seen);
    Runners {
        calendar: Arc::new(move |req: GraphRequest| {
            let (from, to) = req.calendar.unwrap_or_default();
            let start = mailcraft_time::now() + 2 * 3600;
            let events = EventsDownload {
                account: req.account.id,
                email: req.account.email.clone(),
                from,
                to,
                complete: true,
                events: vec![RemoteEvent {
                    id: "e-1".into(),
                    change_key: "ck".into(),
                    title: "Standup".into(),
                    start,
                    end: start + 1800,
                    reminder_minutes: Some(15),
                    ..Default::default()
                }],
                ..Default::default()
            };
            let account = req.account.id;
            calendar_seen.calendar.lock().unwrap().push(req);
            GraphResult { account, events: Some(events), ..Default::default() }
        }),
        tasks: Arc::new(move |job: TasksJob| {
            let account = job.account.id;
            let email = job.account.email.clone();
            tasks_seen.tasks.lock().unwrap().push(job);
            if consent {
                return TasksResult { account, consent_needed: true, ..Default::default() };
            }
            let download = TasksDownload {
                account,
                email,
                complete: true,
                lists: vec![RemoteTaskList { id: "l-1".into(), complete: true, shared: false }],
                tasks: vec![RemoteTask { id: "t-1".into(), list: "l-1".into(), title: "Buy stamps".into(), ..Default::default() }],
            };
            TasksResult { account, download: Some(download), ..Default::default() }
        }),
    }
}

fn core(consent: bool) -> (Arc<Core>, Arc<crate::fake_tests::FakePlatform>, u64, Arc<Seen>) {
    let (runner, _) = stand_in();
    let (core, platform, account) = signed_in(runner);
    let seen = Arc::new(Seen::default());
    core.sync.set_job_runners(runners(seen.clone(), consent));
    (core, platform, account, seen)
}

fn titles(core: &Core) -> (Vec<String>, Vec<String>) {
    block_on(
        core.call(|s| {
            Ok((s.mailbox.events.values().map(|e| e.title.clone()).collect(), s.mailbox.tasks.values().map(|t| t.title.clone()).collect()))
        }),
    )
    .unwrap()
}

#[test]
fn a_background_run_brings_the_calendar_and_the_to_dos_with_the_mail_and_moves_the_reminders() {
    let (core, _, account, seen) = core(false);
    let summary = block_on(core.background_sync(10_000)).unwrap();
    assert!(summary.ran && summary.finished && summary.errors.is_empty(), "{summary:?}");
    // The round waited for both: what they brought is in when it returns.
    let (events, tasks) = titles(&core);
    assert!(events.contains(&"Standup".to_string()), "{events:?}");
    assert!(tasks.contains(&"Buy stamps".to_string()), "{tasks:?}");
    {
        let calendar = seen.calendar.lock().unwrap();
        assert_eq!(calendar.len(), 1);
        // The calendar alone, with the sign-in the round had, and nothing of the mail or the Favorites.
        assert_eq!((calendar[0].account.id, calendar[0].refresh.as_str()), (account, "stored-refresh"));
        assert!(calendar[0].mail.is_none() && calendar[0].outbox.is_empty() && !calendar[0].favorites);
        let tasks = seen.tasks.lock().unwrap();
        assert_eq!((tasks.len(), tasks[0].refresh.as_str()), (1, "stored-refresh"));
    }
    let _ = block_on(core.call(|_| Ok(())));
    let events = drain(&core);
    assert!(events.iter().any(|e| matches!(e, Event::ReminderScheduleChanged)), "{events:?}");
    assert!(!format!("{events:?}").contains("stored-refresh"));
    let working = block_on(core.call(move |s| Ok(s.driver.tasks.perm.get(&account).cloned()))).unwrap();
    assert_eq!(working, Some(Perm::Given));
}

#[test]
fn a_task_that_exists_only_on_the_phone_is_not_sent_unasked() {
    let (core, _, _, seen) = core(false);
    block_on(core.execute("tasks.new".into(), json!({"title": "Only here"}).to_string())).unwrap();
    block_on(core.background_sync(10_000)).unwrap();
    let tasks = seen.tasks.lock().unwrap();
    assert_eq!(tasks.len(), 1);
    assert!(tasks[0].upload.ops.is_empty(), "the owner hasn't said where it goes");
}

#[test]
fn nothing_starts_with_no_network_or_while_working_offline() {
    let (core, platform, _, seen) = core(false);
    *platform.net.lock().unwrap() = NetworkKind::Offline;
    let sync = core.sync.clone();
    block_on(core.call(move |s| {
        sync.tick(s);
        Ok(())
    }))
    .unwrap();
    *platform.net.lock().unwrap() = NetworkKind::Online { metered: false, data_saving: false };
    let sync = core.sync.clone();
    block_on(core.call(move |s| {
        s.prefs.offline = true;
        sync.tick(s);
        Ok(())
    }))
    .unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert!(seen.calendar.lock().unwrap().is_empty() && seen.tasks.lock().unwrap().is_empty());
}

#[test]
fn to_dos_that_came_with_somebody_elses_sign_in_are_refused_whole() {
    let (core, platform, _, seen) = core(false);
    let inner = runners(seen, false);
    let tasks = inner.tasks.clone();
    core.sync.set_job_runners(Runners {
        calendar: inner.calendar,
        tasks: Arc::new(move |job| {
            let mut result = tasks(job);
            result.tokens =
                Some(mailcraft_model::sync::Tokens { refresh: "bobs-refresh".into(), email: "bob@elsewhere.example".into(), ..Default::default() });
            result
        }),
    });
    let summary = block_on(core.background_sync(10_000)).unwrap();
    assert!(summary.errors.iter().any(|e| e.contains("somebody else")), "{summary:?}");
    let (events, tasks) = titles(&core);
    // The calendar's own answer is taken in; nothing of the to-dos'.
    assert!(events.contains(&"Standup".to_string()), "{events:?}");
    assert!(!tasks.contains(&"Buy stamps".to_string()), "{tasks:?}");
    // Their token is kept nowhere: not in the credential store, not in the session.
    assert!(!platform.secrets.kept.lock().unwrap().iter().any(|(_, v)| v == "bobs-refresh"));
    let perm = block_on(core.call(|s| Ok(s.driver.tasks.perm.values().cloned().collect::<Vec<Perm>>()))).unwrap();
    assert!(!perm.contains(&Perm::Given), "nothing learnt from it: {perm:?}");
}
