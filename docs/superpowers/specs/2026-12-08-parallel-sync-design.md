# Parallel Send/Receive for IMAP, Microsoft and JMAP accounts

Owner request, 2026-12-08: "Any reason why email syncing cannot be done in parallel?" — then "don't ask, do it". Decisions below are the implementer's calls (marked), made under that go-ahead.

## Intent

A Send/Receive round reads one account at a time, so the last account's new mail waits for every account before it. Exchange (EWS) accounts already run up to three together (`crates/ui-egui/src/ews_push_lane.rs`). Extend that to IMAP, Microsoft (Graph mail) and JMAP accounts, so a round with several accounts finishes in roughly the time of its slowest account.

## Goals

- With the setting on, up to three accounts' whole runs go together: the first run as today, plus up to two beside it, of any kind (IMAP, Graph, JMAP, EWS), in round order.
- With the setting off (the default), behaviour is exactly today's.
- Everything the single run guarantees holds per run: one account is never in two runs (a shared mailbox counts as its owner's account); a run is called off when the owner changes something that waits to go, and is made again after; Stop and Cancel reach every run; a mailbox that takes the place of the open one throws away what any run still brings; Send/Receive Progress shows and ends each account's row on its own.

## Non-goals

- No change to the headless host (`crates/host/src/sync.rs`) or the mobile front end: they stay one at a time. The setting's help text says it is for this window.
- No push-only lane for non-EWS kinds (the EWS one stays as it is).
- No owner-adjustable cap.

## Anti-goals

- Losing or misapplying a piece of a run because two runs shared a slot (channel, cancel flag, password, totals).
- Cancelling one run un-cancelling or cancelling another.
- A run starting beside others that then needs a dialog (password, sign-in, certificate question).

## Constraints

- Feature off by default (fork rule: features default OFF).
- Only one run may wait for its sends to be marked at a time (the single `send_gate`); a run beside others that has sends waits for the gate to be free before it starts.
- The Inbox pass at the start of a round stays strictly sequential; runs beside the first start only once it is done.
- An account whose calendar job is at work is not started beside others (`calendar_job_for`).
- Only accounts whose secret or token is at hand and that may run without asking (`can_sync_quietly` when nobody asked) start beside others.
- Results are applied on the window's thread, as now; per-run state lives with the run.

## Approaches

1. **Generalize the EWS lane (chosen).** The first run keeps its slots (`sync_rx`, `graph_rx`, `sync_run`); runs beside it live in `MailApp::extra_runs: Vec<ExtraRun>` (today's `ews_extra`), with a per-kind receiver and per-run cancel, opening, baseline, called-off, stopped, password, totals and problems. Off means the lane never takes a whole run of a non-EWS kind, so today's paths are untouched.
2. Replace the first-run slots with a pool of N equal runs. Cleaner end state, but rewrites every start/poll/finish path of all four kinds at once; large risk to the default (off) behaviour.
3. Run the round's accounts on host threads and merge results in a worker. Breaks the "apply on the window's thread" rule the whole engine relies on.

Approach 1 keeps the default byte-for-byte and reuses the tested EWS rules.

## Design

- **Setting:** `Prefs.parallel_sync: bool` (default false, saved with the mailbox like `sync_minutes`), set and read through `file.options` as `parallelSync`; a checkbox "Send and receive several accounts at once" beside the Send/Receive interval in the backstage options. `file.options` already has its agent access entry.
- **Lane:** `ExtraRun` gains `kind: ExtraKind { Ews, Imap, Jmap, Graph }` with that kind's receiver(s) and per-run state. Each kind's starter is split into "build the request and hand it to the host" and "record it as the first run"; the lane uses the first half with its own cancel flag (never `services.sync_cancel`).
- **When the lane starts a whole run:** a run is under way (any kind), `inbox_queue` is empty, the setting is on (or the front account and the first run are both EWS, as today), fewer than 2 whole runs are beside the first, and the round's front account passes: not in a run (shared mailbox = owner), no calendar job, secret/token at hand, may run quietly if nobody asked, send gate free when it has sends.
- **Polling and finishing:** each extra is polled every frame with the same apply functions as the first run (`apply_sync_parts`, `apply_jmap_mail`, `apply_graph_mail`, `apply_ews_mail`), with its own totals/problems; its end does what the first run's end does (problems logged, password remembered or refused, `note_pushed`, put back first in line when called off).
- **Counting:** `syncing`, `stoppable`, `run_under_way`, `ui.cancelSync`'s availability and `settle_progress` count runs beside the first of every kind.
- **Cross-account moves (implementer's call):** no special sequential fallback. Moves between accounts are already pending records per account that each account's own run settles, and the EWS lane already runs accounts together on the same model; applies stay serialized on the window's thread.
- **Rollout order inside the plan:** setting, then IMAP and JMAP extras, then Graph extras (its piece state is the largest).

## Left to the builder

Exact factoring of the starters and of `poll_graph`'s tail; names of private helpers; test fakes (reuse those of `ews_push_lane_tests.rs`, `jmap_mail_tests.rs`, `send_receive_tests.rs`).
