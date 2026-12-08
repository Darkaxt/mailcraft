# Parallel Send/Receive Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** With an owner setting on (off by default), up to three accounts of a Send/Receive round run together, of any kind (IMAP, Microsoft Graph, JMAP, Exchange).

**Architecture:** Generalize the Exchange lane (`crates/ui-egui/src/ews_push_lane.rs`): the first run keeps its slots (`sync_rx`, `graph_rx`, `sync_run`); runs beside it live in `MailApp::extra_runs: Vec<ExtraRun>` with a per-kind receiver and all per-run state (cancel flag, opening, baseline, called-off, stopped, password, refusal, totals, problems). Each kind's starter is split into "build and hand to the host" and "record as the first run"; each kind's poll is split into "take in a piece with this run's state" and "the first run's slots".

**Tech Stack:** Rust workspace, egui + egui_kittest tests.

**Spec:** `docs/superpowers/specs/2026-12-08-parallel-sync-design.md`

## Global Constraints

- Off by default: `Prefs.parallel_sync = false`; with it off, no non-Exchange run ever starts beside another (today's behaviour).
- At most 2 whole runs beside the first (`MOST_FULL = 2`, unchanged).
- One account is never in two runs; a shared mailbox counts as its owner's account (`mailbox.owner_of`).
- Runs beside the first never touch `services.sync_cancel`; each has its own `Arc<AtomicBool>`.
- A run beside the first starts only when: `inbox_queue` is empty, `!calendar_job_for(account)`, the secret/token is at hand, `can_sync_quietly(account)` when nobody asked, `send_gate` is free and `!sending.gate_waits()`.
- Headless host (`crates/host/src/sync.rs`) and mobile stay sequential.
- Owner rules: CI is the test gate; locally only `cargo fmt --all -- --check` and the gated `xtask i18n` write when strings change. No `unsafe`. Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. Stop pressed while three runs go: every run ends at its next safe place; none is made again by itself.
2. One run's mailbox opening check throws away only its own pieces; another run's results keep applying.
3. A password turned down in a run beside the first is forgotten for that account only, and a later round doesn't start it quietly.
4. Send/Receive Progress: a row ends when its own run ends, while the other runs' rows stay under way (`settle_progress`).
5. A round of four accounts with the setting on: the fourth starts when any of the three ends, not only when the first does.

---

### Task 1: The setting

**Files:**
- Modify: `crates/engine/src/session.rs` (`Prefs`, near `sync_minutes` ~1214 and default ~1327): `pub parallel_sync: bool`, default `false`, saved like `sync_minutes` (same serde treatment).
- Modify: `crates/engine/src/cmd/file.rs`: `file.options` reads/writes `parallelSync` (bool) beside `syncMinutes` (~733) and its description (~50).
- Modify: `crates/ui-egui/src/backstage.rs` (~716, beside `opt_sync_minutes`): checkbox `tl!("Send and receive several accounts at once")`, tooltip/note `tl!("Up to three accounts are read together. Off: one after the other.")`, runs `file.options {"parallelSync": bool}`.
- Test: `crates/engine/src/cmd/file_parallel_sync_tests.rs` (registered from `file.rs` like its other `#[path]` tests).

**Interfaces:**
- Produces: `session.prefs.parallel_sync: bool`.

- [ ] **Step 1: Tests** `parallel_sync_is_off_by_default` (fresh `Session`: `!s.prefs.parallel_sync`; `file.options` with `{}` answers `parallelSync: false`), `file_options_turn_parallel_sync_on_and_off` (set true → prefs true and answer true; set false → false), `parallel_sync_is_kept_with_the_mailbox` (serialize/deserialize the prefs as `sync_minutes` is tested, value survives).
- [ ] **Step 2: Implement** the three edits above.
- [ ] **Step 3:** gated i18n write; `cargo fmt --all -- --check`.
- [ ] **Step 4: Commit** `Parallel sync: the setting`.

### Task 2: A kind-neutral lane (Exchange unchanged)

**Files:**
- Modify: `crates/ui-egui/src/ews_push_lane.rs`: `ExtraRun` gets `pub(crate) kind: ExtraKind`; `pub(crate) enum ExtraKind { Ews { pieces: Receiver<EwsMailResult> } }` (other variants added by Tasks 3–5). Rename `MailApp::ews_extra` → `extra_runs` everywhere (`lib.rs`, `ews_mail.rs`, `ews_calendar.rs`, `data_removal.rs`, `jobs.rs`, tests). Keep the module name.
- Modify: `ews_extra_runs` → `extra_runs_step`: the whole-run branch runs when `exchange_run` (today's condition) **or** `self.session.prefs.parallel_sync`; it dispatches on the front account's kind through `fn start_extra(&mut self, account: Id, quiet: bool) -> bool` (Exchange → `start_ews_extra`; other kinds → `false` until Tasks 3–5). The front-account gates add: not in any run counting a shared mailbox as its owner (`fn in_a_run(&self, account: Id) -> bool`, checks `sync_run`, `graph_rx`, `extra_runs`, mapping through `owner_of`).
- Modify: `lib.rs` `auto_sync` `front_busy` (~5459): holds the front while `extra_runs_syncing()` only when the lane can't take it (setting off and not Exchange, or the cap reached).
- Modify: `syncing`, `stoppable`, `run_under_way`, `ui.cancelSync` availability (~3125) and `settle_progress` (~5520) count `extra_runs` whole runs of every kind (`extra_runs_syncing()`).
- Test: `crates/ui-egui/src/parallel_runs_tests.rs` (new, `#[cfg(test)] #[path]` from `ews_push_lane.rs`), fakes copied from `ews_push_lane_tests.rs`.

**Interfaces:**
- Produces: `ExtraKind`, `MailApp::extra_runs`, `fn start_extra(&mut self, account: Id, quiet: bool) -> bool`, `fn in_a_run(&self, account: Id) -> bool`, `fn extra_runs_syncing(&self) -> bool`.

- [ ] **Step 1: Tests** `parallel_sync_off_keeps_one_account_at_a_time` (two JMAP accounts with fake `services.jmap`, `ui.sync` all: one job handed until its last piece), `a_shared_mailbox_and_its_owner_are_one_account` (`in_a_run(shared)` true while the owner's run goes). Existing `ews_push_lane_tests` stay green.
- [ ] **Step 2: Implement.**
- [ ] **Step 3:** `cargo fmt --all -- --check`.
- [ ] **Step 4: Commit** `Parallel sync: a lane for every kind of account`.

### Task 3: JMAP runs beside the first

**Files:**
- Modify: `crates/ui-egui/src/jmap_mail.rs`: split `start_jmap_mail` into `fn jmap_job(&mut self, account: Id, quiet: bool, cancel: Arc<AtomicBool>) -> Result<(Receiver<JmapMailResult>, usize), String>` (secret, `sync.jmapRequest`, `hand_jmap`; returns pieces and the baseline `waiting_to_go`) used by the first run (with `services.sync_cancel`) and by `fn start_jmap_extra(&mut self, account: Id, quiet: bool) -> bool` (own cancel; no dialog: no secret → false). Split `poll_jmap`'s per-piece work into `fn take_in_jmap(&mut self, account: Id, piece: JmapMailResult, run: &mut RunState) -> bool` (returns "last") and its end into `fn end_jmap_run(&mut self, account: Id, run: RunState, called_off: bool, quiet: bool)`.
- Modify: `ews_push_lane.rs`: `pub(crate) struct RunState { refused: bool, made: usize, whole: bool, totals: SyncTotals, password: Option<String>, problems: Vec<String>, pieces_taken: usize }` (fields used by the kinds that need them; `Default`), held by `ExtraRun`; `ExtraKind::Jmap { pieces }`; `poll_extra` dispatches per kind.
- Test: `parallel_runs_tests.rs`.

**Interfaces:**
- Consumes: Task 2's `start_extra`, `ExtraKind`.
- Produces: `RunState`, `ExtraKind::Jmap`, `start_jmap_extra`.

- [ ] **Step 1: Tests** `two_jmap_accounts_are_read_together_when_it_is_on` (setting on, 2 JMAP accounts, `ui.sync`: both jobs handed before either ends; each job's `cancel` is a different `Arc` and neither is `services.sync_cancel`), `cancelling_one_run_does_not_cancel_the_others` (first run ends normally after the extra was called off: extra's flag set, first's not), `a_refused_secret_in_a_run_beside_the_first_is_forgotten_for_that_account_only`, `a_mailbox_that_takes_the_place_of_the_open_one_throws_away_a_jmap_extras_pieces`.
- [ ] **Step 2: Implement.**
- [ ] **Step 3:** `cargo fmt --all -- --check`.
- [ ] **Step 4: Commit** `Parallel sync: JMAP accounts together`.

### Task 4: IMAP runs beside the first

**Files:**
- Modify: `crates/ui-egui/src/lib.rs` `Services`: `pub sync_beside: Option<Box<dyn Fn(SyncRequest, Arc<AtomicBool>) -> Receiver<SyncResult>>>` (an IMAP run with its own cancel flag; `None` → IMAP accounts never go beside others).
- Modify: `apps/mailcraft/src/main.rs`: factor the `sync` closure's body into `fn run_imap(request, cancel, wake) -> Receiver<SyncResult>`; `sync` calls it with the shared flag (resetting it as today), `sync_beside` with the given flag (not reset by others).
- Modify: `lib.rs`: split `start_sync`'s IMAP leg after the password/token is known into `fn imap_request(&mut self, account: Id, quiet: bool, p: &Value) -> Result<ImapStart, Value>` where `ImapStart::Ready(SyncRequest)`; the first run records the slots as today. `fn start_imap_extra(&mut self, account: Id, quiet: bool) -> bool`: password or fresh token at hand (no dialog, no sign-in, no Graph send leg), `request.outbox.is_empty()` (a run with mail to send waits its turn), hands to `sync_beside`. Split the IMAP part of `poll_sync` into `fn take_in_imap(&mut self, whose: Id, pieces: Vec<SyncResult>, run: &mut RunState) -> bool` and `fn end_imap_run(&mut self, account: Id, run: RunState, called_off: bool, quiet: bool)`; `keep_accepted_password` takes the run's password.
- Modify: `ews_push_lane.rs`: `ExtraKind::Imap { rx }`.
- Test: `parallel_runs_tests.rs`.

**Interfaces:**
- Consumes: `RunState`, `start_extra`.
- Produces: `Services::sync_beside`, `ExtraKind::Imap`, `start_imap_extra`.

- [ ] **Step 1: Tests** `two_imap_accounts_are_read_together_when_it_is_on` (fake `sync` and `sync_beside`, password in `passwords`), `an_imap_account_with_mail_to_send_waits_its_turn`, `an_imap_account_whose_password_isnt_at_hand_waits_its_turn` (no dialog opened by the lane), `a_fourth_account_starts_when_any_run_ends` (3 IMAP + 1 IMAP: end an extra, the fourth is handed).
- [ ] **Step 2: Implement.**
- [ ] **Step 3:** `cargo fmt --all -- --check`.
- [ ] **Step 4: Commit** `Parallel sync: IMAP accounts together`.

### Task 5: Microsoft (Graph) runs beside the first

**Files:**
- Modify: `lib.rs`: split `start_graph_mail` into `fn graph_mail_job(&mut self, account: Id, quiet: bool, cancel: Arc<AtomicBool>) -> Result<GraphMailJob, Value>` (`GraphMailJob { rx: Receiver<GraphResult>, pieces: Receiver<..> }`; a plan that needs a sign-in returns its answer, so the lane refuses) and the first run's recording. `fn start_graph_extra(&mut self, account: Id, quiet: bool) -> bool`: only `AccountKind::Microsoft` accounts that are not shared. Split `poll_graph`'s mail-pieces intake and its mail-run end into functions taking `&mut RunState` (`pieces_taken`, `problems`) so the first run and an extra share them; the IMAP-with-Graph-send, directory and calendar paths stay first-run only.
- Modify: `ews_push_lane.rs`: `ExtraKind::Graph { rx, pieces }`.
- Test: `parallel_runs_tests.rs`.

**Interfaces:**
- Consumes: `RunState`, `start_extra`.
- Produces: `ExtraKind::Graph`, `start_graph_extra`.

- [ ] **Step 1: Tests** `a_graph_and_a_jmap_account_are_read_together`, `stop_calls_off_every_run_of_every_kind` (IMAP first, Graph and JMAP extras; `ui.cancelSync`: all flags set, none put back in line), `progress_rows_of_parallel_runs_end_each_on_its_own`, `the_inbox_pass_comes_before_any_run_beside_the_first`, `a_signed_out_microsoft_account_waits_its_turn`.
- [ ] **Step 2: Implement.**
- [ ] **Step 3:** `cargo fmt --all -- --check`.
- [ ] **Step 4: Commit** `Parallel sync: Microsoft accounts together`.

### Task 6: CI and status

- [ ] **Step 1:** `git fetch`, push `main`, watch CI; fix failures (fmt, clippy, tests) and push again until green.
- [ ] **Step 2:** `plan/STATUS.md`: a line for parallel sync (off by default, `file.options parallelSync`); commit `Parallel sync: status`.
