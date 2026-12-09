// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A pull to refresh (#1981): the mail of the account on screen, or of every account for a view
//! across them, answered once that mail is in and not when the round's calendar, to-dos and
//! contacts are; and the device's log of how long each part took. A core over a fake platform and
//! runners that play the Graph stand-in: nothing here leaves this machine.
//!
//! What holds:
//! - a pull for one account runs that account alone, and moves nothing of another's: not its
//!   pacing, not its hold, not its mail;
//! - the account left out still goes when its time comes;
//! - a pull while the account runs or waits in line doesn't run it twice, and is still answered;
//!   a pull while another account runs puts this one at the end of the line;
//! - no network, or a run that fails, answers the pull (the first with the words the owner sees);
//! - the account's Outbox goes with its pull;
//! - the answer doesn't wait for the calendar's job, and the round's end (a background run's
//!   answer) still does;
//! - the log says numbers and account numbers, never an address, a folder's name or a subject.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mailcraft_engine::Session;
use mailcraft_host::graph::{GraphRequest, GraphResult};
use mailcraft_host::secrets::secret_key;
use mailcraft_host::sync::SendReceive;
use mailcraft_model::sync::{FolderListing, GraphFolder, GraphMailResult, GraphMessage, MessagePage, ServerMessage};
use mailcraft_model::{Address, FolderKind, Message};
use serde_json::json;

use crate::fake_tests::{FakePlatform, block_on};
use crate::sync_tests::{Runner, signed_in, stand_in};
use crate::{Core, CoreError, NetworkKind, SyncAnswer};

/// The accounts the runner was called for, in order.
type Calls = Arc<Mutex<Vec<u64>>>;

/// A runner that brings each account its Inbox with one message, noting whom it ran for. While
/// `hold` names an account, that account's run waits until it is cleared (or is called off).
fn runner(calls: Calls, hold: Arc<Mutex<Option<u64>>>, entered: Arc<AtomicBool>) -> Arc<Runner> {
    Arc::new(move |req: GraphRequest| {
        let account = req.account.id;
        calls.lock().unwrap().push(account);
        if *hold.lock().unwrap() == Some(account) {
            entered.store(true, Ordering::SeqCst);
            let until = Instant::now() + Duration::from_secs(20);
            while *hold.lock().unwrap() == Some(account) && !req.cancel.load(Ordering::Relaxed) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let folders = vec![GraphFolder { id: "in".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }];
        let message = GraphMessage {
            server: ServerMessage { id: format!("m-{account}-{}", calls.lock().unwrap().len()), folder: "in".into(), ..Default::default() },
            subject: "Budget review".into(),
            from: Address::new("Ada Lovelace", "ada@example.org"),
            ..Default::default()
        };
        let piece = GraphMailResult {
            account,
            email: req.account.email.clone(),
            listing: Some(FolderListing { folders, complete: true }),
            pages: vec![MessagePage { folder: "in".into(), messages: vec![message], link: "link".into(), caught_up: true, ..Default::default() }],
            whole: true,
            ..Default::default()
        };
        if let Some(pieces) = &req.mail_pieces {
            let _ = pieces.send(piece);
        }
        GraphResult { account, ..Default::default() }
    })
}

struct Two {
    core: Arc<Core>,
    platform: Arc<FakePlatform>,
    a: u64,
    b: u64,
    /// Every account, in the mailbox's order (`a` and `b` are the first two).
    ids: Vec<u64>,
    calls: Calls,
    hold: Arc<Mutex<Option<u64>>>,
    entered: Arc<AtomicBool>,
}

/// Two Microsoft accounts, both signed in as an earlier start left them, rounds only when asked.
fn two() -> Two {
    accounts(&[true, true])
}

/// A Microsoft account for each of `signed`, signed in as an earlier start left it where it says
/// so (else with no sign-in kept), rounds only when asked.
fn accounts(signed: &[bool]) -> Two {
    let (calls, hold, entered) = (Calls::default(), Arc::new(Mutex::new(None)), Arc::new(AtomicBool::new(false)));
    let run = runner(calls.clone(), hold.clone(), entered.clone());
    let platform = FakePlatform::new();
    let n = signed.len();
    let make = move || {
        let mut s = Session::empty();
        for i in 0..n {
            s.run("account.add", &json!({"email": format!("owner{i}@example.org"), "kind": "microsoft"})).unwrap();
        }
        s.prefs.sync_minutes = 0;
        s
    };
    let core = Core::start_with(platform.clone(), make, SendReceive::with_runner(move |req| run(req))).unwrap();
    let ids: Vec<(u64, String)> =
        block_on(core.call(|s| Ok(s.mailbox.accounts.iter().filter(|a| a.kind.has_server()).map(|a| (a.id, secret_key("refresh", a))).collect())))
            .unwrap();
    for ((_, key), signed) in ids.iter().zip(signed) {
        if *signed {
            platform.secrets.kept.lock().unwrap().push((key.clone(), "stored-refresh".to_string()));
        }
    }
    let all: Vec<u64> = ids.iter().map(|(id, _)| *id).collect();
    Two { core, platform, a: all[0], b: all[1], ids: all, calls, hold, entered }
}

/// A pull to refresh as the app makes it: the ask, then the wait for its mail when it started.
fn refresh(core: &Core, account: Option<u64>) -> Result<SyncAnswer, CoreError> {
    let answer = block_on(core.refresh_mail(account))?;
    if answer.started {
        block_on(core.mail_in(account))?;
    }
    Ok(answer)
}

/// [`refresh`] on a thread of its own, its answer on the channel.
fn pull(core: &Arc<Core>, account: Option<u64>) -> Receiver<Result<SyncAnswer, CoreError>> {
    let (tx, rx) = channel();
    let core = core.clone();
    std::thread::spawn(move || {
        let _ = tx.send(refresh(&core, account));
    });
    rx
}

fn answered(rx: &Receiver<Result<SyncAnswer, CoreError>>) -> SyncAnswer {
    rx.recv_timeout(Duration::from_secs(15)).expect("the pull was never answered").unwrap()
}

fn until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_pull_in_one_accounts_folder_brings_that_account_alone_and_moves_nothing_of_the_other() {
    let t = two();
    let b = t.b;
    // The other account is held back (its first download waits for room): it stays so.
    block_on(t.core.hold_background_sync(b, true)).unwrap();
    let before = block_on(t.core.call(|s| Ok(s.driver.round.last_auto))).unwrap();
    let answer = refresh(&t.core, Some(t.a)).unwrap();
    assert!(answer.started, "{answer:?}");
    assert_eq!(*t.calls.lock().unwrap(), vec![t.a]);
    let (last_auto, pushed_b, mail_b) = block_on(t.core.call(move |s| {
        Ok((s.driver.round.last_auto, s.driver.round.push_seen.contains_key(&b), s.mailbox.messages.values().filter(|m| m.account == b).count()))
    }))
    .unwrap();
    let held_b = t.core.sync.lock().sr.held(b);
    let held_a = t.core.sync.lock().sr.held(t.a);
    assert_eq!(last_auto, before, "the clock's rounds keep their pacing");
    assert!(!pushed_b, "the other account isn't noted as having run");
    assert_eq!(mail_b, 0);
    assert!(held_b && !held_a, "only the account asked for is let go of");
}

#[test]
fn a_pull_across_accounts_brings_every_one() {
    let t = two();
    assert!(refresh(&t.core, None).unwrap().started);
    let calls = t.calls.lock().unwrap().clone();
    assert!(calls.contains(&t.a) && calls.contains(&t.b), "{calls:?}");
}

#[test]
fn a_pull_while_the_account_runs_does_not_run_it_twice_and_is_answered() {
    let t = two();
    *t.hold.lock().unwrap() = Some(t.a);
    let first = pull(&t.core, Some(t.a));
    until("the run never started", || t.entered.load(Ordering::SeqCst));
    let second = pull(&t.core, Some(t.a));
    until("the second pull never waited", || t.core.sync.mail_waiting() == 2);
    *t.hold.lock().unwrap() = None;
    assert!(answered(&first).started);
    assert!(answered(&second).started);
    assert_eq!(*t.calls.lock().unwrap(), vec![t.a], "one run of the account");
}

#[test]
fn a_pull_with_no_network_says_so_and_a_failed_run_is_answered_too() {
    let t = two();
    *t.platform.net.lock().unwrap() = NetworkKind::Offline;
    let answer = refresh(&t.core, Some(t.a)).unwrap();
    assert!(!answer.started && answer.message.contains("network"), "{answer:?}");
    assert!(t.calls.lock().unwrap().is_empty());
    // A run that fails (the server answers with an error and no mail).
    let failing: Arc<Runner> =
        Arc::new(|req: GraphRequest| GraphResult { account: req.account.id, errors: vec!["the server didn't answer".into()], ..Default::default() });
    let (core, _, account) = signed_in(failing);
    let answer = pull(&core, Some(account));
    assert!(answered(&answer).started);
}

#[test]
fn the_accounts_outbox_goes_with_its_pull_and_the_others_waits() {
    let seen: Arc<Mutex<Vec<(u64, usize)>>> = Arc::default();
    let log = seen.clone();
    let t = two();
    let (a, b) = (t.a, t.b);
    block_on(t.core.call(move |s| {
        for (account, subject) in [(a, "Going out"), (b, "Also going")] {
            let folder = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
            let m = Message {
                account,
                folder,
                subject: subject.into(),
                to: vec![Address::new("", "kit@example.net")],
                message_id: format!("{account}@example.org"),
                ..Default::default()
            };
            s.mailbox.add_message(m).unwrap();
        }
        s.mailbox_changed();
        Ok(())
    }))
    .unwrap();
    let (quick, _) = stand_in();
    let watching: Arc<Runner> = Arc::new(move |req: GraphRequest| {
        log.lock().unwrap().push((req.account.id, req.mail.as_ref().map_or(0, |m| m.sends.len())));
        quick(req)
    });
    // (The same mailbox, a runner that notes what each run would send.)
    let mailbox = block_on(t.core.call(|s| Ok(s.mailbox.clone()))).unwrap();
    let platform = t.platform.clone();
    let core = Core::start_with(
        platform,
        move || {
            let mut s = Session::empty();
            s.mailbox = mailbox;
            s.prefs.sync_minutes = 0;
            s
        },
        SendReceive::with_runner(move |req| watching(req)),
    )
    .unwrap();
    assert!(refresh(&core, Some(a)).unwrap().started);
    assert_eq!(*seen.lock().unwrap(), vec![(a, 1)], "the account's own Outbox went with its run, and the other account wasn't run");
}

#[test]
fn a_pull_whose_account_is_removed_while_it_waits_is_answered() {
    let t = two();
    *t.hold.lock().unwrap() = Some(t.a);
    let mine = pull(&t.core, None);
    until("the run never started", || t.entered.load(Ordering::SeqCst));
    let b = t.b;
    block_on(t.core.call(move |s| s.run("account.remove", &json!({"id": b})).map(|_| ()).map_err(|e| CoreError::Failed { reason: e.to_string() })))
        .unwrap();
    *t.hold.lock().unwrap() = None;
    assert!(answered(&mine).started);
    assert_eq!(*t.calls.lock().unwrap(), vec![t.a]);
}
