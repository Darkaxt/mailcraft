// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The opening screen and opening a mailbox in the background (#519).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

use egui_kittest::kittest::Queryable as _;
use mailcraft_engine::Session;
use mailcraft_engine::io::OpenProgress;
use mailcraft_model::{Address, Mailbox, Message};
use serde_json::{Value, json};

use super::*;
use crate::{ControlRequest, MailApp, Services};

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;

/// A folder of its own under the system's temporary one, removed when the test is over.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("mailcraft-opening-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A mailbox of `n` made-up messages in its Inbox.
fn mailbox(n: usize) -> Mailbox {
    let mut mb = Mailbox::with_local_account("Avery Quinn", "avery@example.org");
    let inbox = mb.inbox().unwrap();
    for i in 0..n {
        let m = Message {
            folder: inbox,
            subject: format!("Note {i}"),
            from: Address::new("Blake Rivera", "blake@example.org"),
            date: NOW - i as i64 * 60,
            ..Default::default()
        };
        mb.add_message(m).unwrap();
    }
    mb
}

/// What the host's [`Build`] was handed, when it was.
type Built = Rc<RefCell<Option<(usize, Option<PathBuf>, bool)>>>;

/// A window waiting for its mailbox, the sender the mailbox arrives through, what the window was
/// built from once it did, and the control channel's sender.
fn waiting() -> (MailApp, Sender<Arrival>, Arc<OpenProgress>, Built, Sender<ControlRequest>) {
    let (tx, rx) = channel();
    let progress = Arc::new(OpenProgress::default());
    let built: Built = Default::default();
    let seen = built.clone();
    let build: Build = Box::new(move |arrival: Arrival| {
        *seen.borrow_mut() = Some((arrival.mailbox.messages.len(), arrival.path.clone(), arrival.damaged));
        let mut session = Session::at(arrival.mailbox, NOW, 0);
        session.path = arrival.path;
        let mut app = MailApp::new(session, Services::default());
        app.autosave = false;
        if arrival.damaged {
            app.status(crate::damaged_mailbox_notice());
        }
        app
    });
    let (control_tx, control_rx) = channel();
    let app = MailApp::opening(Opening::new(rx, progress.clone(), build), None, None).with_control(control_rx);
    (app, tx, progress, built, control_tx)
}

fn harness(app: MailApp) -> egui_kittest::Harness<'static, MailApp> {
    let mut harness =
        egui_kittest::Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(1000.0, 700.0)).build_ui_state(
            |ui, app: &mut MailApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
    harness.run_steps(3);
    harness
}

fn ask(control: &Sender<ControlRequest>, method: &str, params: Value) -> std::sync::mpsc::Receiver<Value> {
    let (req, reply) = ControlRequest::new(method, params);
    control.send(req).unwrap();
    reply
}

#[test]
fn while_opening_every_command_and_control_request_is_refused_but_the_status() {
    let (app, _tx, progress, _built, control) = waiting();
    progress.set_total(2_000_000);
    progress.add_read(500_000);
    let mut h = harness(app);
    let app = h.state_mut();
    assert!(app.is_opening());
    for id in ["mail.new", "file.save", "ui.sync", "sync.request", "app.quit"] {
        assert_eq!(app.run(id, json!({})).unwrap_err(), STILL_OPENING, "{id}");
        assert_eq!(app.execute(id, json!({})).unwrap_err(), STILL_OPENING, "{id}");
        assert!(!app.enabled(id), "{id}");
    }
    let executed = ask(&control, "engine.execute", json!({"command": "mail.new", "params": {}}));
    let inspected = ask(&control, "ui.inspect", json!({}));
    let quit = ask(&control, "app.quit", json!({}));
    let status = ask(&control, "app.status", json!({}));
    h.run_steps(2);
    for reply in [executed, inspected, quit] {
        let v = reply.try_recv().unwrap();
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"], STILL_OPENING);
    }
    let v = status.try_recv().unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["result"], json!({"mailbox": "opening", "stage": "reading", "read": 500_000, "total": 2_000_000}));
    assert!(!h.state().quit_requested);
    assert!(h.state().session.compose.is_none());
}

#[test]
fn nothing_starts_while_the_mailbox_opens() {
    let (app, _tx, _progress, _built, _control) = waiting();
    let mut h = harness(app);
    h.run_steps(10);
    let app = h.state();
    assert!(!app.syncing());
    assert!(app.sync_rx.is_none() && app.graph_rx.is_none() && app.signing_in.is_none());
    assert!(app.dialog.is_none(), "no Add Account, no question");
    assert!(app.services.saver.is_none());
}

#[test]
fn closing_while_opening_writes_nothing() {
    let tmp = Temp::new("close");
    let file = tmp.0.join("mailbox.mailcraft");
    mailcraft_engine::store::save(&file, &mailbox(4)).unwrap();
    let before: Vec<(PathBuf, Vec<u8>)> = everything(&tmp.0);
    let (mut app, _tx, _progress, built, _control) = waiting();
    // The stand-in tied to the real file, with a saver and changes of its own: only the window
    // knowing it is still opening keeps them from being written over the mailbox.
    app.session.path = Some(file.clone());
    app.services.saver = Some(Box::new(mailcraft_engine::store::Saver::spawn(|| {}).unwrap()));
    app.autosave = true;
    app.session.dirty = true;
    app.saved_rev = u64::MAX;
    let mut h = harness(app);
    let app = h.state_mut();
    assert!(app.close_requested(), "the window closes at once");
    assert!(app.save_on_exit().is_ok());
    assert!(built.borrow().is_none(), "no window was built");
    assert_eq!(everything(&tmp.0), before, "the mailbox and its folder are as they were, byte for byte");
}

/// Every file under `dir`, with its bytes.
fn everything(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(e.path());
            } else {
                out.push((e.path(), std::fs::read(e.path()).unwrap()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn a_mailbox_that_cant_be_read_says_why_then_starts_empty_and_kept_nowhere() {
    let (app, tx, _progress, built, _control) = waiting();
    let mut h = harness(app);
    tx.send(Arrival::unreadable(Trouble::Unreadable("this mailbox file is damaged (its header)".into()))).unwrap();
    h.run_steps(3);
    assert!(h.state().is_opening(), "the window waits for the owner");
    assert!(h.query_by_label("Your mailbox couldn't be opened").is_some());
    assert!(h.query_by_label("this mailbox file is damaged (its header)").is_some());
    h.get_by_label("Continue").click();
    h.run_steps(3);
    assert!(!h.state().is_opening());
    assert_eq!(*built.borrow(), Some((0, None, false)));
    assert!(h.state().session.path.is_none());
}

#[test]
fn a_damaged_mailbox_says_so_then_carries_on_as_it_always_did() {
    let (app, tx, _progress, built, _control) = waiting();
    let mut h = harness(app);
    let arrival =
        Arrival { damaged: true, trouble: Some(Trouble::Damaged), ..Arrival::opened(mailbox(5), Some(PathBuf::from("/nowhere/mailbox.mailcraft"))) };
    tx.send(arrival).unwrap();
    h.run_steps(3);
    assert!(h.query_by_label("Part of your mailbox is damaged").is_some());
    h.get_by_label("Continue").click();
    h.run_steps(3);
    assert_eq!(*built.borrow(), Some((5, Some(PathBuf::from("/nowhere/mailbox.mailcraft")), true)));
    // Today's notice, in the status bar.
    assert_eq!(h.state().status_msg.as_ref().map(|(m, _)| m.clone()), Some(crate::damaged_mailbox_notice()));
}

// ---- File › Open in the background ----

/// A host that reads mailbox files ahead as the desktop one does, on a thread of its own.
fn reading_host() -> Services {
    Services {
        read_ahead: Some(Box::new(|path: PathBuf, progress: Arc<OpenProgress>| {
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let _ = tx.send(mailcraft_engine::store::open_ahead(&path, &progress));
            });
            rx
        })),
        ..Default::default()
    }
}

/// A host whose reading goes no further than the test lets it: the reads it was asked for, with
/// where to answer.
type Held = Arc<Mutex<Vec<(PathBuf, Arc<OpenProgress>, Sender<Result<(), String>>)>>>;

fn held_host() -> (Services, Held) {
    let held: Held = Default::default();
    let asked = held.clone();
    let services = Services {
        read_ahead: Some(Box::new(move |path: PathBuf, progress: Arc<OpenProgress>| {
            let (tx, rx) = channel();
            asked.lock().unwrap().push((path, progress, tx));
            rx
        })),
        ..Default::default()
    };
    (services, held)
}

fn sample_app(services: Services) -> MailApp {
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), services);
    app.autosave = false;
    app
}

#[test]
fn whatever_replaces_the_mailbox_gives_up_the_one_being_read() {
    let tmp = Temp::new("replaced");
    let other = tmp.0.join("Other.mailcraft");
    mailcraft_engine::store::save(&other, &mailbox(2)).unwrap();
    for (id, params) in [("file.new", json!({})), ("file.open", json!({"path": other.to_string_lossy()}))] {
        let (services, held) = held_host();
        let mut h = harness(sample_app(services));
        h.state_mut().run("file.open", json!({"path": "/somewhere/Archive.mailcraft"})).unwrap();
        // An agent's, run as it is asked.
        h.state_mut().execute(id, params).unwrap();
        assert!(h.state().reading_ahead.is_none(), "{id}");
        let (_, progress, done) = held.lock().unwrap().pop().unwrap();
        assert!(progress.cancelled(), "{id}: the reading stops");
        let path = h.state().session.path.clone();
        let messages = h.state().session.mailbox.messages.len();
        // Done all the same, too late: it doesn't take the place of what replaced the mailbox.
        let _ = done.send(Ok(()));
        h.run_steps(3);
        assert_eq!(h.state().session.path, path, "{id}");
        assert_eq!(h.state().session.mailbox.messages.len(), messages, "{id}");
    }
}

#[test]
fn a_finished_read_takes_the_place_of_the_open_mailbox() {
    let tmp = Temp::new("swap");
    let file = tmp.0.join("Archive.mailcraft");
    mailcraft_engine::store::save(&file, &mailbox(7)).unwrap();
    let mut h = harness(sample_app(reading_host()));
    h.state_mut().run("file.open", json!({"path": file.to_string_lossy()})).unwrap();
    for _ in 0..200 {
        h.run_steps(1);
        if h.state().session.path.as_deref() == Some(file.as_path()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let app = h.state();
    assert_eq!(app.session.path.as_deref(), Some(file.as_path()));
    assert_eq!(app.session.mailbox.messages.len(), 7);
    assert!(app.reading_ahead.is_none());
}

/// A mailbox whose first message keeps its text on disk, and that text with its name.
fn kept_text() -> (Mailbox, mailcraft_model::Id, mailcraft_model::ContentRef, Vec<u8>) {
    let mut mb = mailbox(3);
    let id = *mb.messages.keys().next().unwrap();
    let text = b"The figures for the quarter are in the folder.".to_vec();
    let r = mailcraft_model::ContentRef { sha256: [7; 32], len: text.len() as u64 };
    let m = mb.message_mut(id).unwrap();
    m.body.text.clear();
    m.kept = Some(Box::new(mailcraft_model::KeptBody { text: Some(r), ..Default::default() }));
    (mb, id, r, text)
}

#[test]
fn bodies_read_after_the_window_shows_come_into_their_messages_and_their_rows() {
    let (mb, id, r, text) = kept_text();
    let mut app = MailApp::new(Session::at(mb, NOW, 0), Services::default());
    app.autosave = false;
    let (missing_tx, missing_rx) = channel();
    let (tx, rx) = channel();
    app.check_parts_later(missing_rx, 0, 0, true);
    app.take_bodies_later(rx);
    assert_eq!(app.lifecycle_status()["openingContentPending"], true);
    tx.send(vec![mailcraft_engine::BodyRead { id, text: Some((r, text.clone())), html: None, hidden: None }]).unwrap();
    let mut h = harness(app);
    h.run_steps(2);
    // Not before what is missing is known: a body found missing is never taken in after it.
    assert!(h.state().session.mailbox.message(id).unwrap().body_is_kept());
    assert_eq!(h.state().lifecycle_status()["openingContentPending"], true);
    missing_tx.send(mailcraft_engine::Missing::default()).unwrap();
    drop(tx);
    h.run_steps(2);
    let m = h.state().session.mailbox.message(id).unwrap();
    assert_eq!(m.body.text.as_bytes(), text.as_slice());
    assert!(!m.body_is_kept());
    assert!(mailcraft_engine::list::preview(m, 80).starts_with("The figures for the quarter"));
    assert!(h.state().later.bodies.is_none());
    assert_eq!(h.state().lifecycle_status()["openingContentPending"], false);
}

#[test]
fn what_comes_late_for_a_mailbox_is_dropped_once_another_has_taken_its_place() {
    let (mb, id, r, text) = kept_text();
    let mut app = MailApp::new(Session::at(mb.clone(), NOW, 0), Services::default());
    app.autosave = false;
    let (missing_tx, missing_rx) = channel();
    let (tx, rx) = channel();
    app.check_parts_later(missing_rx, 0, 0, true);
    app.take_bodies_later(rx);
    // File › Open of another mailbox (here, one that names the same content) before the look is over.
    app.session.replace_mailbox(mb, None);
    missing_tx.send(mailcraft_engine::Missing { count: 2, refs: vec![r], ..Default::default() }).unwrap();
    tx.send(vec![mailcraft_engine::BodyRead { id, text: Some((r, text)), html: None, hidden: None }]).unwrap();
    let mut h = harness(app);
    h.run_steps(3);
    assert!(h.state().status_msg.is_none(), "{:?}", h.state().status_msg);
    let m = h.state().session.mailbox.message(id).unwrap();
    assert!(m.body_is_kept() && !m.kept.as_ref().unwrap().failed);
    assert!(h.state().later.parts.is_none() && h.state().later.bodies.is_none());
}

#[test]
fn imap_mail_damaged_only_in_a_body_that_comes_later_is_marked_once_it_has_come() {
    let (mut mb, id, r, _) = kept_text();
    // A message of an IMAP account whose subject and sender are plain and whose text, kept on
    // disk for now, holds U+FFFD where an s with a caron was (#650).
    let text = "Spo\u{FFFD}tovani partner, v znesku 155,81.".as_bytes().to_vec();
    let account = mb.message(id).unwrap().account;
    mb.account_mut(account).unwrap().kind = mailcraft_model::AccountKind::Imap;
    mb.message_mut(id).unwrap().uid = 5;
    // The opening looks first: the body is not in memory yet, so there is nothing to see.
    assert_eq!(mailcraft_engine::cmd::imap_again::mark_unreadable(&mut mb), 0);
    let mut app = MailApp::new(Session::at(mb, NOW, 0), Services::default());
    app.autosave = false;
    let (missing_tx, missing_rx) = channel();
    let (tx, rx) = channel();
    app.check_parts_later(missing_rx, 0, 0, true);
    app.take_bodies_later(rx);
    tx.send(vec![mailcraft_engine::BodyRead { id, text: Some((r, text)), html: None, hidden: None }]).unwrap();
    missing_tx.send(mailcraft_engine::Missing::default()).unwrap();
    drop(tx);
    let mut h = harness(app);
    h.run_steps(3);
    let m = h.state().session.mailbox.message(id).unwrap();
    assert!(m.body.text.contains('\u{FFFD}') && m.refetch && !m.refetched);
}

/// #470: a mailbox file read in the background asks about the message being written once it is
/// read, as it takes this mailbox's place; the answer opens what was read without reading it
/// again, and Cancel leaves the message and the mailbox open.
#[test]
fn a_message_being_written_is_asked_about_when_the_read_mailbox_takes_over() {
    let tmp = Temp::new("swap-compose");
    let file = tmp.0.join("Archive.mailcraft");
    mailcraft_engine::store::save(&file, &mailbox(7)).unwrap();
    for answer in ["cancel", "discard"] {
        let (services, held) = held_host();
        let mut h = harness(sample_app(services));
        let app = h.state_mut();
        assert_eq!(app.run("file.open", json!({"path": file.to_string_lossy()})).unwrap()["pending"], "opening");
        assert!(app.dialog.is_none(), "not asked before the file is read");
        app.execute("mail.new", json!({})).unwrap();
        app.execute("compose.set", json!({"subject": "Mine", "body": "Half"})).unwrap();
        held.lock().unwrap()[0].2.send(Ok(())).unwrap();
        h.run_steps(2);
        let app = h.state_mut();
        let Some(crate::dialogs::Dialog::DiscardDraft { then, params }) = app.dialog.take() else { panic!("{answer}: not asked") };
        assert_eq!(then, "file.open");
        assert_ne!(app.session.path.as_deref(), Some(file.as_path()), "nothing opens before the answer");
        crate::dialogs::leave_message(app, answer, &then, params);
        assert_eq!(held.lock().unwrap().len(), 1, "{answer}: read once");
        assert!(app.reading_ahead.is_none(), "{answer}");
        if answer == "cancel" {
            assert_eq!(app.session.compose.as_ref().map(|c| c.subject.as_str()), Some("Mine"));
            assert_ne!(app.session.path.as_deref(), Some(file.as_path()));
        } else {
            assert!(app.session.compose.is_none());
            assert_eq!(app.session.path.as_deref(), Some(file.as_path()));
            assert_eq!(app.session.mailbox.messages.len(), 7);
        }
    }
}

/// A host whose locks are given as the test says, and the files it was asked to lock.
fn locking_host(give: bool) -> (Services, Arc<Mutex<Vec<PathBuf>>>) {
    let (mut services, _) = held_host();
    let asked: Arc<Mutex<Vec<PathBuf>>> = Default::default();
    let seen = asked.clone();
    services.claim_mailbox = Some(Box::new(move |p: &Path| {
        seen.lock().unwrap().push(p.to_path_buf());
        give
    }));
    (services, asked)
}

/// #517: a mailbox file another MailCraft window has open is neither opened nor written over, by
/// the owner or an agent; the mailbox open stays as it was.
#[test]
fn a_mailbox_another_window_has_open_is_refused_and_the_one_open_stays() {
    let tmp = Temp::new("elsewhere");
    let (mine, theirs) = (tmp.0.join("Mine.mailcraft"), tmp.0.join("Theirs.mailcraft"));
    mailcraft_engine::store::save(&mine, &mailbox(3)).unwrap();
    mailcraft_engine::store::save(&theirs, &mailbox(5)).unwrap();
    let (services, asked) = locking_host(false);
    let mut app = sample_app(services);
    app.session.path = Some(mine.clone());
    let messages = app.session.mailbox.messages.len();
    let other = json!({"path": theirs.to_string_lossy()});
    // Before anything is read or asked.
    assert_eq!(app.run("file.open", other.clone()).unwrap_err(), OPEN_ELSEWHERE);
    assert!(app.reading_ahead.is_none() && app.dialog.is_none());
    assert_eq!(app.status_msg.as_ref().map(|(m, _)| m.as_str()), Some(OPEN_ELSEWHERE));
    assert_eq!(app.execute("file.open", other.clone()).unwrap_err(), OPEN_ELSEWHERE);
    assert_eq!(app.execute("file.saveAs", other.clone()).unwrap_err(), OPEN_ELSEWHERE);
    assert_eq!(app.execute("file.save", other).unwrap_err(), OPEN_ELSEWHERE);
    assert_eq!(app.session.path.as_deref(), Some(mine.as_path()));
    assert_eq!(app.session.mailbox.messages.len(), messages);
    assert_eq!(mailcraft_engine::store::open(&theirs).unwrap().mailbox.messages.len(), 5, "not written over");
    assert_eq!(asked.lock().unwrap().len(), 4);
    // The mailbox open now isn't asked for, however its path is spelt; nor is one with no file.
    let spelt = tmp.0.join(".").join("Mine.mailcraft");
    assert!(app.execute("file.save", json!({"path": spelt.to_string_lossy()})).is_ok());
    assert!(app.execute("file.new", json!({})).is_ok());
    assert_eq!(asked.lock().unwrap().len(), 4);
}

/// What the browser's storage was asked for by a window built after its mailbox couldn't be read:
/// the mailboxes written over it (with the copy downloaded first, if any), the downloads and the
/// autosaves; and what it holds.
struct Kept {
    stored: Option<Vec<u8>>,
    replaced: Vec<(Vec<u8>, Option<Vec<u8>>)>,
    downloaded: Vec<(String, Vec<u8>)>,
    saves: usize,
    dirty: Option<bool>,
    /// How often the window said it put another mailbox in place of its own.
    swaps: Vec<bool>,
}

type Shared = Rc<RefCell<Kept>>;

/// A browser window whose stored mailbox (`{broken`) couldn't be read (`original`; else its
/// storage couldn't be), where it stands with the storage, and what it asked of the storage.
fn stored_unreadable(original: bool) -> (egui_kittest::Harness<'static, MailApp>, Shared, Rc<std::cell::Cell<StoredState>>) {
    let (tx, rx) = channel();
    let kept: Shared = Rc::new(RefCell::new(Kept {
        stored: Some(b"{broken".to_vec()),
        replaced: Vec::new(),
        downloaded: Vec::new(),
        saves: 0,
        dirty: None,
        swaps: Vec::new(),
    }));
    let state = Rc::new(std::cell::Cell::new(if original { StoredState::Held } else { StoredState::Unreadable }));
    let (replaced, downloaded, saved, read, now, at, dirty, there, swapped) =
        (kept.clone(), kept.clone(), kept.clone(), kept.clone(), state.clone(), state.clone(), kept.clone(), kept.clone(), kept.clone());
    let screen = state.clone();
    let build: Build = Box::new(move |arrival: Arrival| {
        let services = Services {
            persist: Some(Box::new(move |bytes: &[u8]| {
                let mut kept = saved.borrow_mut();
                kept.saves += 1;
                kept.stored = Some(bytes.to_vec());
                Ok(())
            })),
            replace_stored: Some(Box::new(move |bytes: &[u8], copy: Option<&[u8]>| {
                if now.get() == StoredState::Kept {
                    return Err("kept".into());
                }
                let mut kept = replaced.borrow_mut();
                // Always compared, as the browser's keeper does: `None` is "nothing stored".
                if kept.stored.as_deref() != copy {
                    return Err("changed".into());
                }
                kept.replaced.push((bytes.to_vec(), copy.map(<[u8]>::to_vec)));
                kept.stored = Some(bytes.to_vec());
                now.set(StoredState::Kept);
                Ok(())
            })),
            stored_text: Some(Box::new(move || Ok(read.borrow().stored.clone()))),
            stored_present: Some(Box::new(move || there.borrow().stored.is_some())),
            stored_state: Some(Box::new(move || at.get())),
            download: Some(Box::new(move |name: &str, bytes: &[u8]| {
                downloaded.borrow_mut().downloaded.push((name.into(), bytes.to_vec()));
                Ok(())
            })),
            on_dirty: Some(Box::new(move |is: bool| dirty.borrow_mut().dirty = Some(is))),
            stored_swapped: Some(Box::new(move |copy: Option<&[u8]>| swapped.borrow_mut().swaps.push(copy.is_some()))),
            ..Services::default()
        };
        let mut app = MailApp::new(Session::at(arrival.mailbox, NOW, 0), services);
        app.autosave = true;
        app
    });
    let trouble = Trouble::StoredUnreadable { why: "not a mailbox".into(), original };
    tx.send(Arrival { trouble: Some(trouble), ..Arrival::opened(mailbox(2), None) }).unwrap();
    let mut h = harness(MailApp::opening(Opening::new(rx, Default::default(), build).with_stored_state(move || screen.get()), None, None));
    h.run_steps(3);
    assert!(h.query_by_label("The mailbox kept in this browser couldn't be opened").is_some());
    assert!(h.query_by_label("not a mailbox").is_some());
    (h, kept, state)
}

fn status(h: &egui_kittest::Harness<'static, MailApp>) -> Option<String> {
    h.state().status_msg.as_ref().map(|(m, _)| m.clone())
}

#[test]
fn a_stored_mailbox_that_cant_be_read_is_left_alone_on_continue_and_nothing_is_saved() {
    let (mut h, kept, _) = stored_unreadable(true);
    h.get_by_label("Continue").click();
    h.run_steps(3);
    assert!(!h.state().is_opening());
    assert!(h.state().enabled("ui.downloadStoredMailbox") && h.state().enabled("ui.replaceStoredMailbox"));
    // The line above the status bar says so for as long as it is.
    assert!(h.query_by_label(&stored_held_text()).is_some());
    // A change: no autosave is even tried, and why is said once; leaving the page asks.
    h.state_mut().session.run("mail.markAllRead", &json!({})).unwrap();
    h.run_steps(5);
    assert_eq!(kept.borrow().saves, 0);
    assert!(kept.borrow().replaced.is_empty(), "nothing written over it");
    assert_eq!(status(&h), Some(stored_held_text()));
    assert_eq!(kept.borrow().dirty, Some(true));
}

#[test]
fn a_stored_mailbox_is_never_replaced_without_its_copy_and_cancelling_keeps_it() {
    let (mut h, kept, _) = stored_unreadable(true);
    h.get_by_label("Start Over and Replace It").click();
    h.run_steps(3);
    // No way past the copy: the question's only way ahead is the download.
    assert!(h.query_by_label("Replace It Without a Copy").is_none());
    assert!(h.query_by_label("Replace It").is_none());
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(kept.borrow().replaced.is_empty());
    // A yes sent without the download (what the question's old second answer did) is refused.
    assert_eq!(h.state_mut().run("ui.replaceStoredMailbox", json!({"confirmed": true})), Err(copy_needed_text()));
    assert!(kept.borrow().replaced.is_empty() && kept.borrow().downloaded.is_empty());
    assert_eq!(kept.borrow().stored.as_deref(), Some(&b"{broken"[..]));
}

#[test]
fn a_replace_asked_about_one_mailbox_never_writes_another_opened_meanwhile() {
    let (mut h, kept, state) = stored_unreadable(true);
    h.get_by_label("Continue").click();
    h.run_steps(3);
    state.set(StoredState::Behind);
    h.state_mut().run("ui.replaceStoredMailbox", json!({})).unwrap();
    h.run_steps(3);
    h.get_by_label("Download a Copy First").click();
    h.run_steps(3);
    // The yes is bound to the mailbox in the window when it was asked.
    let asked = h.state().session.openings();
    let Some(crate::dialogs::Dialog::Confirm { ask, .. }) = &h.state().dialog else { panic!("the second question") };
    assert_eq!(ask.with, json!({"confirmed": true, "opening": asked}));
    // Another mailbox opens in the window (a file read in the background) while it is up: the
    // question goes, and its answer, however late, writes nothing.
    h.state_mut().execute("file.new", json!({})).unwrap();
    state.set(StoredState::Behind);
    h.run_steps(3);
    assert!(h.state().dialog.is_none());
    let r = h.state_mut().execute("ui.replaceStoredMailbox", json!({"confirmed": true, "opening": asked}));
    assert!(r.is_err_and(|e| e.starts_with("Nothing was replaced: another mailbox opened in this window")));
    assert!(kept.borrow().replaced.is_empty(), "nothing written");
    assert_eq!(kept.borrow().stored.as_deref(), Some(&b"{broken"[..]));
    assert!(h.state().stored_copy.is_none(), "the copy went with the refusal");
}

#[test]
fn an_encrypted_mailbox_whose_key_is_not_here_is_asked_about_and_read_again_with_what_is_typed() {
    let (mut app, tx, _progress, built, _control) = waiting();
    let asked: Arc<std::sync::Mutex<Vec<Option<String>>>> = Default::default();
    let seen = asked.clone();
    app.opening = app.opening.take().map(|o| {
        o.with_unlock(Box::new(move |typed| {
            seen.lock().unwrap().push(typed.as_ref().map(|t| t.to_string()));
            let (tx, rx) = channel();
            let right = typed.is_some_and(|t| t.as_str() == "right");
            tx.send(if right {
                Arrival::opened(Mailbox::with_local_account("", ""), Some(PathBuf::from("mailbox.mailcraft")))
            } else {
                Arrival::unreadable(Trouble::Locked("that isn't the key".into()))
            })
            .unwrap();
            rx
        }))
    });
    tx.send(Arrival::unreadable(Trouble::Locked("no key".into()))).unwrap();
    let mut h = harness(app);
    h.get_by_label("Your mailbox is encrypted");
    let typed = |h: &mut egui_kittest::Harness<'static, MailApp>, text: &str| {
        if let Some(o) = h.state_mut().opening.as_mut() {
            *o.typed.0 = text.into();
        }
        h.run_steps(2);
        if text == "right" {
            // Enter in the field does as the button.
            h.get_by_label("Recovery key").focus();
            h.run_steps(2);
            h.key_press(egui::Key::Enter);
        } else {
            h.get_by_label("Open with the Recovery Key").click();
        }
        h.run_steps(4);
    };
    h.get_by_label("Ask the Credential Store Again").click();
    h.run_steps(4);
    typed(&mut h, "wrong");
    assert!(h.state().is_opening() && built.borrow().is_none(), "nothing starts with an empty mailbox by itself");
    typed(&mut h, "right");
    assert!(!h.state().is_opening());
    assert_eq!(*asked.lock().unwrap(), [None, Some("wrong".into()), Some("right".into())]);
    assert_eq!(built.borrow().as_ref().and_then(|(_, path, _)| path.clone()), Some(PathBuf::from("mailbox.mailcraft")));
}

#[test]
fn going_on_without_the_key_keeps_the_empty_mailbox_nowhere() {
    let (mut app, tx, _progress, built, _control) = waiting();
    app.opening = app.opening.take().map(|o| o.with_unlock(Box::new(|_| channel().1)));
    tx.send(Arrival::unreadable(Trouble::Locked("no key".into()))).unwrap();
    let mut h = harness(app);
    h.get_by_label("Continue Without It").click();
    h.run_steps(4);
    assert_eq!(*built.borrow(), Some((0, None, false)));
}

#[cfg(any(unix, windows))]
#[test]
fn an_alias_of_the_mailbox_opened_at_startup_skips_read_ahead_and_claim() {
    let tmp = Temp::new("startup-mailbox-alias");
    let file = tmp.0.join("mailbox.mailcraft");
    mailcraft_engine::store::save(&file, &mailbox(4)).unwrap();
    #[cfg(unix)]
    let alias = {
        let alias = tmp.0.join("recent.mailcraft");
        std::os::unix::fs::symlink(&file, &alias).unwrap();
        alias
    };
    #[cfg(windows)]
    let alias = file.clone();

    let (services, asked) = locking_host(false);
    let mut app = sample_app(services);
    // The path the window has open is another spelling than the one asked for, by a link or by
    // what the system writes in front of a whole path on Windows.
    app.session.path = Some(file.canonicalize().unwrap());
    let params = json!({"path": alias.to_string_lossy()});
    assert!(!reads_ahead(&app, &params), "Recent points to the mailbox already open");
    assert_eq!(claim_refused(&app, "file.open", &params), None);
    assert!(asked.lock().unwrap().is_empty());
}
