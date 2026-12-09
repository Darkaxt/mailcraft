// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a review found: a full event queue, the waiters of a queue, shutdown with calls queued,
//! and list ids that are told whole.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::task::{Context, Poll, Wake, Waker};

use mailcraft_engine::Session;

use crate::fake_tests::{FakePlatform, block_on, now, sample_core};
use crate::queue::{MOST_QUEUED, Queue};
use crate::{CoreError, Event};

struct Count(AtomicUsize);

impl Wake for Count {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn progress(done: u64) -> Event {
    Event::SyncProgress { account: 1, phase: "fetch".into(), done, total: 0 }
}

#[test]
fn a_flood_of_progress_keeps_the_question_and_the_revision() {
    let core = sample_core();
    let sink = core.sink();
    sink.push(Event::RevChanged { rev: 7 });
    sink.push(Event::PermissionQuestion { account: 1, permission: crate::Permission::Tasks });
    for n in 0..(MOST_QUEUED as u64 * 2) {
        sink.push(progress(n));
    }
    assert_eq!(sink.queue.len(), MOST_QUEUED);
    assert!(matches!(block_on(core.next_event()), Some(Event::RevChanged { rev: 7 })));
    assert!(matches!(block_on(core.next_event()), Some(Event::PermissionQuestion { account: 1, .. })));
}

#[test]
fn every_waiting_future_is_woken_when_the_queue_closes() {
    let queue = Queue::<Event>::new();
    let counts: Vec<Arc<Count>> = (0..40).map(|_| Arc::new(Count(AtomicUsize::new(0)))).collect();
    let mut futures: Vec<_> = counts.iter().map(|_| Box::pin(queue.next())).collect();
    for (f, c) in futures.iter_mut().zip(&counts) {
        let waker = Waker::from(c.clone());
        assert!(matches!(f.as_mut().poll(&mut Context::from_waker(&waker)), Poll::Pending));
    }
    queue.close();
    assert!(counts.iter().all(|c| c.0.load(Ordering::SeqCst) == 1));
    for (f, c) in futures.iter_mut().zip(&counts) {
        let waker = Waker::from(c.clone());
        assert_eq!(f.as_mut().poll(&mut Context::from_waker(&waker)), Poll::Ready(None));
    }
}

#[test]
fn shutdown_cancels_a_call_that_waits_behind_a_running_one() {
    let core = sample_core();
    let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
    let (started_tx, started) = std::sync::mpsc::channel::<()>();
    let holder = core.clone();
    let hold = std::thread::spawn(move || {
        let _ = block_on(holder.call(move |_| {
            let _ = started_tx.send(());
            let _ = gate_rx.recv();
            Ok(())
        }));
    });
    started.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    let ran = Arc::new(AtomicBool::new(false));
    let flag = ran.clone();
    let mut queued = Box::pin(core.call(move |_| {
        flag.store(true, Ordering::SeqCst);
        Ok(())
    }));
    assert!(matches!(queued.as_mut().poll(&mut Context::from_waker(Waker::noop())), Poll::Pending));
    core.shutdown();
    gate_tx.send(()).unwrap();
    hold.join().unwrap();
    assert_eq!(block_on(queued), Err(CoreError::Cancelled));
    assert!(!ran.load(Ordering::SeqCst));
}

#[test]
fn the_device_budget_caps_what_the_session_keeps() {
    let core = crate::Core::start(FakePlatform::with_budget(1 << 20), Session::empty).unwrap();
    assert_eq!(mailcraft_engine::store::body_budget(), 1 << 20);
    assert_eq!(core.memory_budget(), 1 << 20);
}

/// Hold the session thread inside a job until the returned sender is used.
fn hold_session(core: &Arc<crate::Core>) -> (std::sync::mpsc::Sender<()>, std::thread::JoinHandle<()>) {
    let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
    let (started_tx, started) = std::sync::mpsc::channel::<()>();
    let c = core.clone();
    let hold = std::thread::spawn(move || {
        let _ = block_on(c.call(move |_| {
            let _ = started_tx.send(());
            let _ = gate_rx.recv();
            Ok(())
        }));
    });
    started.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    (gate_tx, hold)
}

type Waiting<'a> = Vec<std::pin::Pin<Box<dyn Future<Output = Result<(), CoreError>> + 'a>>>;

#[test]
fn a_call_past_the_waiting_bound_is_refused_not_waited_for() {
    let core = sample_core();
    let (gate, hold) = hold_session(&core);
    let mut waiting: Waiting<'_> = Vec::new();
    let mut refused = false;
    for _ in 0..(crate::core::MAX_WAITING_JOBS + 2) {
        let mut future = Box::pin(core.call(|_| Ok(())));
        match future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Pending => waiting.push(future),
            Poll::Ready(r) => {
                assert!(matches!(r, Err(CoreError::Failed { .. })));
                refused = true;
                break;
            }
        }
    }
    assert!(refused);
    assert_eq!(waiting.len(), crate::core::MAX_WAITING_JOBS);
    drop(waiting);
    gate.send(()).unwrap();
    hold.join().unwrap();
    wait_until_accepted(&core);
}

/// Cancelled jobs keep their queue slots until the session thread receives them: a call is
/// retried, to a deadline, until the queue has drained.
fn wait_until_accepted(core: &crate::Core) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while block_on(core.folders(0)).is_err() {
        assert!(std::time::Instant::now() < deadline, "the session queue did not drain");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn parameters_waiting_past_the_byte_bound_are_refused() {
    let core = sample_core();
    let (gate, hold) = hold_session(&core);
    let big = format!("{{\"k\":\"{}\"}}", "x".repeat(7 * 1024 * 1024));
    let mut waiting: Vec<std::pin::Pin<Box<dyn Future<Output = Result<String, CoreError>> + '_>>> = Vec::new();
    let mut refused = false;
    for _ in 0..8 {
        let mut future = Box::pin(core.execute("view.today".into(), big.clone()));
        match future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Pending => waiting.push(future),
            Poll::Ready(r) => {
                assert!(matches!(r, Err(CoreError::Failed { .. })));
                refused = true;
                break;
            }
        }
    }
    assert!(refused);
    assert!(!waiting.is_empty());
    drop(waiting);
    gate.send(()).unwrap();
    hold.join().unwrap();
    // What was refused and what was dropped gave their share back.
    assert!(exec_today(&core));
}

fn exec_today(core: &crate::Core) -> bool {
    block_on(core.execute("view.today".into(), String::new())).is_ok()
}
