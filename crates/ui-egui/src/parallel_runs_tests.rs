// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! fork: several accounts of any kind read at once (File › Options › "Send and receive several
//! accounts at once", [`mailcraft_engine::Prefs::parallel_sync`]): off, a round reads one account
//! after the other as it always did; on, up to three go together, one account never in two runs.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, mpsc};

use mailcraft_engine::Session;
use mailcraft_model::sync::{FolderListing, GraphFolder, JmapMailResult};
use mailcraft_model::{FolderKind, Id, Mailbox};
use serde_json::json;

use crate::jmap_mail::JmapJob;
use crate::{MailApp, Services};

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
    assert!(Arc::ptr_eq(&first.cancel, &a.services.sync_cancel), "the first run goes as it always did");
    assert!(
        !Arc::ptr_eq(&beside.cancel, &a.services.sync_cancel) && !Arc::ptr_eq(&beside.cancel, &first.cancel),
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
