// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Several Exchange server accounts sent and received together, and what was done to one of them
//! sent up at once, not after the others are read.
//!
//! A Send/Receive used to run one account at a time: the second account's mail waited for the
//! first's, and a message deleted or sent meanwhile waited for the whole read. Two kinds of run
//! now go beside the one that is under way ([`MailApp::sync_rx`]):
//!
//! - **A whole run** of the next account in the round, up to [`MOST_FULL`] beside the first
//!   (so three at most together: a server that throttles one mailbox's requests is not asked by
//!   more than that, and the accounts are different mailboxes, each with its own share).
//! - **A run that only goes up** ([`EwsMailRequest::push_only`]), one at a time, for an account
//!   with something waiting to go (a message deleted, moved, marked or sent) that is not being read
//!   by another run. It reads nothing.
//!
//! One account is never in two runs: an account whose own run is under way and that has more to
//! send is called off to go up first, as before ([`MailApp::auto_sync`]), so that two runs never
//! read and change the same mailbox together. Cancel and Stop reach all of them; a mailbox that
//! takes the place of the open one calls them off and what they still bring is thrown away.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};

use mailcraft_engine::cmd::ews_mail::apply_ews_mail;
use mailcraft_engine::sync_driver::Waiting;
use mailcraft_model::sync::{EwsMailRequest, EwsMailResult, GraphMailResult, JmapMailResult, SyncPhase, SyncResult};
use mailcraft_model::{AccountKind, Id};
use serde_json::json;

use crate::ews_mail::EwsJob;
use crate::jmap_mail::JmapJob;
use crate::{GraphResult, MailApp, MailRun, now_ms};

/// How often the accounts are looked at for something to take up beside a busy run (milliseconds).
const LOOK_MS: f64 = 1_500.0;
/// How often a run beside the first is looked at for something the owner did meanwhile (milliseconds).
const RUN_LOOK_MS: f64 = 3_000.0;
/// Most whole runs beside the first.
const MOST_FULL: usize = 2;

/// What became of starting a whole run beside the others.
enum ExtraStart {
    Started,
    /// It would send while a run's marks are still being written: it waits for them.
    GateShut,
    /// It can't go now for another reason (no password at hand, no request, the host refused it).
    Failed,
}

/// What kind of account a run beside the first is for, and where its pieces come from.
pub(crate) enum ExtraKind {
    Ews {
        pieces: Receiver<EwsMailResult>,
    },
    Jmap {
        pieces: Receiver<JmapMailResult>,
    },
    Imap {
        pieces: Receiver<SyncResult>,
    },
    /// The job's answer, and its mail's pieces until the last of them is in.
    Graph {
        rx: Receiver<GraphResult>,
        pieces: Option<Receiver<GraphMailResult>>,
    },
}

/// A piece of a run beside the first, of its kind.
enum Piece {
    Ews(EwsMailResult),
    Jmap(JmapMailResult),
    Imap(SyncResult),
}

impl Piece {
    /// The run's last piece.
    fn last(&self) -> bool {
        match self {
            Piece::Ews(p) => !p.partial,
            Piece::Jmap(p) => !p.partial,
            Piece::Imap(p) => !p.partial,
        }
    }
}

/// What a run beside the first has gathered so far, for its end (the kinds that need it).
#[derive(Default)]
pub(crate) struct RunState {
    /// What it made: changes taken up, messages sent (JMAP).
    made: usize,
    /// What it brought so far (IMAP).
    totals: mailcraft_engine::cmd::account::SyncTotals,
    /// What its mail's pieces said went wrong (Graph).
    problems: Vec<String>,
}

/// A run of an account beside the Send/Receive that is under way (fork: of any kind when the
/// owner lets several accounts be read at once, [`mailcraft_engine::Prefs::parallel_sync`]).
pub(crate) struct ExtraRun {
    pub(crate) account: Id,
    /// The mailbox opening it was started under ([`mailcraft_engine::Session::openings`]).
    opening: u64,
    pub(crate) kind: ExtraKind,
    cancel: Arc<AtomicBool>,
    /// It only takes up what was done here, and reads nothing.
    pub(crate) push_only: bool,
    /// Nobody asked for it: it is part of a round that started by itself.
    quiet: bool,
    /// How much was waiting to go when it began: more than that is the owner's doing meanwhile.
    baseline: usize,
    /// It was called off to let what the owner did go up first: it goes on after.
    called_off: bool,
    /// The owner pressed Stop: it ends at its next safe place and is not made again.
    stopped: bool,
    /// The password it went with, worth remembering once the server takes it (as the first run's is).
    sent: Option<mailcraft_model::secret::Secret>,
    /// A piece said the server turned the password down, or a certificate asks the owner.
    refused: bool,
    untrusted: bool,
    /// What it has gathered so far.
    state: RunState,
}

impl ExtraRun {
    fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

impl MailApp {
    /// Whether a whole run beside the first is under way: a Send/Receive is running.
    pub(crate) fn extra_runs_syncing(&self) -> bool {
        self.extra_runs.iter().any(|run| !run.push_only)
    }

    /// Whether Stop has something to stop: a Send/Receive under way, or a run beside the first,
    /// also one that only goes up and outlives the reads ([`MailApp::syncing`] is for what the round
    /// waits for, and does not count it).
    pub(crate) fn stoppable(&self) -> bool {
        self.syncing() || !self.extra_runs.is_empty()
    }

    /// Whether a run of `account` is under way beside the first.
    pub(crate) fn ews_extra_for(&self, account: Id) -> bool {
        self.extra_runs.iter().any(|run| run.account == account)
    }

    /// Whether `account` is in a run that is under way, the first or one beside it; a shared
    /// mailbox counts as its owner's account (they go over the same sign-in).
    pub(crate) fn in_a_run(&self, account: Id) -> bool {
        let mailbox = &self.session.mailbox;
        let owner = |id: Id| mailbox.owner_of(id).map_or(id, |o| o.id);
        let me = owner(account);
        self.sync_run.is_some_and(|(whose, ..)| owner(whose) == me)
            || self.graph_rx.as_ref().is_some_and(|(whose, ..)| owner(*whose) == me)
            || self.extra_runs.iter().any(|run| owner(run.account) == me)
    }

    /// Call off every run beside the first (Stop, a mailbox that takes the place of the open one).
    pub(crate) fn call_off_ews_extras(&mut self) {
        for run in self.extra_runs.drain(..) {
            run.cancel();
        }
    }

    /// Stop every run beside the first at its next safe place: what it brought stays.
    pub(crate) fn stop_ews_extras(&mut self) {
        for run in &mut self.extra_runs {
            run.cancel();
            run.called_off = false;
            run.stopped = true;
        }
    }

    /// Whether more than the runs now going may start: nothing stops it (offline, a question to
    /// answer, an unconfirmed mailbox) and the host runs Exchange.
    fn ews_extra_can_start(&self) -> bool {
        self.services.can_sync()
            && self.dialog.is_none()
            && !self.offline()
            && !self.unconfirmed
            && !self.data_removed
            && self.signing_in.is_none()
            && !self.approving()
            && self.secret_read.is_none()
    }

    /// Beside a run that is under way, start the next account of the round (a whole run, up to
    /// [`MOST_FULL`] beside the first), and a run that only goes up for an account with something
    /// waiting to go. Called every frame by [`MailApp::auto_sync`].
    pub(crate) fn extra_runs_step(&mut self) {
        let busy = self.sync_rx.is_some() || self.graph_rx.is_some() || self.extra_runs_syncing();
        if !busy || !self.ews_extra_can_start() {
            return;
        }
        self.call_off_extra_for_changes();
        // The next account of the round, a whole run beside the others (when what is under way is
        // an Exchange account's run: the rest of the round waits its turn as it did).
        // (fork: with several accounts read at once, the next account of any kind, beside a run of
        // any kind; three together at most, also once the first is over.)
        let parallel = self.session.prefs.parallel_sync;
        let exchange_run = matches!(self.sync_rx, Some(MailRun::Ews { .. })) || self.extra_runs_syncing();
        let full = self.extra_runs.iter().filter(|run| !run.push_only).count();
        // (While a run waits for its marks to be written, the account first in line keeps its place
        // and waits when it has a message to send, which `start_extra` would turn down. One with
        // nothing to send has no use for the gate and goes.)
        let gate_shut = self.send_gate.is_some() || self.session.driver.sending.gate_waits();
        let most = if parallel && !self.run_under_way() { MOST_FULL + 1 } else { MOST_FULL };
        if (exchange_run || parallel)
            && full < most
            && self.session.driver.round.inbox_queue.is_empty()
            && (!parallel || self.inbox_run.is_none())
            && let Some(&(account, quiet)) = self.session.driver.round.queue.front()
            && !(gate_shut && mailcraft_engine::cmd::graph_send::waiting(&self.session, account) > 0)
            && self.session.mailbox.account(account).is_some_and(|a| parallel || a.kind == AccountKind::Exchange)
            && !self.calendar_job_for(account)
            && !self.ews_extra_for(account)
            && self.sync_run.is_none_or(|(whose, ..)| whose != account)
            && (!parallel || !self.in_a_run(account))
            && self.extra_ready(account)
            && (!quiet || self.can_sync_quietly(account))
        {
            self.start_front_extra(account, quiet);
            return;
        }
        self.ews_push_lane();
    }

    /// Start the account first in line beside the others, taking it out of the line. One whose run
    /// would send while the gate is shut (a message of its fell due after the line was looked at)
    /// goes back to the front and waits its turn; one that can't go for another reason is left out
    /// of the round.
    pub(crate) fn start_front_extra(&mut self, account: Id, quiet: bool) {
        self.session.driver.round.queue.pop_front();
        match self.start_extra(account, quiet) {
            ExtraStart::Started => {}
            ExtraStart::GateShut => {
                self.session.driver.round.queue.push_front((account, quiet));
            }
            ExtraStart::Failed => {
                self.session.sync_progress.leave_out(account);
            }
        }
    }

    /// A run beside the first whose account has more waiting to go than when it began is called
    /// off, which loses nothing: it goes up first, and the account's run is made again after.
    fn call_off_extra_for_changes(&mut self) {
        let now = now_ms();
        if !self.session.driver.auto_sync() || now - self.ews_extra_checked < RUN_LOOK_MS {
            return;
        }
        self.ews_extra_checked = now;
        // (A run the owner stopped is not called off again: it would be made again after.)
        let reading: Vec<(usize, Id)> = self
            .extra_runs
            .iter()
            .enumerate()
            .filter(|(_, run)| !run.push_only && !run.called_off && !run.stopped)
            .map(|(at, run)| (at, run.account))
            .collect();
        for (at, account) in reading {
            let waiting = self.waiting_looked(account);
            if waiting > self.extra_runs[at].baseline {
                self.extra_runs[at].cancel();
                self.extra_runs[at].called_off = true;
            } else {
                // What the server took meanwhile lowers the line: a change made after that counts.
                // (What it refused stays, and stays counted: it is not a new change.)
                self.extra_runs[at].baseline = waiting;
            }
        }
    }

    /// Whether a whole run of `account` could go beside the others without asking anything: the
    /// host runs its kind and its secret or token is at hand.
    fn extra_ready(&self, account: Id) -> bool {
        match self.session.mailbox.account(account).map(|a| a.kind) {
            Some(AccountKind::Exchange) => self.services.ews.is_some() && self.ews_secret(account).is_some(),
            Some(AccountKind::Jmap) => self.services.jmap.is_some() && self.jmap_secret(account).is_some(),
            // (A run with mail to send waits its turn: one run marks what it sends at a time.)
            Some(AccountKind::Imap) => {
                self.services.sync_beside.is_some() && self.outbox_empty(account) && self.imap_secret_at_hand(account).is_some()
            }
            // (A shared mailbox goes at its own turn: it is read with its owner's sign-in.)
            Some(AccountKind::Microsoft) => {
                self.services.graph.is_some()
                    && self.session.mailbox.account(account).is_some_and(|a| !a.is_shared())
                    && self.graph_refresh_at_hand(account).is_some()
            }
            _ => false,
        }
    }

    /// Start a whole run of `account` beside the others, by its kind, or say why it can't go now.
    fn start_extra(&mut self, account: Id, quiet: bool) -> ExtraStart {
        let started = match self.session.mailbox.account(account).map(|a| a.kind) {
            Some(AccountKind::Exchange) => return self.start_ews_extra(account, quiet),
            Some(AccountKind::Jmap) => self.start_jmap_extra(account, quiet),
            Some(AccountKind::Imap) => self.start_imap_extra(account, quiet),
            Some(AccountKind::Microsoft) => self.start_graph_extra(account, quiet),
            _ => false,
        };
        // (The fork, audit 2026-12-16.) One that only waits for another run's send marks goes
        // later in this round; it isn't left out of it.
        if started {
            ExtraStart::Started
        } else if self.send_gate.is_some() || self.session.driver.sending.gate_waits() {
            ExtraStart::GateShut
        } else {
            ExtraStart::Failed
        }
    }

    /// Whether nothing of `account` waits in its Outbox (held or not: either way, a run beside the
    /// first leaves it to the account's own turn).
    fn outbox_empty(&self, account: Id) -> bool {
        let mailbox = &self.session.mailbox;
        mailbox.folder_of_kind(account, mailcraft_model::FolderKind::Outbox).is_none_or(|outbox| mailbox.count(outbox) == 0)
    }

    /// The refresh token a Graph run of `account` would ask for its token with, when one is at hand
    /// (kept this session, or with the operating system): without, the owner signs in at its turn.
    fn graph_refresh_at_hand(&self, account: Id) -> Option<String> {
        let kept = self.tokens.get(&account).or(self.graph_tokens.get(&account)).map(|t| t.refresh.clone());
        let refresh = mailcraft_engine::sync_driver::refresh_token(kept.as_deref(), self.remembered("refresh", account).map(|r| r.to_string()));
        (!refresh.is_empty()).then_some(refresh)
    }

    /// Start a whole run of the Microsoft account `account` (kept in step through Graph) beside the
    /// others, with a cancel of its own; false when it can't go now (no sign-in at hand: nothing
    /// beside the first asks the owner to sign in).
    fn start_graph_extra(&mut self, account: Id, quiet: bool) -> bool {
        use mailcraft_engine::sync_driver::{MailStart, plan_graph_mail};
        if self.services.graph.is_none() || self.session.mailbox.account(account).is_none_or(|a| a.is_shared()) {
            return false;
        }
        let Some(refresh) = self.graph_refresh_at_hand(account) else { return false };
        // (The fork, audit 2026-12-16.) What an earlier run handed to the server without an answer
        // is held before the plan is made, as the first run and EWS's do: not sent a second time.
        if let Some(first) = self.session.send_hold_unanswered(account) {
            self.status(first);
        }
        let Ok(MailStart::Run(plan)) = plan_graph_mail(&self.session, account, true, refresh) else { return false };
        // One mark of what is being sent at a time: a send waits while another run's marks are written.
        if !plan.mail.sends.is_empty() && (self.send_gate.is_some() || self.session.driver.sending.gate_waits()) {
            return false;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let baseline = self.waiting_to_go(account);
        let (ask, taken) = self.graph_mail_ask(*plan, cancel.clone());
        let Ok(rx) = self.hand_graph(account, ask) else { return false };
        self.push_extra(account, ExtraKind::Graph { rx, pieces: Some(taken) }, cancel, None, false, quiet, baseline);
        log::info!("graph run: this account's Send/Receive goes beside the one under way");
        true
    }

    /// Start a whole run of the IMAP account `account` beside the others, with a cancel of its own;
    /// false when it can't go now (mail to send, or no password or token at hand: nothing beside
    /// the first asks or signs in).
    fn start_imap_extra(&mut self, account: Id, quiet: bool) -> bool {
        if self.services.sync_beside.is_none() || !self.outbox_empty(account) {
            return false;
        }
        let Some((password, access)) = self.imap_secret_at_hand(account) else { return false };
        let Ok(mut request) = mailcraft_engine::cmd::account::sync_request(&self.session, account) else { return false };
        if !request.outbox.is_empty() {
            return false;
        }
        if let Some(first) = self.session.send_hold_unanswered(account) {
            self.status(first);
        }
        if !password.is_empty() {
            self.passwords.insert(account, password.clone());
        }
        // A run that only tells the server what changed here, when that is all it was started for.
        request.push_only = self.session.driver.round.push_only_next.remove(&account) && quiet;
        (request.password, request.access_token) = (password.clone(), access);
        let cancel = Arc::new(AtomicBool::new(false));
        let baseline = self.waiting_to_go(account);
        let Some(pieces) = self.services.sync_beside.as_ref().map(|run| run(request, cancel.clone())) else { return false };
        let sent = Some(password.clone()).filter(|password| !password.is_empty());
        self.push_extra(account, ExtraKind::Imap { pieces }, cancel, sent, false, quiet, baseline);
        log::info!("imap run: this account's Send/Receive goes beside the one under way");
        true
    }

    /// Start a whole run of the JMAP account `account` beside the others, with a cancel of its
    /// own; false when it can't go now (no secret at hand: nothing beside the first asks).
    fn start_jmap_extra(&mut self, account: Id, quiet: bool) -> bool {
        let Some(secret) = self.jmap_secret(account) else { return false };
        // (The fork, audit 2026-12-16.) As for Graph above: held, not sent again.
        if let Some(first) = self.session.send_hold_unanswered(account) {
            self.status(first);
        }
        let Ok(request) = self.jmap_request(account, quiet) else { return false };
        // One mark of what is being sent at a time: a send waits while another run's marks are written.
        if !request.sends.is_empty() && (self.send_gate.is_some() || self.session.driver.sending.gate_waits()) {
            return false;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let baseline = self.waiting_to_go(account);
        // (The fork: as a first run does, #1524.)
        self.remote_pictures.run_started(account, &secret);
        let Ok(pieces) = self.hand_jmap(account, JmapJob { request, secret: secret.into(), cancel: cancel.clone() }) else { return false };
        self.push_extra(account, ExtraKind::Jmap { pieces }, cancel, None, false, quiet, baseline);
        log::info!("jmap run: this account's Send/Receive goes beside the one under way");
        self.session.sync_progress.phase(account, SyncPhase::Folders);
        true
    }

    /// Start a whole run of `account` beside the others, or say why it can't go now.
    fn start_ews_extra(&mut self, account: Id, quiet: bool) -> ExtraStart {
        let Some(secret) = self.ews_secret(account) else { return ExtraStart::Failed };
        if let Some(first) = self.session.send_hold_unanswered(account) {
            self.status(first);
        }
        let params = json!({"account": account, "background": quiet, "inboxPass": false});
        let Ok(request) = self.session.run("sync.ewsRequest", &params) else { return ExtraStart::Failed };
        let Ok(mut request) = serde_json::from_value::<EwsMailRequest>(request) else { return ExtraStart::Failed };
        if !request.sends.is_empty() && (self.send_gate.is_some() || self.session.driver.sending.gate_waits()) {
            return ExtraStart::GateShut;
        }
        if self.unconfirmed {
            request.trusted.clear();
        }
        // A read of its calendar alone may have been asked for before what this run sends (#2418).
        self.ews_calendar_stop_for(account);
        let baseline = self.waiting_to_go(account);
        if !self.hand_extra(account, request, secret, false, quiet, baseline) {
            return ExtraStart::Failed;
        }
        log::info!("ews run: this account's Send/Receive goes beside the one under way");
        // (Send/Receive Progress: under way from now, the server's folders first.)
        self.session.sync_progress.phase(account, SyncPhase::Folders);
        ExtraStart::Started
    }

    /// Hand the run to the host and keep it as one beside the first.
    fn hand_extra(&mut self, account: Id, request: EwsMailRequest, secret: String, push_only: bool, quiet: bool, baseline: usize) -> bool {
        let cancel = Arc::new(AtomicBool::new(false));
        let secret = mailcraft_model::secret::Secret::from(secret);
        let sent = Some(secret.clone());
        let job = EwsJob { request, secret, cancel: cancel.clone(), on_screen: self.ews_on_screen.clone() };
        let Ok(pieces) = self.hand_ews(account, job) else { return false };
        self.push_extra(account, ExtraKind::Ews { pieces }, cancel, sent, push_only, quiet, baseline);
        true
    }

    /// Keep a run handed to the host as one beside the first.
    #[allow(clippy::too_many_arguments)]
    fn push_extra(
        &mut self,
        account: Id,
        kind: ExtraKind,
        cancel: Arc<AtomicBool>,
        sent: Option<mailcraft_model::secret::Secret>,
        push_only: bool,
        quiet: bool,
        baseline: usize,
    ) {
        self.extra_runs.push(ExtraRun {
            account,
            opening: self.session.openings(),
            kind,
            cancel,
            push_only,
            quiet,
            baseline,
            called_off: false,
            stopped: false,
            sent,
            refused: false,
            untrusted: false,
            state: RunState::default(),
        });
    }

    /// Start a run that only goes up for an Exchange server account (not one being read) that has
    /// something waiting to go. Looks only every [`LOOK_MS`].
    fn ews_push_lane(&mut self) {
        if self.services.ews.is_none() || self.extra_runs.iter().any(|run| run.push_only) {
            return;
        }
        let now = now_ms();
        if !self.session.driver.auto_sync() || now - self.ews_push_checked < LOOK_MS {
            return;
        }
        self.ews_push_checked = now;
        let reading: Vec<Id> = self.sync_run.iter().map(|(account, ..)| *account).chain(self.extra_runs.iter().map(|run| run.account)).collect();
        let waiting: Vec<Waiting> = self
            .server_accounts()
            .into_iter()
            .filter(|account| !reading.contains(account))
            .filter(|account| self.session.mailbox.account(*account).is_some_and(|a| a.kind == AccountKind::Exchange))
            // (One whose password the server turned down, or whose certificate asks, is not tried by itself.)
            .filter(|account| self.can_sync_quietly(*account))
            .map(|account| Waiting { account, count: self.waiting_looked(account) })
            .collect();
        for account in self.session.driver.round.pushes_due(&waiting, now) {
            if self.start_ews_push(account) {
                return;
            }
        }
    }

    /// Start the run of `account` that only goes up; false when it can't go now (its password
    /// isn't at hand, its folders aren't the server's yet, the mailbox couldn't be saved for a send).
    fn start_ews_push(&mut self, account: Id) -> bool {
        let Some(secret) = self.ews_secret(account) else { return false };
        // A message an earlier run handed to the server, whose answer never came back, is held for
        // the owner before any request is made (AU3-26).
        if let Some(first) = self.session.send_hold_unanswered(account) {
            self.status(first);
        }
        let params = json!({"account": account, "pushOnly": true});
        let Ok(request) = self.session.run("sync.ewsRequest", &params) else { return false };
        let Ok(mut request) = serde_json::from_value::<EwsMailRequest>(request) else { return false };
        // One mark of what is being sent at a time: a send waits while another run's marks are written.
        if !request.sends.is_empty() && (self.send_gate.is_some() || self.session.driver.sending.gate_waits()) {
            return false;
        }
        // A certificate a file trusts counts once the owner has confirmed the file (AU3-02).
        if self.unconfirmed {
            request.trusted.clear();
        }
        if !self.hand_extra(account, request, secret, true, true, 0) {
            return false;
        }
        log::info!("ews push: a run of its own for what was done here, beside the Send/Receive");
        true
    }

    /// Take in what the runs beside the first have brought, a few pieces a frame. Called by
    /// [`MailApp::poll_sync`].
    pub(crate) fn poll_ews_extras(&mut self, frame: &mut crate::ews_mail::EwsFrame) {
        // A piece can take the whole frame: another of the runs goes first each time.
        if self.extra_runs.len() > 1 {
            self.extra_runs.rotate_left(1);
        }
        let mut at = 0;
        while at < self.extra_runs.len() {
            if self.poll_extra(at, frame) {
                self.extra_runs.remove(at);
            } else {
                at += 1;
            }
        }
    }

    /// Take in the pieces of the run at `at`, a few at a time; true when it is over.
    fn poll_extra(&mut self, at: usize, frame: &mut crate::ews_mail::EwsFrame) -> bool {
        loop {
            // (Over the frame's time: what is left waits in the channel, and the window looks again.)
            if !frame.may_take() {
                self.ews_more = true;
                return false;
            }
            let got = match &self.extra_runs[at].kind {
                ExtraKind::Ews { pieces } => pieces.try_recv().map(Piece::Ews),
                ExtraKind::Jmap { pieces } => pieces.try_recv().map(Piece::Jmap),
                ExtraKind::Imap { pieces } => pieces.try_recv().map(Piece::Imap),
                // (Its pieces, then the job's answer.)
                ExtraKind::Graph { .. } => return self.poll_graph_extra(at),
            };
            let piece = match got {
                Ok(piece) => {
                    frame.took();
                    piece
                }
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => {
                    self.lost_extra(at);
                    return true;
                }
            };
            let last = piece.last();
            if self.extra_runs[at].opening != self.session.openings() {
                // Another mailbox took the place of the one the run was for: what it still brings is nobody's.
                self.extra_runs[at].cancel();
            } else {
                match piece {
                    Piece::Ews(piece) => self.take_in_extra(at, piece),
                    Piece::Jmap(piece) => self.take_in_jmap_extra(at, piece),
                    Piece::Imap(piece) => self.take_in_imap_extra(at, piece),
                }
            }
            if last {
                return true;
            }
        }
    }

    /// The run at `at` ended without its last piece (its thread ended early): nothing more comes,
    /// and what waits to go is looked at again later, not at once.
    fn lost_extra(&mut self, at: usize) {
        let (account, push_only) = (self.extra_runs[at].account, self.extra_runs[at].push_only);
        log::warn!("ews run: a run beside the first stopped without its last piece (its thread ended early)");
        self.session.end_run_unfinished(account);
        if !push_only {
            self.logged_problems.end_run(account, "mail");
        }
        self.note_pushed(account);
    }

    /// Take in a piece of the JMAP run at `at`; the last one ends it, as the first run's does
    /// ([`MailApp::poll_jmap`]).
    fn take_in_jmap_extra(&mut self, at: usize, piece: JmapMailResult) {
        let (account, last) = (self.extra_runs[at].account, !piece.partial);
        let (whole, refused, made) = self.jmap_piece(account, piece);
        let run = &mut self.extra_runs[at];
        run.refused |= refused;
        run.state.made = run.state.made.saturating_add(made);
        if last {
            let run = &self.extra_runs[at];
            let again = run.called_off.then_some((account, run.quiet));
            let (refused, made) = (run.refused, run.state.made);
            self.end_jmap_run(account, again, refused, whole, made);
        }
    }

    /// Take in what the Graph run at `at` brought, its mail's pieces a few at a time and then the
    /// job's answer, which ends it as the first run's does ([`MailApp::poll_graph`]); true when it
    /// is over.
    fn poll_graph_extra(&mut self, at: usize) -> bool {
        let (account, gone) = (self.extra_runs[at].account, self.extra_runs[at].opening != self.session.openings());
        if let ExtraKind::Graph { pieces: Some(pieces), .. } = &self.extra_runs[at].kind {
            let (mut taken, mut over) = (Vec::new(), false);
            // A few a frame: each one redraws the lists, and the window should stay quick.
            for _ in 0..4 {
                match pieces.try_recv() {
                    Ok(piece) => taken.push(piece),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        over = true;
                        break;
                    }
                }
            }
            if gone {
                // Another mailbox took the place of the one the run was for: what it still brings is nobody's.
                self.extra_runs[at].cancel();
            } else if !taken.is_empty() {
                let run = &mut self.extra_runs[at];
                run.state.made = run.state.made.saturating_add(taken.len());
                let mut problems = std::mem::take(&mut run.state.problems);
                self.take_in_graph_pieces(account, taken, &mut problems);
                self.extra_runs[at].state.problems = problems;
            }
            if !over {
                return false;
            }
            if let ExtraKind::Graph { pieces, .. } = &mut self.extra_runs[at].kind {
                *pieces = None;
            }
        }
        let ExtraKind::Graph { rx, .. } = &self.extra_runs[at].kind else { return true };
        let (mut result, answered) = match rx.try_recv() {
            Ok(result) => (result, true),
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                log::warn!("graph, account {account}: a run beside the first ended without an answer (its thread ended early)");
                self.session.end_run_unfinished(account);
                (GraphResult { account, ..Default::default() }, false)
            }
        };
        if gone {
            return true;
        }
        self.graph_answer_held(account, &mut result, answered);
        let (quiet, called_off, streamed) = (self.extra_runs[at].quiet, self.extra_runs[at].called_off, self.extra_runs[at].state.made > 0);
        // Called off to let what was done meanwhile go up first: it goes on after.
        if called_off && !self.session.driver.round.queue.iter().any(|(whose, _)| *whose == account) {
            self.session.driver.round.queue.push_front((account, quiet));
        }
        let problems = std::mem::take(&mut self.extra_runs[at].state.problems);
        if let Some(errors) = self.graph_answer_taken(account, quiet, false, result, streamed, false, problems) {
            // (Only accounts kept in step through Graph go beside the first: none has a mail server's leg.)
            self.note_sync_problems(account, &errors, true);
        }
        true
    }

    /// Take in a piece of the IMAP run at `at`; the last one ends it, as the first run's does
    /// ([`MailApp::poll_sync`]).
    fn take_in_imap_extra(&mut self, at: usize, piece: SyncResult) {
        let (account, last) = (self.extra_runs[at].account, !piece.partial);
        let mut totals = std::mem::take(&mut self.extra_runs[at].state.totals);
        let (refused, signed_in) = self.take_in_imap(account, vec![piece], &mut totals);
        self.extra_runs[at].state.totals = totals;
        self.extra_runs[at].refused |= refused;
        // The server let the run in: the password it went with is worth remembering (#802).
        if signed_in {
            self.keep_extra_password(at);
        }
        if !last {
            return;
        }
        self.logged_problems.end_run(account, "mail");
        // What it sent is filed, and what it didn't is known not to have gone (AU3-26).
        self.session.send_run_answered(account);
        // Called off to let what was done meanwhile go up first: it goes on after.
        let (called_off, quiet) = (self.extra_runs[at].called_off, self.extra_runs[at].quiet);
        if called_off {
            self.session.driver.round.queue.push_front((account, quiet));
        }
        let run = &mut self.extra_runs[at];
        let (totals, refused, sent) = (std::mem::take(&mut run.state.totals), run.refused, run.sent.take());
        self.end_imap_run(account, totals, refused, sent, None, false, false);
    }

    /// Take in a piece of the run at `at`; the last one ends it.
    fn take_in_extra(&mut self, at: usize, piece: EwsMailResult) {
        let (account, push_only) = (self.extra_runs[at].account, self.extra_runs[at].push_only);
        let (last, whole) = (!piece.partial, piece.whole);
        self.extra_runs[at].refused |= piece.auth_refused;
        // The server answered with its folders or its mail: it took the password (#802).
        if piece.server_answered() {
            self.keep_extra_password(at);
        }
        let mut saw = false;
        if !push_only {
            self.note_read_piece(at, &piece);
            saw = self.folder_look_saw(account, &piece);
        }
        let stretch = piece.directory.as_deref().and_then(crate::ews_calendar::read_stretch);
        // (What the server took lowers its line at once, as the first run's does: a change the
        // owner makes before the next look still counts, [`MailApp::call_off_extra_for_changes`].)
        let (applied, took) = self.take_counted(account, piece, apply_ews_mail);
        if let Some(run) = self.extra_runs.get_mut(at) {
            run.baseline = run.baseline.saturating_sub(took);
        }
        match applied {
            Ok(said) => {
                self.folder_look_taken(saw);
                // (The days of the calendar it read count as read, as for the first run's, #2418.)
                self.ews_calendar_run_read(stretch, &said);
                // (A rule's desktop alert for mail this run took in, as for the first run's.)
                crate::alerts::downloaded(self, &said);
                self.note_ews_answer(account, &said, last && !push_only);
            }
            Err(e) => {
                // A piece that was refused is not skipped over: the run is called off.
                self.status(e.to_string());
                self.session.driver.sending.doubted(account);
                if !last {
                    self.extra_runs[at].cancel();
                }
            }
        }
        if last {
            self.finish_extra(at, whole);
        }
    }

    /// The password the run at `at` went with is worth remembering (when the owner lets it be): once
    /// a run at most, and never after a piece said a sign-in was refused.
    fn keep_extra_password(&mut self, at: usize) {
        if self.extra_runs[at].refused || !self.ui.remember_sign_in {
            return;
        }
        let Some(sent) = self.extra_runs[at].sent.take() else { return };
        let account = self.extra_runs[at].account;
        self.keep_password_sent(account, &sent);
    }

    /// What a piece of a run that reads says besides its mail: more to fetch whole, how the run
    /// signed in, a certificate that asks the owner.
    fn note_read_piece(&mut self, at: usize, piece: &EwsMailResult) {
        let account = self.extra_runs[at].account;
        // New mail may be waiting to be fetched whole: the background looks again.
        if !piece.pages.is_empty() {
            self.session.driver.fetch.wake();
        }
        if !piece.signed_in_with.is_empty() {
            self.ews_signed_in.insert(account, piece.signed_in_with.clone());
        }
        if !piece.untrusted.is_empty() {
            self.ews_certificate.insert(account, piece.untrusted.clone());
            self.extra_runs[at].untrusted = true;
        }
    }

    /// The end of the run at `at`, as the first run's is ([`MailApp::poll_ews`]).
    fn finish_extra(&mut self, at: usize, whole: bool) {
        let (account, push_only, quiet, called_off, refused, untrusted) = {
            let run = &self.extra_runs[at];
            (run.account, run.push_only, run.quiet, run.called_off, run.refused, run.untrusted)
        };
        if !push_only {
            self.logged_problems.end_run(account, "mail");
        }
        // What it sent is filed, and what it didn't is known not to have gone (AU3-26).
        self.session.send_run_answered(account);
        // Called off to let what was done meanwhile go up first: it goes on after.
        if called_off {
            self.session.driver.round.queue.push_front((account, quiet));
        }
        if refused {
            self.ews_password_refused(account);
        } else if untrusted {
            // The certificate question comes first (File › Info): no round by itself tries again.
            self.jmap_refused.insert(account);
        } else if whole && !push_only {
            self.keep_extra_password(at);
            self.ews_certificate.remove(&account);
            self.note_sync_problems(account, &[], true);
        }
        self.note_pushed(account);
    }
}
