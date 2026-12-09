// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A shared mailbox in the window (#70): read with its owner's sign-in, its permission asked for
//! by itself when the owner asked for the run, and a mailbox the server won't open left alone by
//! runs that start by themselves. Hosts are fakes; every address is invented.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use mailcraft_engine::Session;
use mailcraft_model::sync::{GraphMailRequest, GraphMailResult, SyncRequest, SyncResult, Tokens};
use mailcraft_model::{FolderKind, Id};
use serde_json::json;

use crate::{GraphRequest, GraphResult, MailApp, Services, SignInRequest};

const OWNER: &str = "noor@example.org";
const SHARED: &str = "support@example.org";

/// Set when anything asked for a mail-protocol run: a shared mailbox is read through Graph alone.
/// Tests run on threads of one process, so each test reads it only through [`no_imap`], which
/// every test here shares: none of them may ever set it.
static IMAP_USED: AtomicBool = AtomicBool::new(false);

fn no_imap() {
    assert!(!IMAP_USED.load(Ordering::Relaxed), "a mail-protocol run was started");
}

type Answers = Arc<Mutex<VecDeque<(GraphResult, Vec<GraphMailResult>)>>>;
/// What each Graph job was asked: the account, the refresh token, the mail request, the Outbox's
/// length and whether the calendar was asked for.
type Jobs = Arc<Mutex<Vec<(Id, String, Option<GraphMailRequest>, usize, bool)>>>;
/// What each sign-in was asked: the account, for Graph, for shared mailboxes, the address.
type SignIns = Arc<Mutex<Vec<(Id, bool, bool, String)>>>;

fn tokens(access: &str, refresh: &str) -> Tokens {
    Tokens { access: access.into(), refresh: refresh.into(), expires_at: mailcraft_time::now() + 3_600, ..Default::default() }
}

/// A window with a Microsoft account signed in this session, and hosts that note what they are
/// asked and answer what `answers` holds, in turn.
fn window() -> (MailApp, Id, Answers, Jobs, SignIns) {
    let session = Session::empty();
    let mut app = MailApp::new(session, Services::default());
    app.autosave = false;
    let owner = app.execute("account.add", json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    app.tokens.insert(owner, tokens("own-access", "ref-1"));
    let (answers, jobs, sign_ins): (Answers, Jobs, SignIns) = Default::default();
    let (to_answer, log) = (answers.clone(), jobs.clone());
    app.services.graph = Some(Box::new(move |req: GraphRequest| {
        // The owner's runs and the shared mailbox's: checked against the owner's sign-in.
        assert_eq!(req.signer.as_ref().map(|a| a.email.as_str()), Some(OWNER));
        log.lock().unwrap().push((req.account.id, req.refresh.clone(), req.mail.clone(), req.outbox.len(), req.directory));
        let (tx, rx) = mpsc::channel();
        let (answer, pieces) = to_answer.lock().unwrap().pop_front().unwrap_or_default();
        if let Some(to) = &req.mail_pieces {
            for mut piece in pieces {
                // (A piece that names no account is for the one asked about.)
                if piece.account == 0 {
                    piece.account = req.account.id;
                }
                to.send(piece).unwrap();
            }
        }
        tx.send(answer).unwrap();
        rx
    }));
    // The desktop host can open mail connections; a shared mailbox never uses them (it has no
    // IMAP leg), which [`no_imap`] checks at the end of every test.
    app.services.sync = Some(Box::new(|req: mailcraft_model::sync::SyncRequest| {
        IMAP_USED.store(true, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        tx.send(mailcraft_model::sync::SyncResult { account: req.account.id, ..Default::default() }).unwrap();
        rx
    }));
    let log = sign_ins.clone();
    app.services.sign_in = Some(Box::new(move |req: SignInRequest| {
        log.lock().unwrap().push((req.account, req.graph, req.sync, req.email.clone()));
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(Tokens { email: OWNER.into(), ..tokens("shared-access", "ref-2") })).unwrap();
        rx
    }));
    (app, owner, answers, jobs, sign_ins)
}

#[test]
fn a_shared_mailbox_is_read_with_its_owners_sign_in_and_its_permission_is_asked_for_once() {
    let (mut app, owner, answers, jobs, sign_ins) = window();
    let shared = app.execute("account.addSharedMailbox", json!({"address": SHARED})).unwrap()["id"].as_u64().unwrap();
    // Its first run: the owner's sign-in doesn't cover shared mailboxes yet.
    answers.lock().unwrap().push_back((GraphResult { account: shared, consent_needed: true, ..Default::default() }, Vec::new()));
    let listing = mailcraft_model::sync::FolderListing {
        folders: vec![mailcraft_model::sync::GraphFolder { id: "in".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }],
        complete: true,
    };
    let piece = GraphMailResult { account: shared, email: SHARED.into(), listing: Some(listing), ..Default::default() };
    answers
        .lock()
        .unwrap()
        .push_back((GraphResult { account: shared, tokens: Some(tokens("shared-access-2", "ref-3")), ..Default::default() }, vec![piece]));

    assert_eq!(app.execute("ui.sync", json!({"account": shared})).unwrap()["shared"], true);
    {
        let jobs = jobs.lock().unwrap();
        let (account, refresh, mail, outbox, directory) = jobs[0].clone();
        assert_eq!((account, refresh.as_str(), outbox, directory), (shared, "ref-1", 0, false), "the owner's refresh token, mail alone");
        let mail = mail.unwrap();
        assert_eq!((mail.account, mail.email.as_str(), mail.shared), (shared, SHARED, true));
    }
    app.poll_graph();
    // The one page for an older sign-in, for the owner, at once: he asked for the mailbox to be read.
    assert_eq!(*sign_ins.lock().unwrap(), [(owner, true, true, OWNER.to_string())]);
    assert!(app.dialog.is_none(), "no question first");
    app.poll_sign_in();
    // Allowed: read at once, and its folders come in under it.
    assert_eq!(jobs.lock().unwrap().len(), 2);
    app.poll_graph();
    assert!(app.session.mailbox.folder_by_server(shared, "in").is_some());
    assert!(app.session.mailbox.folder_by_server(owner, "in").is_none());
    // Its access token is its own, in memory, for fetching; the owner's is as it was.
    assert_eq!(app.graph_tokens.get(&shared).map(|t| t.access.as_str()), Some("shared-access-2"));
    assert_eq!(app.tokens.get(&owner).map(|t| (t.access.as_str(), t.refresh.as_str())), Some(("own-access", "ref-3")));
    assert_eq!(sign_ins.lock().unwrap().len(), 1, "asked once");
    no_imap();
}

/// A run of a shared mailbox's that read its Inbox: the folders, by the account's address. (The
/// account's id is the one the run was for: the window's fake host fills it in.)
fn inbox_read(email: &str) -> GraphMailResult {
    let listing = mailcraft_model::sync::FolderListing {
        folders: vec![mailcraft_model::sync::GraphFolder { id: "in".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }],
        complete: true,
    };
    GraphMailResult { email: email.into(), listing: Some(listing), ..Default::default() }
}

/// Add Shared Mailbox with `address` under `owner`, as the dialog does, the window's hosts
/// answering its first run with `pieces`. The dialog, after.
fn add_in_dialog(app: &mut MailApp, answers: &Answers, owner: Id, address: &str, pieces: Vec<GraphMailResult>) {
    answers.lock().unwrap().push_back((GraphResult::default(), pieces));
    app.execute("ui.dialog", json!({"name": "sharedMailbox", "account": owner})).unwrap();
    if let Some(crate::dialogs::Dialog::SharedMailbox { address: typed, .. }) = app.dialog.as_mut() {
        *typed = address.into();
    }
    press_in_dialog(app, enter());
}

/// The dialog shown alone, then `key` pressed in it: once egui has it on top, the keys are the
/// dialog's, as in the window (#406).
fn press_in_dialog(app: &mut MailApp, key: egui::Event) {
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    for events in [Vec::new(), vec![key]] {
        let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            let ctx = ui.ctx().clone();
            crate::keys::gate_main(app, &ctx);
            crate::dialogs::show(app, &ctx);
        });
        out.textures_delta.clear();
    }
}

fn enter() -> egui::Event {
    egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
}

#[test]
fn add_shared_mailbox_keeps_only_a_mailbox_whose_inbox_could_be_read() {
    use mailcraft_model::sync::SharedRefusal;
    let (mut app, owner, answers, jobs, sign_ins) = window();
    for (why, said) in [
        (SharedRefusal::NoAccess, "You don't have access to support@example.org. If access was just given, try again in an hour."),
        (SharedRefusal::NoMailbox, "There's no mailbox at support@example.org."),
        (SharedRefusal::NotThroughGraph, "can't be reached through Microsoft Graph"),
        (SharedRefusal::IsGroup, "support@example.org is a Microsoft 365 group, not a shared mailbox."),
    ] {
        let refused = GraphMailResult { email: SHARED.into(), refused: Some(why), errors: vec![format!("{}.", why.said())], ..Default::default() };
        add_in_dialog(&mut app, &answers, owner, SHARED, vec![refused]);
        // Being checked: the dialog stays, and says so.
        assert!(matches!(&app.dialog, Some(crate::dialogs::Dialog::SharedMailbox { checking: Some(_), .. })));
        app.poll_graph();
        // Nothing is added, and the dialog says why, in the owner's words.
        assert!(app.session.mailbox.accounts.iter().all(|a| a.email != SHARED), "{why:?}");
        assert!(app.shared_checking.is_empty() && app.shared_refused.is_empty());
        match &app.dialog {
            Some(crate::dialogs::Dialog::SharedMailbox { checking: None, error, .. }) => assert!(error.contains(said), "{error}"),
            _ => panic!("the dialog stays open"),
        }
        app.dialog = None;
    }
    // A run that brings nothing back (offline, say) doesn't keep it either.
    add_in_dialog(&mut app, &answers, owner, SHARED, Vec::new());
    app.poll_graph();
    assert!(app.session.mailbox.accounts.iter().all(|a| a.email != SHARED));
    app.dialog = None;
    // Called off while it is checked: not kept.
    add_in_dialog(&mut app, &answers, owner, SHARED, vec![inbox_read(SHARED)]);
    let escape = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    press_in_dialog(&mut app, escape);
    assert!(app.dialog.is_none() && app.session.mailbox.accounts.iter().all(|a| a.email != SHARED));
    app.poll_graph();
    assert!(app.session.mailbox.accounts.iter().all(|a| a.email != SHARED), "an answer that comes after adds nothing");
    // Read: kept, and the dialog closes.
    add_in_dialog(&mut app, &answers, owner, SHARED, vec![inbox_read(SHARED)]);
    app.poll_graph();
    let kept = app.session.mailbox.accounts.iter().find(|a| a.email == SHARED).map(|a| a.id).unwrap();
    assert!(app.dialog.is_none() && app.shared_checking.is_empty());
    assert!(app.session.mailbox.folder_by_server(kept, "in").is_some());
    assert!(
        jobs.lock().unwrap().iter().all(|(_, _, mail, ..)| mail.as_ref().is_some_and(|m| m.shared && m.messages.is_empty() && m.drafts.is_empty()))
    );
    assert!(sign_ins.lock().unwrap().is_empty());
    no_imap();
}

#[test]
fn add_shared_mailbox_called_off_while_it_waits_starts_nothing() {
    let (mut app, owner, answers, jobs, _) = window();
    // A run that never ends by itself.
    let (_hold, held) = mpsc::channel::<GraphResult>();
    app.graph_rx = Some((owner, true, false, app.session.openings(), held));
    add_in_dialog(&mut app, &answers, owner, SHARED, Vec::new());
    let shared = app.session.mailbox.accounts.iter().find(|a| a.email == SHARED).map(|a| a.id).unwrap();
    app.drop_shared_check(shared);
    app.graph_rx = None;
    app.shared_check_tick();
    assert!(jobs.lock().unwrap().is_empty() && app.session.mailbox.account(shared).is_none());
    no_imap();
}

#[test]
fn a_shared_mailbox_microsoft_wont_open_shows_no_access_and_keeps_its_mail() {
    let (mut app, _, answers, _, _) = window();
    let shared = app.execute("account.addSharedMailbox", json!({"address": SHARED})).unwrap()["id"].as_u64().unwrap();
    answers.lock().unwrap().push_back((GraphResult::default(), vec![inbox_read(SHARED)]));
    app.execute("ui.sync", json!({"account": shared})).unwrap();
    app.poll_graph();
    let inbox = app.session.mailbox.folder_by_server(shared, "in").unwrap();
    let mut kept = mailcraft_model::Message { folder: inbox, subject: "Kept".into(), ..Default::default() };
    kept.account = shared;
    let id = app.session.mailbox.add_message(kept).unwrap();
    // A change made in it here, which waits.
    app.execute("folder.new", json!({"parent": inbox, "name": "Ours"})).unwrap();
    // Access is taken away.
    let refused = GraphMailResult {
        email: SHARED.into(),
        refused: Some(mailcraft_model::sync::SharedRefusal::NoAccess),
        errors: vec!["Microsoft won't open this shared mailbox for you: you need Full Access to it.".into()],
        ..Default::default()
    };
    answers.lock().unwrap().push_back((GraphResult::default(), vec![refused]));
    app.execute("ui.sync", json!({"account": shared})).unwrap();
    app.poll_graph();
    assert!(app.session.mailbox.account(shared).is_some() && app.session.mailbox.message(id).is_some(), "never removed by itself");
    assert!(app.shared_refused.contains_key(&shared));
    assert!(app.sync_problem_lines().iter().any(|l| l.contains("wait on this computer")), "{:?}", app.sync_problem_lines());
    // The folder pane says No access on its heading, in both themes.
    let mut h =
        egui_kittest::Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(1280.0, 800.0)).build_ui_state(
            |ui, app: &mut MailApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
    for theme in [crate::theme::Appearance::Light, crate::theme::Appearance::Dark] {
        h.state_mut().ui.theme = theme;
        h.run_steps(3);
    }
    let a = h.state().session.mailbox.account(shared).cloned().unwrap();
    assert!(crate::nav::heading_name(h.state(), &a).ends_with("No access"));
    no_imap();
}

#[test]
fn removing_a_shared_mailbox_asks_first_and_names_what_waits() {
    let (mut app, _, _, _, _) = window();
    let shared = app.execute("account.addSharedMailbox", json!({"address": SHARED})).unwrap()["id"].as_u64().unwrap();
    let inbox = app.session.mailbox.folder_of_kind(shared, FolderKind::Inbox).unwrap();
    app.execute("folder.new", json!({"parent": inbox, "name": "Ours"})).unwrap();
    let ask = crate::dialogs::confirmation(&app, "account.removeSharedMailbox", &json!({"id": shared})).unwrap();
    assert!(ask.text.contains(SHARED) && ask.text.contains("hasn't reached the server"), "{}", ask.text);
    // Through the window's own run, it is asked and not removed until the yes.
    let _ = app.run("account.removeSharedMailbox", json!({"id": shared}));
    assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::Confirm { .. })) && app.session.mailbox.account(shared).is_some());
}

#[test]
fn a_refused_sign_in_of_the_owner_is_said_and_the_mailbox_being_added_is_not_kept() {
    let (mut app, owner, answers, _, sign_ins) = window();
    answers.lock().unwrap().push_back((GraphResult { sign_in_refused: true, ..Default::default() }, Vec::new()));
    app.execute("ui.dialog", json!({"name": "sharedMailbox", "account": owner})).unwrap();
    if let Some(crate::dialogs::Dialog::SharedMailbox { address, .. }) = app.dialog.as_mut() {
        *address = SHARED.into();
    }
    press_in_dialog(&mut app, enter());
    app.poll_graph();
    assert!(app.session.mailbox.accounts.iter().all(|a| a.email != SHARED));
    assert!(matches!(&app.dialog, Some(crate::dialogs::Dialog::SharedMailbox { error, .. }) if error.contains("sign in again")));
    assert!(sign_ins.lock().unwrap().is_empty(), "nobody is sent to a page from here");
}

/// What each Graph job was asked, as JSON-ish facts: the account, whether it asked for Outlook's
/// Favorites or their permissions, the calendar or the directory, and its mail request.
type Asked = Arc<Mutex<Vec<(Id, bool, bool, bool, bool, Option<GraphMailRequest>)>>>;

/// [`window`] with a shared mailbox whose Inbox was read; the window, the owner, the shared
/// mailbox, and from then on what each Graph job is asked (each answered with nothing).
fn with_shared_inbox() -> (MailApp, Id, Id, Asked) {
    let (mut app, owner, answers, _, _) = window();
    let shared = app.execute("account.addSharedMailbox", json!({"address": SHARED})).unwrap()["id"].as_u64().unwrap();
    answers.lock().unwrap().push_back((GraphResult { account: shared, ..Default::default() }, vec![inbox_read(SHARED)]));
    app.execute("ui.sync", json!({"account": shared})).unwrap();
    app.poll_graph();
    assert!(app.session.mailbox.folder_by_server(shared, "in").is_some());
    let asked: Asked = Default::default();
    let log = asked.clone();
    app.services.graph = Some(Box::new(move |req: GraphRequest| {
        log.lock().unwrap().push((req.account.id, req.favorites, req.favorites_scopes, req.calendar.is_some(), req.directory, req.mail.clone()));
        let (tx, rx) = mpsc::channel();
        tx.send(GraphResult { account: req.account.id, ..Default::default() }).unwrap();
        rx
    }));
    (app, owner, shared, asked)
}

#[test]
fn favourites_searches_and_counts_in_a_shared_mailbox_ask_no_server_for_anything() {
    let (mut app, owner, shared, asked) = with_shared_inbox();
    let theirs = app.session.mailbox.folder_by_server(shared, "in").unwrap();
    app.execute("folder.favorite", json!({"id": theirs, "value": true})).unwrap();
    app.execute("view.search", json!({"query": "figures", "scope": "everywhere"})).unwrap();
    app.execute("folder.list", json!({})).unwrap();
    // Nothing was asked of any server for those.
    assert!(asked.lock().unwrap().is_empty());
    // The shared mailbox's next run is its mail alone, at its own address: no Favorites, no
    // permission for them, no calendar, no directory, and nothing to change.
    app.execute("ui.sync", json!({"account": shared})).unwrap();
    app.poll_graph();
    // The owner's own run is about his mailbox alone.
    app.execute("ui.sync", json!({"account": owner})).unwrap();
    app.poll_graph();
    let asked = asked.lock().unwrap().clone();
    let theirs_run = asked.iter().find(|a| a.0 == shared).expect("the shared mailbox's run");
    assert_eq!((theirs_run.1, theirs_run.2, theirs_run.3, theirs_run.4), (false, false, false, false));
    let mail = theirs_run.5.clone().unwrap();
    assert_eq!((mail.account, mail.email.as_str(), mail.shared), (shared, SHARED, true));
    assert!(mail.changes.is_empty() && mail.messages.is_empty() && mail.drafts.is_empty() && mail.sends.is_empty(), "{mail:?}");
    let own = asked.iter().find(|a| a.0 == owner).expect("the owner's run");
    if let Some(mail) = &own.5 {
        assert!(!mail.shared && mail.account == owner && mail.email == OWNER);
        assert!(!serde_json::to_string(mail).unwrap().contains(SHARED), "nothing of the shared mailbox in the owner's run: {mail:?}");
    }
    no_imap();
}

/// What each sign-in was asked: whether it was the one page for an older sign-in, and for whom.
type SendSignIns = Arc<Mutex<Vec<(bool, Id)>>>;

/// [`window`] with a shared mailbox that has something waiting in its Outbox, and a sign-in that
/// answers `answer`; the shared mailbox, the message, and what sign-ins were asked.
fn sending(answer: Result<Tokens, String>) -> (MailApp, Id, Id, Id, Answers, Jobs, SendSignIns) {
    let (mut app, owner, answers, jobs, _) = window();
    let shared = app.execute("account.addSharedMailbox", json!({"address": SHARED})).unwrap()["id"].as_u64().unwrap();
    app.session.view.folder = app.session.mailbox.folder_of_kind(shared, FolderKind::Inbox).unwrap();
    app.execute("mail.new", json!({"to": "kit@example.net", "subject": "Rota"})).unwrap();
    let id = app.execute("compose.send", json!({})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(app.session.mailbox.message(id).map(|m| (m.account, m.from.email.clone())), Some((shared, SHARED.to_string())));
    let asked: SendSignIns = Default::default();
    let log = asked.clone();
    app.services.sign_in = Some(Box::new(move |req: SignInRequest| {
        log.lock().unwrap().push((req.sync, req.account));
        let (tx, rx) = mpsc::channel();
        tx.send(answer.clone()).unwrap();
        rx
    }));
    (app, owner, shared, id, answers, jobs, asked)
}

/// The Send/Receive of `shared` the owner asked for, answered: sending from shared mailboxes
/// isn't allowed yet.
fn not_allowed_yet(app: &mut MailApp, shared: Id, answers: &Answers, quiet: bool) {
    answers.lock().unwrap().push_back((GraphResult { account: shared, send_consent_needed: true, ..Default::default() }, Vec::new()));
    app.execute("ui.sync", json!({"account": shared, "quiet": quiet})).unwrap();
    app.poll_graph();
}

#[test]
fn the_first_send_from_a_shared_mailbox_asks_the_owner_first_then_microsofts_page() {
    let (mut app, owner, shared, id, answers, jobs, asked) = sending(Ok(Tokens { email: OWNER.into(), ..tokens("send-access", "ref-4") }));
    not_allowed_yet(&mut app, shared, &answers, false);
    // The run took what waits to the host, which found it may not go yet.
    let sends = jobs.lock().unwrap()[0].2.as_ref().map(|m| m.sends.len());
    assert_eq!(sends, Some(1));
    // The window puts the one question for the owner's older sign-in first; nothing is held, and
    // no page has come up.
    let Some(crate::dialogs::Dialog::Confirm { command, params, ask }) = &app.dialog else { panic!("the owner is asked first") };
    assert_eq!((command.as_str(), params["account"].as_u64()), ("ui.allowSync", Some(owner)));
    assert!(ask.text.contains(OWNER) && ask.text.contains("nothing is sent from your own address"), "{}", ask.text);
    assert!(asked.lock().unwrap().is_empty());
    assert!(app.session.mailbox.message(id).is_some_and(|m| m.held.is_empty()));
    // Go ahead (the older id is the same as the one question's): the one page, for the owner.
    app.dialog = None;
    assert_eq!(app.run("ui.allowSharedSend", json!({"account": shared, "confirmed": true})).unwrap()["account"], owner);
    assert_eq!(*asked.lock().unwrap(), [(true, owner)]);
    // Allowed: the shared mailbox runs again at once, asking for a token that covers sending
    // (none is made up from the page's).
    app.poll_sign_in();
    assert!(!app.graph_tokens.contains_key(&shared));
    assert_eq!(jobs.lock().unwrap().len(), 2);
    assert_eq!(jobs.lock().unwrap()[1].2.as_ref().map(|m| m.sends.len()), Some(1));
    assert!(app.session.mailbox.message(id).is_some_and(|m| m.held.is_empty()));
    no_imap();
}

#[test]
fn a_run_that_started_by_itself_never_asks_and_the_mail_waits() {
    let (mut app, _, shared, id, answers, _, asked) = sending(Ok(tokens("send-access", "ref-4")));
    not_allowed_yet(&mut app, shared, &answers, true);
    assert!(app.dialog.is_none() && asked.lock().unwrap().is_empty());
    assert!(app.session.mailbox.message(id).is_some_and(|m| m.held.is_empty()), "it waits, not held");
    assert!(app.session.sync_status.contains("needs your permission"), "{}", app.session.sync_status);
    // Not meant without a yes, nor for an account that isn't there.
    assert!(app.run("ui.allowSharedSend", json!({"account": shared})).is_err());
    assert!(app.run("ui.allowSharedSend", json!({"account": 9_999, "confirmed": true})).is_err());
    assert!(app.run("ui.allowSharedSend", json!({"confirmed": true})).is_err());
    no_imap();
}

/// Runs that start by themselves come only every few minutes here: what is left is the window's
/// look for something that waits to go out.
fn by_itself_only_to_push(app: &mut MailApp) {
    app.session.prefs.sync_minutes = 0;
    app.session.driver.set_auto_sync(true);
}

/// A Graph host that holds on to every run until the test ends it: what it was asked for, and
/// each run's pipes, by account.
type HeldRun = (mpsc::SyncSender<GraphMailResult>, mpsc::Sender<GraphResult>);
type Held = Arc<Mutex<Vec<(Id, HeldRun)>>>;

fn holding_graph(app: &mut MailApp) -> (Held, Arc<Mutex<Vec<Id>>>) {
    let running: Held = Default::default();
    let asked: Arc<Mutex<Vec<Id>>> = Default::default();
    let (keep, log) = (running.clone(), asked.clone());
    app.services.graph = Some(Box::new(move |req: GraphRequest| {
        log.lock().unwrap().push(req.account.id);
        let (tx, rx) = mpsc::channel();
        keep.lock().unwrap().push((req.account.id, (req.mail_pieces.clone().unwrap(), tx)));
        rx
    }));
    (running, asked)
}

/// A look of the window's, as each frame has it, with the few seconds between looks gone by.
fn look(app: &mut MailApp) {
    app.session.driver.round.last_auto = crate::now_ms();
    app.session.driver.round.push_checked = 0.0;
    app.poll_graph();
    app.auto_sync();
}

/// What the owner does while a long Graph run is still bringing mail down doesn't wait for the
/// run to end (#274): the run is called off at its next safe place, and goes on at once after,
/// as it was asked for, with the change to tell first. Its own mailbox's and a shared one's.
#[test]
fn a_change_made_during_a_long_graph_download_goes_out_without_waiting_for_it() {
    for (address, quiet) in [(OWNER, false), (SHARED, true)] {
        let (mut app, owner, _, _, _) = window();
        by_itself_only_to_push(&mut app);
        let (running, asked) = holding_graph(&mut app);
        let whose = if address == OWNER {
            owner
        } else {
            app.execute("account.addSharedMailbox", json!({"address": SHARED})).unwrap()["id"].as_u64().unwrap()
        };
        app.execute("ui.sync", json!({"account": whose, "quiet": quiet})).unwrap();
        // Its folders are in, which tells the server what there was to tell; mail comes down.
        let pieces = running.lock().unwrap()[0].1.0.clone();
        pieces.send(GraphMailResult { account: whose, partial: true, ..inbox_read(address) }).unwrap();
        drop(pieces);
        look(&mut app);
        assert!(app.syncing() && !app.services.sync_cancel.load(Ordering::Relaxed), "nothing waits: the run goes on");
        // The owner makes a folder: at the next look the run is called off.
        let inbox = app.session.mailbox.folder_by_server(whose, "in").unwrap();
        app.execute("folder.new", json!({"parent": inbox, "name": "Ours"})).unwrap();
        look(&mut app);
        assert!(app.services.sync_cancel.load(Ordering::Relaxed), "{address}: called off");
        assert!(app.syncing(), "until the host says it stopped");
        look(&mut app);
        assert_eq!(asked.lock().unwrap().len(), 1, "one run at a time");
        // The host stops; the run goes on at once, as it was asked for.
        let (_, (pieces, answer)) = running.lock().unwrap().remove(0);
        drop(pieces);
        answer.send(GraphResult { account: whose, ..Default::default() }).unwrap();
        app.poll_graph();
        app.poll_graph();
        assert!(app.graph_rx.is_none());
        assert_eq!(app.session.driver.round.queue.front(), Some(&(whose, quiet)), "{address}: put back as it was");
        app.auto_sync();
        assert_eq!(*asked.lock().unwrap(), [whose, whose], "{address}: the next run starts at once");
        assert!(!app.services.sync_cancel.load(Ordering::Relaxed));
        // A run the owner stops is not started again behind their back.
        app.execute("folder.new", json!({"parent": inbox, "name": "Ours too"})).unwrap();
        let pieces = running.lock().unwrap()[0].1.0.clone();
        pieces.send(GraphMailResult { account: whose, partial: true, ..inbox_read(address) }).unwrap();
        drop(pieces);
        look(&mut app);
        // (Called off for the change first, then stopped by the owner.)
        app.execute("folder.new", json!({"parent": inbox, "name": "And another"})).unwrap();
        look(&mut app);
        assert!(app.services.sync_cancel.load(Ordering::Relaxed));
        app.execute("ui.cancelSync", json!({})).unwrap();
        let (_, (pieces, answer)) = running.lock().unwrap().remove(0);
        drop(pieces);
        answer.send(GraphResult { account: whose, ..Default::default() }).unwrap();
        look(&mut app);
        look(&mut app);
        assert!(app.session.driver.round.queue.is_empty() && app.graph_rx.is_none(), "{address}: stopped is stopped");
    }
    no_imap();
}

/// Folder › New › Add Shared Mailbox runs the command without an address, which opens its
/// dialog, as the Calendar's Open Shared Calendar does; with an address it is run as it is.
#[test]
fn add_shared_mailbox_without_an_address_opens_its_dialog() {
    assert_eq!(crate::dialogs::input_dialog("account.addSharedMailbox", &json!({})), Some("sharedMailbox"));
    assert_eq!(crate::dialogs::input_dialog("account.addSharedMailbox", &json!({"address": null})), Some("sharedMailbox"));
    assert_eq!(crate::dialogs::input_dialog("account.addSharedMailbox", &json!({"address": SHARED})), None);
    let (app, _, _, _, _) = window();
    let tab = crate::ribbon::describe_tab(&app, "Folder");
    let new = tab.groups.iter().find(|g| g.title == "New").unwrap();
    let item = new.items.iter().find(|i| i.command.as_ref().is_some_and(|(c, _)| *c == "account.addSharedMailbox")).unwrap();
    assert_eq!((item.label, item.command.as_ref().map(|(_, p)| p.clone())), ("Add Shared\nMailbox", Some(json!({}))));
    assert!(crate::ribbon::usable(&app, &egui::Context::default(), item));
}

/// The ribbon's button opens the dialog under the account of the folder in view, when that one
/// can open a shared mailbox.
#[test]
fn the_ribbon_opens_the_dialog_under_the_account_in_view() {
    let (mut app, owner, _, _, _) = window();
    let second = app.execute("account.add", json!({"email": "lena@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    for (account, expected) in [(second, second), (owner, owner)] {
        let inbox = app.session.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
        app.execute("folder.select", json!({"id": inbox})).unwrap();
        app.dialog = None;
        let _ = app.run("account.addSharedMailbox", json!({}));
        assert!(
            matches!(&app.dialog, Some(crate::dialogs::Dialog::SharedMailbox { account, .. }) if *account == expected),
            "under {expected}: {:?}",
            app.dialog.as_ref().map(|_| "another dialog")
        );
    }
    // A folder of an account that can't have one (a local one): the first that can.
    let local = app.execute("account.add", json!({"email": "ada@example.org"})).unwrap()["id"].as_u64().unwrap();
    let inbox = app.session.mailbox.folder_of_kind(local, FolderKind::Inbox).unwrap();
    app.execute("folder.select", json!({"id": inbox})).unwrap();
    app.dialog = None;
    let _ = app.run("account.addSharedMailbox", json!({}));
    assert!(matches!(&app.dialog, Some(crate::dialogs::Dialog::SharedMailbox { account, .. }) if *account == owner));
    no_imap();
}

/// With a shared mailbox's folder in view, the ribbon's button opens the dialog under the
/// account it is opened through.
#[test]
fn the_ribbon_opens_it_under_the_owner_when_a_shared_mailbox_is_in_view() {
    let (mut app, _, _, _, _) = window();
    let second = app.execute("account.add", json!({"email": "lena@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let shared = app.execute("account.addSharedMailbox", json!({"account": second, "address": SHARED})).unwrap()["id"].as_u64().unwrap();
    let inbox = app.session.mailbox.folder_of_kind(shared, FolderKind::Inbox).unwrap();
    app.execute("folder.select", json!({"id": inbox})).unwrap();
    app.dialog = None;
    let _ = app.run("account.addSharedMailbox", json!({}));
    assert!(matches!(&app.dialog, Some(crate::dialogs::Dialog::SharedMailbox { account, .. }) if *account == second));
    no_imap();
}

/// For a mailbox whose only Microsoft account is a personal one, the button is greyed and its
/// click opens nothing: the command's own rule says no, as the window's does.
#[test]
fn the_ribbon_button_is_greyed_for_an_outlook_com_only_mailbox() {
    let mut app = MailApp::new(Session::empty(), Services::default());
    app.autosave = false;
    app.execute("account.add", json!({"email": "ada@example.org"})).unwrap();
    app.execute("account.add", json!({"email": "ada@outlook.com", "kind": "microsoft", "auth": "oauth2"})).unwrap();
    let tab = crate::ribbon::describe_tab(&app, "Folder");
    let item = tab.items().find(|i| i.command.as_ref().is_some_and(|(c, _)| *c == "account.addSharedMailbox")).unwrap();
    assert!(!crate::ribbon::usable(&app, &egui::Context::default(), item), "greyed");
    assert!(!app.enabled("account.addSharedMailbox"));
    let _ = app.run("account.addSharedMailbox", json!({}));
    assert!(!matches!(app.dialog, Some(crate::dialogs::Dialog::SharedMailbox { .. })), "no dialog");
    assert!(app.session.mailbox.accounts.iter().all(|a| !a.is_shared()));
}
