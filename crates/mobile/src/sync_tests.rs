// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Send/Receive through the binding: a core over a fake platform, a Microsoft account, and a
//! runner that plays the Graph stand-in (it asks no server). Nothing here leaves this machine.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use mailcraft_engine::Session;
use mailcraft_engine::sync_driver::waiting_to_go;
use mailcraft_host::graph::{GraphRequest, GraphResult};
use mailcraft_host::secrets::secret_key;
use mailcraft_host::sync::SendReceive;
use mailcraft_model::sync::{
    FolderListing, GraphFolder, GraphMailResult, GraphMessage, MessageChangeDone, MessageOutcome, MessagePage, ServerMessage, Tokens,
};
use mailcraft_model::{Address, FolderKind};
use serde_json::json;

use crate::fake_tests::{FakePlatform, block_on};
use crate::{Core, CoreError, Event, NetworkKind, NotificationTopic};

const EMAIL: &str = "owner@example.org";

/// A session with one Microsoft account and no clock of its own for rounds.
fn session() -> Session {
    let mut s = Session::empty();
    s.run("account.add", &json!({"email": EMAIL, "kind": "microsoft"})).unwrap();
    // (Rounds only when asked: the tests count what the runner is called with.)
    s.prefs.sync_minutes = 0;
    s
}

pub(crate) type Runner = dyn Fn(GraphRequest) -> GraphResult + Send + Sync;

fn core_with(platform: Arc<FakePlatform>, make: impl FnOnce() -> Session + Send + 'static, runner: Arc<Runner>) -> Arc<Core> {
    Core::start_with(platform, make, SendReceive::with_runner(move |req| runner(req))).unwrap()
}

fn account_of(core: &Core) -> (u64, String) {
    block_on(core.call(|s| {
        let a = s.mailbox.accounts.first().unwrap();
        Ok((a.id, secret_key("refresh", a)))
    }))
    .unwrap()
}

/// A platform that has a refresh token kept for the account, as an earlier sign-in left it.
pub(crate) fn signed_in(runner: Arc<Runner>) -> (Arc<Core>, Arc<FakePlatform>, u64) {
    let platform = FakePlatform::new();
    let core = core_with(platform.clone(), session, runner);
    let (id, key) = account_of(&core);
    platform.secrets.kept.lock().unwrap().push((key, "stored-refresh".to_string()));
    (core, platform, id)
}

fn message(id: &str, subject: &str) -> GraphMessage {
    GraphMessage {
        server: ServerMessage { id: id.into(), folder: "in".into(), ..Default::default() },
        subject: subject.into(),
        from: Address::new("Ada Lovelace", "ada@example.org"),
        ..Default::default()
    }
}

/// The first run: the folders, and an Inbox with one old message, caught up.
fn first_download(req: &GraphRequest) -> GraphMailResult {
    let folders = vec![GraphFolder { id: "in".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }];
    GraphMailResult {
        email: req.account.email.clone(),
        listing: Some(FolderListing { folders, complete: true }),
        pages: vec![MessagePage {
            folder: "in".into(),
            messages: vec![message("old", "Old news")],
            link: "link-1".into(),
            caught_up: true,
            ..Default::default()
        }],
        whole: true,
        ..Default::default()
    }
}

fn second_run(req: &GraphRequest) -> GraphMailResult {
    GraphMailResult {
        email: req.account.email.clone(),
        pages: vec![MessagePage {
            folder: "in".into(),
            messages: vec![message("new", "Budget review")],
            link: "link-2".into(),
            caught_up: true,
            ..Default::default()
        }],
        ..Default::default()
    }
}

/// A runner that brings the first download and then one new message, counting its calls and what
/// refresh token each was given.
pub(crate) fn stand_in() -> (Arc<Runner>, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let runner: Arc<Runner> = Arc::new(move |req: GraphRequest| {
        let n = {
            let mut log = log.lock().unwrap();
            log.push(req.refresh.clone());
            log.len()
        };
        let piece = if n == 1 { first_download(&req) } else { second_run(&req) };
        if let Some(pieces) = &req.mail_pieces {
            let _ = pieces.send(GraphMailResult { account: req.account.id, partial: false, ..piece });
        }
        GraphResult { account: req.account.id, ..Default::default() }
    });
    (runner, seen)
}

/// What is waiting in the event stream now, without waiting for more.
pub(crate) fn drain(core: &Core) -> Vec<Event> {
    let mut out = Vec::new();
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        let mut next = std::pin::pin!(core.next_event());
        match next.as_mut().poll(&mut cx) {
            Poll::Ready(Some(event)) => out.push(event),
            Poll::Ready(None) | Poll::Pending => return out,
        }
    }
}

/// Events until the round's end has come (ten seconds at most).
fn until_finished(core: &Core) -> Vec<Event> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut all = Vec::new();
    loop {
        all.extend(drain(core));
        if all.iter().any(|e| matches!(e, Event::SyncFinished { .. })) {
            // The round's end is pushed from inside the job that finished it, and the session
            // thread pushes that job's `RevChanged` only after the job returns. A call is a job
            // behind it, so once it has answered that push has been made.
            let _ = block_on(core.call(|_| Ok(())));
            all.extend(drain(core));
            return all;
        }
        assert!(Instant::now() < deadline, "the round never ended: {all:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn inbox_subjects(core: &Core) -> Vec<String> {
    block_on(core.call(|s| Ok(s.mailbox.messages.values().map(|m| m.subject.clone()).collect()))).unwrap()
}

#[test]
fn sync_now_brings_mail_in_and_the_app_learns_through_events() {
    let (runner, seen) = stand_in();
    let (core, platform, _) = signed_in(runner);
    let answer = block_on(core.sync_now()).unwrap();
    assert!(answer.started, "{answer:?}");
    let first = until_finished(&core);
    assert_eq!(inbox_subjects(&core), ["Old news"]);
    assert!(first.iter().any(|e| matches!(e, Event::RevChanged { .. })), "{first:?}");
    // An account's first download is not "new mail".
    assert!(!first.iter().any(|e| matches!(e, Event::Notification { .. })), "{first:?}");
    assert!(first.iter().any(|e| matches!(e, Event::SyncFinished { new_mail: 0, finished: true })));

    assert!(block_on(core.sync_now()).unwrap().started);
    let second = until_finished(&core);
    assert_eq!(inbox_subjects(&core), ["Old news", "Budget review"]);
    assert!(second.iter().any(|e| matches!(e, Event::RevChanged { .. })));
    let told: Vec<_> = second
        .iter()
        .filter_map(|e| match e {
            Event::Notification { notification } if notification.message.is_some() => Some(notification.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(told.len(), 1, "{second:?}");
    // The account's group says it stands for that one message.
    assert!(second.iter().any(|e| matches!(e, Event::Notification { notification } if notification.group.as_ref().is_some_and(|g| g.summary) && notification.body == "1 new message")));
    assert_eq!((told[0].topic, told[0].title.as_str(), told[0].body.as_str()), (NotificationTopic::Mail, "Ada Lovelace", "Budget review"));
    // One message told of names it, for the notification's buttons: the one the inbox now has.
    let budget = block_on(core.call(|s| Ok(s.mailbox.messages.values().find(|m| m.subject == "Budget review").map(|m| (m.id, m.folder))))).unwrap();
    let about = told[0].message.expect("one message told of names it");
    assert_eq!(Some((about.id, about.folder)), budget);
    // The stored sign-in was what the runs began with (read before the button's change goes up
    // in a run of its own).
    assert_eq!(*seen.lock().unwrap(), ["stored-refresh", "stored-refresh"]);
    // Its button acts while the message is where it was found, and never a second time.
    assert!(matches!(block_on(core.notice_command(about.id, about.folder, "mail.deletePermanently".into())), Err(CoreError::BadRequest { .. })));
    assert!(!block_on(core.notice_command(about.id, about.folder.wrapping_add(1), "mail.delete".into())).unwrap());
    assert!(block_on(core.notice_command(about.id, about.folder, "mail.delete".into())).unwrap());
    let moved = block_on(core.call(move |s| Ok(s.mailbox.message(about.id).map(|m| m.folder)))).unwrap();
    assert!(moved.is_some_and(|f| f != about.folder), "deleted once, into Deleted Items: {moved:?}");
    assert!(!block_on(core.notice_command(about.id, about.folder, "mail.delete".into())).unwrap());
    assert!(block_on(core.call(move |s| Ok(s.mailbox.message(about.id).is_some()))).unwrap(), "a second Delete deletes nothing for good");
    assert!(!block_on(core.notice_command(u64::MAX, about.folder, "mail.delete".into())).unwrap());
    assert!(second.iter().any(|e| matches!(e, Event::SyncFinished { new_mail: 1, finished: true })));
    // No secret went anywhere else.
    assert!(platform.shown.lock().unwrap().is_empty(), "the core raises events; the app shows the notification");
    assert!(!format!("{second:?}").contains("stored-refresh"));
    let status = block_on(core.sync_status()).unwrap();
    assert!(!status.running && status.needs_sign_in.is_empty());
}

#[test]
fn background_sync_runs_one_round_and_says_what_it_brought() {
    let (runner, _) = stand_in();
    let (core, _, _) = signed_in(runner);
    let first = block_on(core.background_sync(10_000)).unwrap();
    assert_eq!((first.ran, first.finished, first.new_mail, first.sign_in_needed), (true, true, 0, false), "{first:?}");
    let second = block_on(core.background_sync(10_000)).unwrap();
    assert_eq!((second.ran, second.finished, second.new_mail), (true, true, 1), "{second:?}");
    assert!(second.errors.is_empty());
}

#[test]
fn what_the_owner_does_goes_to_the_server_within_seconds_nobody_asking() {
    let (runner, seen) = stand_in();
    let (core, _, _) = signed_in(runner);
    block_on(core.background_sync(10_000)).unwrap();
    assert!(!block_on(core.changes_waiting()).unwrap());
    let runs = seen.lock().unwrap().len();
    block_on(core.call(|s| {
        let id = s.mailbox.messages.keys().copied().next().unwrap();
        // (The stand-in lists the Inbox alone: a deletion would have nowhere to go.)
        s.run("mail.flag", &json!({ "ids": [id] })).map(|_| ()).map_err(Into::into)
    }))
    .unwrap();
    // Far sooner than the idle wake (30 seconds): no pull, no round of the clock's.
    let deadline = Instant::now() + Duration::from_secs(10);
    while seen.lock().unwrap().len() == runs {
        assert!(Instant::now() < deadline, "the change never went");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A runner whose first run brings two messages and whose later ones make every change they are
/// given; the second waits until the test lets it go on, and again between what it brings and its end.
fn making_changes() -> (Arc<Runner>, Arc<Mutex<Vec<usize>>>, std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
    let carried = Arc::new(Mutex::new(Vec::new()));
    let log = carried.clone();
    let (began, begun) = std::sync::mpsc::channel();
    let (go_on, wait) = std::sync::mpsc::channel::<()>();
    let (began, wait) = (Mutex::new(began), Mutex::new(wait));
    let runner: Arc<Runner> = Arc::new(move |req: GraphRequest| {
        let ups = req.mail.as_ref().map(|m| m.messages.clone()).unwrap_or_default();
        let n = {
            let mut log = log.lock().unwrap();
            log.push(ups.len());
            log.len()
        };
        let mut piece = GraphMailResult { email: req.account.email.clone(), ..Default::default() };
        if n == 1 {
            piece = first_download(&req);
            piece.pages[0].messages.push(message("other", "Other news"));
        } else {
            piece.messages = ups
                .into_iter()
                .map(|change| MessageChangeDone {
                    change,
                    outcome: MessageOutcome::Done { categories: None, flag: None, folder: String::new(), id: String::new() },
                    there: None,
                })
                .collect();
        }
        if n == 2 {
            began.lock().unwrap().send(()).unwrap();
            let _ = wait.lock().unwrap().recv_timeout(Duration::from_secs(10));
        }
        if let Some(pieces) = &req.mail_pieces {
            let _ = pieces.send(GraphMailResult { account: req.account.id, partial: false, ..piece });
        }
        if n == 2 {
            let _ = wait.lock().unwrap().recv_timeout(Duration::from_secs(10));
        }
        GraphResult { account: req.account.id, ..Default::default() }
    });
    (runner, carried, begun, go_on)
}

#[test]
fn what_is_done_during_a_run_goes_right_after_it_and_then_nothing_runs() {
    let (runner, carried, begun, go_on) = making_changes();
    let (core, _, _) = signed_in(runner);
    block_on(core.background_sync(10_000)).unwrap();
    let mark = |n: usize| {
        block_on(core.call(move |s| {
            let mut ids: Vec<u64> = s.mailbox.messages.keys().copied().collect();
            ids.sort_unstable();
            s.run("mail.markRead", &json!({ "ids": [ids[n]] })).map(|_| ()).map_err(Into::into)
        }))
        .unwrap();
    };
    mark(0);
    begun.recv_timeout(Duration::from_secs(10)).unwrap();
    mark(1);
    go_on.send(()).unwrap();
    go_on.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while carried.lock().unwrap().len() < 3 {
        assert!(Instant::now() < deadline, "the second change was left behind: {:?}", carried.lock().unwrap());
        std::thread::sleep(Duration::from_millis(10));
    }
    // Longer than two looks: nothing waits, so nothing runs.
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(*carried.lock().unwrap(), [0, 1, 1]);
    assert!(!block_on(core.changes_waiting()).unwrap());
}

#[test]
fn a_change_made_during_a_run_goes_within_seconds_of_its_end_however_the_looks_fall() {
    let (runner, carried, begun, go_on) = making_changes();
    let (core, _, account) = signed_in(runner);
    block_on(core.background_sync(10_000)).unwrap();
    let mark = |n: usize| {
        block_on(core.call(move |s| {
            let mut ids: Vec<u64> = s.mailbox.messages.keys().copied().collect();
            ids.sort_unstable();
            s.run("mail.markRead", &json!({ "ids": [ids[n]] })).map(|_| ()).map_err(Into::into)
        }))
        .unwrap();
    };
    mark(0);
    begun.recv_timeout(Duration::from_secs(10)).unwrap();
    mark(1);
    // What the run brings is taken in: the change it carried waits no more, the later one does.
    go_on.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while block_on(core.call(move |s| Ok(waiting_to_go(s, account)))).unwrap() != 1 {
        assert!(Instant::now() < deadline, "what the run brought was never taken in");
        std::thread::sleep(Duration::from_millis(5));
    }
    // (A job behind the one that took it in: the driver has been told of that change too.)
    block_on(core.call(|_| Ok(()))).unwrap();
    // The driver wakes while the run goes on, and the run ends a moment after a look.
    assert!(core.sync.wait_after_wake() < Duration::from_secs(1), "a run is under way");
    let sync = core.sync.clone();
    block_on(core.call(move |s| {
        go_on.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while sync.lock().sr.busy() {
            assert!(Instant::now() < deadline, "the run never ended");
            s.driver.round.push_checked = sync.now_ms();
            sync.tick(s);
        }
        Ok(())
    }))
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while carried.lock().unwrap().len() < 3 {
        assert!(Instant::now() < deadline, "the second change was left behind: {:?}", carried.lock().unwrap());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(*carried.lock().unwrap(), [0, 1, 1]);
}

#[test]
fn a_change_goes_within_seconds_though_something_else_wakes_the_driver_before_its_look() {
    let (runner, seen) = stand_in();
    let (core, _, _) = signed_in(runner);
    block_on(core.background_sync(10_000)).unwrap();
    let runs = seen.lock().unwrap().len();
    let sync = core.sync.clone();
    block_on(core.call(move |s| {
        // (Just after a look: the wake the change makes is too soon for the next.)
        s.driver.round.push_checked = sync.now_ms();
        let id = s.mailbox.messages.keys().copied().next().unwrap();
        s.run("mail.flag", &json!({ "ids": [id] })).map(|_| ()).map_err(Into::into)
    }))
    .unwrap();
    // Wakes for other things, until the driver has long chosen its wait after the change.
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(20));
        core.sync.pacer.poke();
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while seen.lock().unwrap().len() == runs {
        assert!(Instant::now() < deadline, "the change waits for the idle wake");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_change_waits_to_go_unless_working_offline_or_held() {
    let (runner, _) = stand_in();
    let (core, platform, id) = signed_in(runner);
    block_on(core.background_sync(10_000)).unwrap();
    // No network: the change stays here, and is said to wait.
    *platform.net.lock().unwrap() = NetworkKind::Offline;
    block_on(core.call(|s| {
        let id = s.mailbox.messages.keys().copied().next().unwrap();
        // (The stand-in lists the Inbox alone: a deletion would have nowhere to go.)
        s.run("mail.flag", &json!({ "ids": [id] })).map(|_| ()).map_err(Into::into)
    }))
    .unwrap();
    assert!(block_on(core.changes_waiting()).unwrap());
    block_on(core.hold_background_sync(id, true)).unwrap();
    assert!(!block_on(core.changes_waiting()).unwrap(), "a held account has no run made for it");
    block_on(core.hold_background_sync(id, false)).unwrap();
    block_on(core.call(|s| {
        s.prefs.offline = true;
        Ok(())
    }))
    .unwrap();
    assert!(!block_on(core.changes_waiting()).unwrap(), "Work Offline");
}

#[test]
fn background_sync_keeps_to_its_budget() {
    let runner: Arc<Runner> = Arc::new(|req: GraphRequest| {
        // A server that never answers, until it is called off.
        let until = Instant::now() + Duration::from_secs(20);
        while !req.cancel.load(Ordering::Relaxed) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        GraphResult { account: req.account.id, ..Default::default() }
    });
    let (core, _, _) = signed_in(runner);
    let began = Instant::now();
    let summary = block_on(core.background_sync(600)).unwrap();
    assert!(!summary.finished && summary.ran, "{summary:?}");
    assert!(began.elapsed() < Duration::from_secs(8), "{:?}", began.elapsed());
    // The run that was called off ends, and the core is ready for the next round.
    let deadline = Instant::now() + Duration::from_secs(10);
    while block_on(core.sync_status()).unwrap().running {
        assert!(Instant::now() < deadline, "the run never ended");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_background_sync_that_is_dropped_calls_its_round_off() {
    let runner: Arc<Runner> = Arc::new(|req: GraphRequest| {
        // A server that never answers, until it is called off.
        let until = Instant::now() + Duration::from_secs(30);
        while !req.cancel.load(Ordering::Relaxed) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        GraphResult { account: req.account.id, ..Default::default() }
    });
    let (core, _, _) = signed_in(runner);
    {
        // The worker's call, with a budget far longer than the test: it is dropped while it waits.
        let mut call = std::pin::pin!(core.background_sync(600_000));
        let mut cx = Context::from_waker(Waker::noop());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(call.as_mut().poll(&mut cx).is_pending(), "the round ended by itself");
            if block_on(core.sync_status()).unwrap().running {
                break;
            }
            assert!(Instant::now() < deadline, "the round never started");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    // The round is called off and ends long before the server would have answered.
    let deadline = Instant::now() + Duration::from_secs(8);
    while block_on(core.sync_status()).unwrap().running {
        assert!(Instant::now() < deadline, "the round outlived the call that started it");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn nothing_runs_while_offline() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let runner: Arc<Runner> = Arc::new(move |req: GraphRequest| {
        counted.fetch_add(1, Ordering::Relaxed);
        GraphResult { account: req.account.id, ..Default::default() }
    });
    let (core, platform, _) = signed_in(runner);
    // The platform says there is no network.
    *platform.net.lock().unwrap() = NetworkKind::Offline;
    let answer = block_on(core.sync_now()).unwrap();
    assert!(!answer.started && !answer.message.is_empty(), "{answer:?}");
    let summary = block_on(core.background_sync(1_000)).unwrap();
    assert!(!summary.ran && summary.finished && !summary.errors.is_empty(), "{summary:?}");
    // The owner's Work Offline.
    *platform.net.lock().unwrap() = NetworkKind::Online { metered: false, data_saving: false };
    block_on(core.call(|s| {
        s.prefs.offline = true;
        Ok(())
    }))
    .unwrap();
    let answer = block_on(core.sync_now()).unwrap();
    assert!(!answer.started && answer.message.contains("Work Offline"), "{answer:?}");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

#[test]
fn tokens_handed_over_by_the_app_are_kept_and_remembered_and_forgotten_on_request() {
    let (runner, seen) = stand_in();
    let platform = FakePlatform::new();
    let core = core_with(platform.clone(), session, runner);
    let (id, key) = account_of(&core);
    let tokens = Tokens { access: "acc".into(), refresh: "fresh-refresh".into(), expires_at: i64::MAX, email: EMAIL.into(), ..Default::default() };
    block_on(core.adopt_tokens(id, tokens)).unwrap();
    // Kept in the platform's store, and the name is in the index that "remove my data" reads.
    let store = platform.secrets.kept.lock().unwrap().clone();
    assert!(store.contains(&(key.clone(), "fresh-refresh".to_string())), "{}", store.len());
    let index = store.iter().find(|(k, _)| k == "mailcraft:index").map(|(_, v)| v.clone()).unwrap_or_default();
    assert!(index.contains(&key) && !index.contains("fresh-refresh"), "{index}");
    // The run begins with it.
    assert!(block_on(core.background_sync(10_000)).unwrap().ran);
    assert_eq!(seen.lock().unwrap().first().map(String::as_str), Some("fresh-refresh"));
    // Remove all data: nothing of it is left.
    assert!(block_on(core.forget_sign_ins()).unwrap().looked_for >= 1);
    assert!(platform.secrets.kept.lock().unwrap().is_empty());
}

#[test]
fn another_persons_tokens_are_refused_and_not_kept() {
    let (runner, _) = stand_in();
    let platform = FakePlatform::new();
    let core = core_with(platform.clone(), session, runner);
    let (id, _) = account_of(&core);
    let tokens = Tokens { refresh: "theirs".into(), email: "you@example.org".into(), ..Default::default() };
    match block_on(core.adopt_tokens(id, tokens)) {
        Err(CoreError::Failed { reason }) => assert!(reason.contains("somebody else"), "{reason}"),
        other => panic!("{other:?}"),
    }
    assert!(platform.secrets.kept.lock().unwrap().is_empty());
    // An account that isn't there.
    assert!(matches!(block_on(core.adopt_tokens(u64::MAX, Tokens::default())), Err(CoreError::Failed { .. })));
}

#[test]
fn a_sign_in_the_owner_does_not_remember_is_not_written() {
    let (runner, _) = stand_in();
    let platform = FakePlatform::new();
    let core = core_with(platform.clone(), session, runner);
    core.set_remember_sign_ins(false);
    let (id, _) = account_of(&core);
    let tokens = Tokens { refresh: "fresh-refresh".into(), email: EMAIL.into(), expires_at: i64::MAX, ..Default::default() };
    block_on(core.adopt_tokens(id, tokens)).unwrap();
    assert!(platform.secrets.kept.lock().unwrap().is_empty());
}

#[test]
fn the_index_of_names_is_written_again_after_a_failed_write() {
    let (runner, _) = stand_in();
    let platform = FakePlatform::new();
    let core = core_with(platform.clone(), session, runner);
    let (id, key) = account_of(&core);
    let tokens = || Tokens { access: "a".into(), refresh: "r".into(), expires_at: i64::MAX, email: EMAIL.into(), ..Default::default() };
    platform.secrets.fail_index.store(1, Ordering::Relaxed);
    block_on(core.adopt_tokens(id, tokens())).unwrap();
    let index = |p: &FakePlatform| p.secrets.kept.lock().unwrap().iter().find(|(k, _)| k.contains("index")).map(|(_, v)| v.clone());
    // The same credential again: the set doesn't grow, the index is written all the same
    // (or the wake has already written it).
    block_on(core.adopt_tokens(id, tokens())).unwrap();
    assert!(index(&platform).is_some_and(|i| i.contains(&key)));
}

#[test]
fn held_message_after_lost_send_reaches_folders() {
    use mailcraft_model::sync::{SendDone, SendOutcome};

    let submissions = Arc::new(AtomicUsize::new(0));
    let counted = submissions.clone();
    let runner: Arc<Runner> = Arc::new(move |req: GraphRequest| {
        let mut sent = Vec::new();
        if let Some(mail) = &req.mail {
            for up in &mail.sends {
                counted.fetch_add(1, Ordering::Relaxed);
                sent.push(SendDone {
                    message: up.message,
                    outcome: SendOutcome::Held { lost: true, why: mailcraft_engine::cmd::graph_send::MAY_HAVE_GONE.into() },
                    ..Default::default()
                });
            }
        }
        if let Some(pieces) = &req.mail_pieces {
            let _ = pieces.send(GraphMailResult { account: req.account.id, email: req.account.email.clone(), sent, ..Default::default() });
        }
        GraphResult { account: req.account.id, ..Default::default() }
    });
    let (core, _platform, account) = signed_in(runner);
    let msg_id = block_on(core.call(move |s| {
        let outbox = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
        let to = vec![Address::new("Ada", "ada@example.org")];
        let m = mailcraft_model::Message { account, folder: outbox, subject: "Lost send test".into(), to, ..Default::default() };
        Ok(s.mailbox.add_message(m).unwrap())
    }))
    .unwrap();

    // First sync: submits once, answer is lost -> held in Outbox.
    assert!(block_on(core.background_sync(10_000)).unwrap().ran);
    // Second sync: held message is not submitted again.
    assert!(block_on(core.background_sync(10_000)).unwrap().ran);
    assert_eq!(submissions.load(Ordering::Relaxed), 1);

    let folders = block_on(core.folders(0)).unwrap();
    assert_eq!(folders.held.len(), 1);
    assert_eq!(folders.held[0].id, msg_id);
    assert_eq!(folders.held[0].account, account);
    assert_eq!(folders.held[0].subject, "Lost send test");
    assert!(!folders.held[0].reason.is_empty());
}
