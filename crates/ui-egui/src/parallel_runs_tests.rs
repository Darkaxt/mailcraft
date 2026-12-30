// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! fork: several accounts of any kind read at once (File › Options › "Send and receive several
//! accounts at once", [`mailcraft_engine::Prefs::parallel_sync`]): off, a round reads one account
//! after the other as it always did; on, up to three go together, one account never in two runs.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, mpsc};

use mailcraft_engine::Session;
use mailcraft_model::sync::{FolderListing, GraphFolder, GraphMailResult, JmapMailResult, MessagePage, SyncRequest, SyncResult, Tokens};
use mailcraft_model::{FolderKind, Id, Mailbox};
use serde_json::json;

use crate::jmap_mail::JmapJob;
use crate::{GraphRequest, GraphResult, MailApp, Services};

const SESSION: &str = "https://jmap.example.org/jmap/session";

type Jobs = Arc<Mutex<Vec<(JmapJob, mpsc::Sender<JmapMailResult>)>>>;

/// A window with JMAP accounts at these addresses, their passwords at hand, and a host that keeps
/// every job. No round starts by itself unless a test says so.
fn jmap_window(addresses: &[&str]) -> (MailApp, Vec<Id>, Jobs) {
    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("", ""), 1_791_993_600, 0), Services::default());
    app.autosave = false;
    let jobs: Jobs = Default::default();
    let kept = jobs.clone();
    app.services.jmap = Some(Box::new(move |job: JmapJob| {
        let (tx, rx) = mpsc::channel();
        kept.lock().unwrap().push((job, tx));
        rx
    }));
    let accounts: Vec<Id> = addresses
        .iter()
        .map(|address| {
            app.execute("account.add", json!({"email": address, "kind": "jmap", "jmap": {"session": SESSION}})).unwrap()["id"].as_u64().unwrap()
        })
        .collect();
    for id in &accounts {
        app.passwords.insert(*id, "invented-password".into());
    }
    (app, accounts, jobs)
}

/// The last piece of `job`'s run, all read.
fn done(job: &JmapJob) -> JmapMailResult {
    JmapMailResult { account: job.request.account, email: job.request.email.clone(), whole: true, ..Default::default() }
}

#[test]
fn parallel_sync_off_keeps_one_account_at_a_time() {
    let (mut a, accounts, jobs) = jmap_window(&["ada@example.org", "bo@example.org"]);
    assert!(!a.session.prefs.parallel_sync);
    assert_eq!(a.execute("ui.sync", json!({})).unwrap()["started"], true);
    for _ in 0..3 {
        a.auto_sync();
    }
    let first: Vec<Id> = jobs.lock().unwrap().iter().map(|(job, _)| job.request.account).collect();
    assert_eq!(first.len(), 1, "one account at a time: {first:?}");
    assert!(a.extra_runs.is_empty());
    {
        let jobs = jobs.lock().unwrap();
        let (job, tx) = &jobs[0];
        tx.send(done(job)).unwrap();
    }
    a.poll_sync();
    a.auto_sync();
    let all: Vec<Id> = jobs.lock().unwrap().iter().map(|(job, _)| job.request.account).collect();
    assert_eq!(all.len(), 2, "the next once the first is over: {all:?}");
    assert!(accounts.iter().all(|id| all.contains(id)));
}

#[test]
fn a_shared_mailbox_and_its_owner_are_one_account() {
    let mut a = MailApp::new(Session::empty(), Services::default());
    a.autosave = false;
    let owner = a.execute("account.add", json!({"email": "owner@contoso.example", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let mut shared = a.session.mailbox.account(owner).unwrap().clone();
    shared.id = 9_001;
    shared.email = "team@contoso.example".into();
    shared.shared_of = Some(owner);
    a.session.mailbox.accounts.push(shared);
    let other =
        a.execute("account.add", json!({"email": "di@imap.example", "incoming": {"host": "imap.example.org"}})).unwrap()["id"].as_u64().unwrap();
    assert!(!a.in_a_run(owner) && !a.in_a_run(9_001));
    a.sync_run = Some((owner, None, false, false));
    assert!(a.in_a_run(owner) && a.in_a_run(9_001), "the shared mailbox goes over its owner's sign-in");
    assert!(!a.in_a_run(other));
    a.sync_run = Some((9_001, None, false, false));
    assert!(a.in_a_run(owner));
}

/// Two JMAP accounts, the setting on, and a round the owner asked for: both runs handed.
fn two_together() -> (MailApp, Vec<Id>, Jobs) {
    let (mut a, accounts, jobs) = jmap_window(&["ada@example.org", "bo@example.org"]);
    a.session.prefs.parallel_sync = true;
    assert_eq!(a.execute("ui.sync", json!({})).unwrap()["started"], true);
    for _ in 0..3 {
        a.auto_sync();
    }
    (a, accounts, jobs)
}

#[test]
fn two_jmap_accounts_are_read_together_when_it_is_on() {
    let (a, accounts, jobs) = two_together();
    let jobs = jobs.lock().unwrap();
    assert_eq!(jobs.len(), 2, "both handed before either ends");
    assert!(accounts.iter().all(|id| jobs.iter().any(|(job, _)| job.request.account == *id)));
    let (first, beside) = (&jobs[0].0, &jobs[1].0);
    assert!(Arc::ptr_eq(&first.cancel, &a.services.sync_cancel.current()), "the first run goes as it always did");
    assert!(
        !Arc::ptr_eq(&beside.cancel, &a.services.sync_cancel.current()) && !Arc::ptr_eq(&beside.cancel, &first.cancel),
        "the one beside has a cancel of its own"
    );
    assert!(a.syncing() && a.extra_runs_syncing());
}

#[test]
fn cancelling_one_run_does_not_cancel_the_others() {
    let (mut a, _, jobs) = two_together();
    a.call_off_ews_extras();
    {
        let jobs = jobs.lock().unwrap();
        assert!(jobs[1].0.cancel.load(Ordering::Relaxed), "the run beside is told to stop");
        assert!(!jobs[0].0.cancel.load(Ordering::Relaxed), "the first goes on");
        let (job, tx) = &jobs[0];
        tx.send(done(job)).unwrap();
    }
    a.poll_sync();
    assert!(a.extra_runs.is_empty() && a.sync_rx.is_none());
}

#[test]
fn a_refused_secret_in_a_run_beside_the_first_is_forgotten_for_that_account_only() {
    let (mut a, _, jobs) = two_together();
    let (first, beside) = {
        let jobs = jobs.lock().unwrap();
        let (job, tx) = &jobs[1];
        tx.send(JmapMailResult { auth_refused: true, ..done(job) }).unwrap();
        (jobs[0].0.request.account, job.request.account)
    };
    a.poll_sync();
    assert!(a.extra_runs.is_empty(), "the run beside is over");
    assert!(!a.passwords.contains_key(&beside) && a.jmap_refused.contains(&beside));
    assert!(a.passwords.contains_key(&first) && !a.jmap_refused.contains(&first), "the other account keeps its own");
    assert!(a.sync_rx.is_some(), "and its run goes on");
}

#[test]
fn a_mailbox_that_takes_the_place_of_the_open_one_throws_away_a_jmap_extras_pieces() {
    let (mut a, _, jobs) = two_together();
    a.execute("file.new", json!({})).unwrap();
    let jobs = jobs.lock().unwrap();
    let (job, tx) = &jobs[1];
    assert!(job.cancel.load(Ordering::Relaxed), "the run beside was called off with its mailbox");
    let inbox = GraphFolder { id: "M1".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() };
    let listing = Some(FolderListing { folders: vec![inbox], complete: true });
    let _ = tx.send(JmapMailResult { partial: true, listing, ..done(job) });
    let _ = tx.send(done(job));
    drop(jobs);
    a.poll_sync();
    assert!(a.extra_runs.is_empty());
    assert!(!a.session.mailbox.folders.iter().any(|f| f.server.is_some()), "nothing of the old run is here");
}

/// What the IMAP host was handed: the account, the run's own cancel when it went beside the first
/// (`None`: through [`Services::sync`], as the first run always goes), and where its pieces go.
type ImapRuns = Arc<Mutex<Vec<(Id, Option<Arc<std::sync::atomic::AtomicBool>>, mpsc::Sender<SyncResult>)>>>;

/// A window with IMAP accounts at these addresses, their passwords at hand, several accounts
/// read at once, and a host that keeps every run.
fn imap_window(addresses: &[&str]) -> (MailApp, Vec<Id>, ImapRuns) {
    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("", ""), 1_791_993_600, 0), Services::default());
    app.autosave = false;
    app.session.prefs.parallel_sync = true;
    let runs: ImapRuns = Default::default();
    let (first, beside) = (runs.clone(), runs.clone());
    app.services.sync = Some(Box::new(move |request: SyncRequest| {
        let (tx, rx) = mpsc::channel();
        first.lock().unwrap().push((request.account.id, None, tx));
        rx
    }));
    app.services.sync_beside = Some(Box::new(move |request: SyncRequest, cancel| {
        let (tx, rx) = mpsc::channel();
        beside.lock().unwrap().push((request.account.id, Some(cancel), tx));
        rx
    }));
    let accounts: Vec<Id> = addresses
        .iter()
        .map(|address| {
            let account = json!({"email": address, "incoming": {"host": "imap.example.org", "port": 993}, "outgoing": {"host": "smtp.example.org", "port": 465}});
            app.execute("account.add", account).unwrap()["id"].as_u64().unwrap()
        })
        .collect();
    for id in &accounts {
        app.passwords.insert(*id, "invented-password".into());
    }
    (app, accounts, runs)
}

/// A round the owner asked for, and a few frames for the runs beside the first to start.
fn round(a: &mut MailApp) {
    assert_eq!(a.execute("ui.sync", json!({})).unwrap()["started"], true);
    for _ in 0..3 {
        a.auto_sync();
    }
}

fn handed(runs: &ImapRuns) -> Vec<Id> {
    runs.lock().unwrap().iter().map(|(account, ..)| *account).collect()
}

/// The last piece of the run of `account`.
fn end_imap(runs: &ImapRuns, account: Id) {
    let runs = runs.lock().unwrap();
    let (_, _, tx) = runs.iter().find(|(whose, ..)| *whose == account).unwrap();
    tx.send(SyncResult { account, ..Default::default() }).unwrap();
}

#[test]
fn two_imap_accounts_are_read_together_when_it_is_on() {
    let (mut a, accounts, runs) = imap_window(&["ada@example.org", "bo@example.org"]);
    round(&mut a);
    let all = runs.lock().unwrap();
    assert_eq!(all.len(), 2, "both handed before either ends");
    assert!(accounts.iter().all(|id| all.iter().any(|(whose, ..)| whose == id)));
    assert!(all[0].1.is_none(), "the first run goes as it always did");
    let beside = all[1].1.as_ref().expect("the second goes beside it");
    assert!(!Arc::ptr_eq(beside, &a.services.sync_cancel.current()), "with a cancel of its own");
    assert!(a.syncing() && a.extra_runs_syncing());
    drop(all);
    a.call_off_ews_extras();
    assert!(runs.lock().unwrap()[1].1.as_ref().unwrap().load(Ordering::Relaxed), "the run beside is told to stop");
    assert!(!a.services.sync_cancel.load(Ordering::Relaxed), "the first goes on");
}

#[test]
fn an_imap_account_with_mail_to_send_waits_its_turn() {
    let (mut a, accounts, runs) = imap_window(&["ada@example.org", "bo@example.org"]);
    let outbox = a.session.mailbox.folder_of_kind(accounts[1], FolderKind::Outbox).unwrap();
    let waiting = mailcraft_model::Message {
        folder: outbox,
        subject: "Minutes".into(),
        to: vec![mailcraft_model::Address::new("", "kit@example.org")],
        ..Default::default()
    };
    a.session.mailbox.add_message(waiting).unwrap();
    round(&mut a);
    assert_eq!(handed(&runs), vec![accounts[0]], "the account with mail to send is not read beside the first");
    assert!(a.extra_runs.is_empty());
    end_imap(&runs, accounts[0]);
    a.poll_sync();
    a.auto_sync();
    assert_eq!(handed(&runs), accounts, "its own turn comes after");
    assert!(runs.lock().unwrap()[1].1.is_none(), "as the first run, which sends");
}

#[test]
fn an_imap_account_whose_password_isnt_at_hand_waits_its_turn() {
    let (mut a, accounts, runs) = imap_window(&["ada@example.org", "bo@example.org"]);
    a.passwords.remove(&accounts[1]);
    round(&mut a);
    assert_eq!(handed(&runs), vec![accounts[0]]);
    assert!(a.dialog.is_none(), "nothing beside the first asks for a password");
    assert_eq!(a.session.driver.round.queue.front().map(|(account, _)| *account), Some(accounts[1]), "it waits in the round");
}

#[test]
fn a_fourth_account_starts_when_any_run_ends() {
    let (mut a, accounts, runs) = imap_window(&["ada@example.org", "bo@example.org", "cy@example.org", "di@example.org"]);
    round(&mut a);
    assert_eq!(handed(&runs), accounts[..3].to_vec(), "three together at most");
    end_imap(&runs, accounts[1]);
    a.poll_sync();
    a.auto_sync();
    assert_eq!(handed(&runs), accounts, "the fourth goes once one of them is over");
    assert!(a.extra_runs.iter().any(|run| run.account == accounts[3]), "beside the first, still under way");
}

/// What the Graph host was handed: the account, the job's cancel, where its mail's pieces go (until
/// the test ends them) and where its answer goes.
type GraphJobs = Arc<Mutex<Vec<(Id, Arc<std::sync::atomic::AtomicBool>, Option<mpsc::SyncSender<GraphMailResult>>, mpsc::Sender<GraphResult>)>>>;

/// A host for Graph jobs that keeps every one, and a host for IMAP runs (the round leaves
/// Microsoft accounts out where there is none).
fn graph_host(app: &mut MailApp) -> GraphJobs {
    let jobs: GraphJobs = Default::default();
    let kept = jobs.clone();
    app.services.graph = Some(Box::new(move |req: GraphRequest| {
        let (tx, rx) = mpsc::channel();
        kept.lock().unwrap().push((req.account.id, req.cancel.clone(), req.mail_pieces.clone(), tx));
        rx
    }));
    if app.services.sync.is_none() {
        app.services.sync = Some(Box::new(|_: SyncRequest| mpsc::channel().1));
    }
    jobs
}

/// A Microsoft account at `address`, signed in this session unless `signed_out`.
fn microsoft(app: &mut MailApp, address: &str, signed_out: bool) -> Id {
    let id = app.execute("account.add", json!({"email": address, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    if !signed_out {
        let tokens = Tokens {
            access: "invented-access".into(),
            refresh: "invented-refresh".into(),
            expires_at: mailcraft_time::now() + 3_600,
            ..Default::default()
        };
        app.tokens.insert(id, tokens);
    }
    id
}

fn graph_accounts(jobs: &GraphJobs) -> Vec<Id> {
    jobs.lock().unwrap().iter().map(|(account, ..)| *account).collect()
}

#[test]
fn a_graph_and_a_jmap_account_are_read_together() {
    let (mut a, accounts, jobs) = jmap_window(&["ada@example.org"]);
    a.session.prefs.parallel_sync = true;
    let graph = graph_host(&mut a);
    let ms = microsoft(&mut a, "cy@example.org", false);
    round(&mut a);
    assert_eq!(jobs.lock().unwrap().len(), 1, "the JMAP account's run");
    assert_eq!(graph_accounts(&graph), vec![ms], "and the Microsoft account's beside it");
    {
        let graph = graph.lock().unwrap();
        assert!(!Arc::ptr_eq(&graph[0].1, &a.services.sync_cancel.current()), "with a cancel of its own");
    }
    assert!(a.extra_runs.iter().any(|run| run.account == ms));
    {
        let mut graph = graph.lock().unwrap();
        let (_, _, pieces, answer) = &mut graph[0];
        pieces.take().unwrap().send(GraphMailResult { account: ms, email: "cy@example.org".into(), ..Default::default() }).unwrap();
        answer.send(GraphResult { account: ms, ..Default::default() }).unwrap();
    }
    a.poll_sync();
    a.poll_sync();
    assert!(a.extra_runs.is_empty(), "the Microsoft account's run is over");
    assert!(a.sync_rx.is_some() && jobs.lock().unwrap()[0].0.request.account == accounts[0], "the JMAP account's goes on");
}

#[test]
fn stop_calls_off_every_run_of_every_kind() {
    let (mut a, _, imap) = imap_window(&["ada@example.org"]);
    let jmap: Jobs = Default::default();
    let kept = jmap.clone();
    a.services.jmap = Some(Box::new(move |job: JmapJob| {
        let (tx, rx) = mpsc::channel();
        kept.lock().unwrap().push((job, tx));
        rx
    }));
    let bo =
        a.execute("account.add", json!({"email": "bo@example.org", "kind": "jmap", "jmap": {"session": SESSION}})).unwrap()["id"].as_u64().unwrap();
    a.passwords.insert(bo, "invented-password".into());
    let graph = graph_host(&mut a);
    microsoft(&mut a, "cy@example.org", false);
    round(&mut a);
    assert_eq!(handed(&imap).len(), 1);
    assert_eq!(jmap.lock().unwrap().len(), 1);
    assert_eq!(graph_accounts(&graph).len(), 1, "three together, one of each kind");
    a.execute("ui.cancelSync", json!({})).unwrap();
    assert!(a.services.sync_cancel.load(Ordering::Relaxed), "the first run is told to stop");
    assert!(jmap.lock().unwrap()[0].0.cancel.load(Ordering::Relaxed), "and the JMAP run beside it");
    assert!(graph.lock().unwrap()[0].1.load(Ordering::Relaxed), "and the Graph run");
    assert!(a.extra_runs.iter().all(|run| run.is_cancelled()));
    assert!(a.session.driver.round.queue.is_empty(), "none put back in line");
}

#[test]
fn progress_rows_of_parallel_runs_end_each_on_its_own() {
    use mailcraft_engine::cmd::sync_progress::RunState;
    let (mut a, _, jobs) = two_together();
    let (first, beside) = {
        let jobs = jobs.lock().unwrap();
        let (job, tx) = &jobs[1];
        tx.send(done(job)).unwrap();
        (jobs[0].0.request.account, job.request.account)
    };
    a.poll_sync();
    let row = |id: Id| a.session.sync_progress.accounts.iter().find(|row| row.account == id).map(|row| row.state);
    assert_eq!(row(beside), Some(RunState::Done), "the run beside the first is done");
    assert!(!matches!(row(first), Some(RunState::Done | RunState::Stopped | RunState::Skipped)), "the first's row goes on: {:?}", row(first));
}

#[test]
fn the_inbox_pass_comes_before_any_run_beside_the_first() {
    let (mut a, _, jobs) = jmap_window(&[]);
    a.session.prefs.parallel_sync = true;
    let graph = graph_host(&mut a);
    let ms = microsoft(&mut a, "cy@example.org", false);
    let folders = vec![GraphFolder { id: "in".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }];
    let link = "https://graph.microsoft.com/v1.0/me/mailFolders/in/messages/delta?$deltatoken=one";
    let pages = vec![MessagePage { folder: "in".into(), link: link.into(), caught_up: true, ..Default::default() }];
    let seed = GraphMailResult {
        account: ms,
        email: "cy@example.org".into(),
        listing: Some(FolderListing { folders, complete: true }),
        pages,
        ..Default::default()
    };
    mailcraft_engine::cmd::graph_mail::apply_graph_mail(&mut a.session, seed).unwrap();
    let bo =
        a.execute("account.add", json!({"email": "bo@example.org", "kind": "jmap", "jmap": {"session": SESSION}})).unwrap()["id"].as_u64().unwrap();
    a.passwords.insert(bo, "invented-password".into());
    round(&mut a);
    assert_eq!(graph_accounts(&graph), vec![ms], "the Inbox pass");
    assert!(a.inbox_run.is_some());
    assert!(jobs.lock().unwrap().is_empty() && a.extra_runs.is_empty(), "nothing goes beside an Inbox pass");
}

#[test]
fn a_signed_out_microsoft_account_waits_its_turn() {
    let (mut a, _, jobs) = jmap_window(&["ada@example.org"]);
    a.session.prefs.parallel_sync = true;
    let graph = graph_host(&mut a);
    let ms = microsoft(&mut a, "cy@example.org", true);
    round(&mut a);
    assert_eq!(jobs.lock().unwrap().len(), 1);
    assert!(graph_accounts(&graph).is_empty() && a.extra_runs.is_empty(), "no run beside the first for it");
    assert!(a.dialog.is_none() && a.signing_in.is_none(), "nothing beside the first asks it to sign in");
    assert_eq!(a.session.driver.round.queue.front().map(|(account, _)| *account), Some(ms), "it waits in the round");
}
