// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The window without a window: what `run` does around commands, and frames laid out headlessly in
//! every module, page and dialog (nothing may panic, whatever is on screen).

use mailcraft_engine::{PeopleSort, Session, TaskSort};
use serde_json::{Value, json};

use crate::{MailApp, Services, UiState};

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;

fn app() -> MailApp {
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    app.autosave = false;
    app
}

fn first_message(app: &mut MailApp) -> u64 {
    app.session.rows().first().map(|r| r.id).unwrap()
}

/// Lay out `frames` frames of the whole window at `size`.
fn frames(app: MailApp, size: (f32, f32), frames: usize) -> MailApp {
    let mut harness =
        egui_kittest::Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(size.0, size.1)).build_ui_state(
            |ui, app: &mut MailApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
    for _ in 0..frames {
        harness.step();
    }
    // The harness owns the app; hand back a fresh one carrying the same session for more checks.
    let state = harness.state_mut();
    let session = std::mem::replace(&mut state.session, Session::empty());
    let mut out = MailApp::new(session, Services::default());
    out.ui = state.ui.clone();
    out.autosave = false;
    out
}

#[test]
fn commands_missing_input_open_their_dialog() {
    let mut a = app();
    assert_eq!(a.run("folder.new", json!({})).unwrap()["pending"], "folder");
    assert_eq!(a.dialog.as_ref().map(|d| d.name()), Some("folder"));
    a.dialog = None;
    // With its input, the same command just runs.
    assert!(a.run("folder.new", json!({"name": "Later", "parent": null})).unwrap()["id"].is_u64());
    assert!(a.dialog.is_none());
    assert_eq!(a.run("view.goToDate", json!({})).unwrap()["pending"], "goToDate");
    a.dialog = None;
    // A disabled command doesn't open a dialog for input it couldn't use.
    assert!(a.run("calendar.edit", json!({})).is_err());
    assert!(a.dialog.is_none());
    // Scripts never get dialogs: the command answers for itself.
    assert!(a.execute("folder.new", json!({})).is_err());
    assert!(a.dialog.is_none());
}

#[test]
fn saved_settings_come_back_and_bad_ones_are_tamed() {
    let mut a = app();
    a.execute("ui.theme", json!({"value": "dark"})).unwrap();
    a.execute("view.conversations", json!({"value": true})).unwrap();
    a.execute("view.search", json!({"query": "secret"})).unwrap();
    a.execute("people.arrange", json!({"by": "categories"})).unwrap();
    a.execute("tasks.arrange", json!({"by": "categories"})).unwrap();
    let saved = serde_json::to_string(&a.prefs()).unwrap();
    let fields = serde_json::to_value(a.prefs()).unwrap();
    assert_eq!((&fields["view"]["peopleSort"], &fields["view"]["taskSort"]), (&json!("categories"), &json!("categories")));
    // What was searched for is not written down.
    assert!(!saved.contains("secret"));
    let mut b = app();
    b.apply_prefs(serde_json::from_str(&saved).unwrap());
    assert_eq!(b.ui.theme, crate::theme::Appearance::Dark);
    assert!(b.session.view.conversations);
    // How People and Tasks were arranged carries over too (#327).
    assert_eq!((b.session.view.people_sort, b.session.view.task_sort), (PeopleSort::Categories, TaskSort::Categories));
    // A file from before they were kept starts them on First Name and Due Date.
    let mut older = fields.clone();
    older["view"].as_object_mut().unwrap().retain(|k, _| k != "peopleSort" && k != "taskSort");
    let mut c = app();
    c.apply_prefs(serde_json::from_value(older).unwrap());
    assert_eq!((c.session.view.people_sort, c.session.view.task_sort), (PeopleSort::FirstName, TaskSort::DueDate));
    assert!(c.session.view.conversations);
    // A hand-edited file with nonsense in it still loads.
    let odd: UiState = serde_json::from_value(
        json!({"theme": 7_i32.to_string(), "interfaceSize": "huge", "folderPaneWidth": -5.0, "listWidth": 1e30, "tab": 3, "nonsense": true}),
    )
    .unwrap_or_default();
    b.apply_prefs(odd);
    assert!((150.0..=500.0).contains(&b.ui.folder_pane_width) && (240.0..=900.0).contains(&b.ui.list_width));
    let nan: UiState = UiState { folder_pane_width: f32::NAN, list_width: f32::INFINITY, list_height: f32::NAN, ..Default::default() };
    b.apply_prefs(nan);
    assert_eq!((b.ui.folder_pane_width, b.ui.list_width, b.ui.list_height), (230.0, 380.0, 0.0));
    // A negative height is the share of the window again, as a new install has it (#1372).
    b.apply_prefs(UiState { list_height: -40.0, ..Default::default() });
    assert_eq!(b.ui.list_height, 0.0);
    b.apply_prefs(UiState { list_height: 1e30, ..Default::default() });
    assert_eq!(b.ui.list_height, 4000.0);
    // A height the owner dragged comes back as it was.
    b.apply_prefs(UiState { list_height: 610.0, ..Default::default() });
    assert_eq!(b.ui.list_height, 610.0);
}

#[test]
fn the_control_channel_answers() {
    let (tx, rx) = std::sync::mpsc::channel();
    let a = app().with_control(rx);
    let ask = |method: &str, params: Value| {
        let (req, reply) = crate::ControlRequest::new(method, params);
        tx.send(req).unwrap();
        reply
    };
    let commands = ask("engine.commands", json!({}));
    let done = ask("engine.execute", json!({"command": "mail.markAllRead"}));
    let bad = ask("engine.execute", json!({}));
    let shorthand = ask("view.calendar", json!({}));
    let inspect = ask("ui.inspect", json!({}));
    let _ = frames(a, (1200.0, 800.0), 6);
    let commands = commands.try_recv().unwrap();
    assert!(commands["result"].as_array().unwrap().iter().any(|c| c["id"] == "ui.sync"));
    assert_eq!(done.try_recv().unwrap()["result"]["changed"], 4);
    assert_eq!(bad.try_recv().unwrap()["ok"], false);
    assert_eq!(shorthand.try_recv().unwrap()["result"]["module"], "calendar");
    let inspect = inspect.try_recv().unwrap();
    assert_eq!(inspect["result"]["view"]["module"], "calendar");
}

/// Never-crash, for the interface: every module, File page and dialog lays out, in both themes,
/// in a comfortable window and in one far too small.
#[test]
fn everything_lays_out_without_panicking() {
    let setups: Vec<(&str, Vec<(&str, Value)>)> = vec![
        ("mail", vec![("view.mail", json!({})), ("mail.next", json!({})), ("mail.next", json!({}))]),
        (
            "mail, bottom pane, conversations",
            vec![("view.readingPane", json!({"value": "bottom"})), ("view.conversations", json!({"value": true})), ("mail.next", json!({}))],
        ),
        (
            "mail, no panes, searching",
            vec![
                ("view.readingPane", json!({"value": "off"})),
                ("view.folderPane", json!({"value": false})),
                ("view.search", json!({"query": "has:attachment", "scope": "everywhere"})),
            ],
        ),
        ("html mail", vec![("view.search", json!({"query": "subject:arrivals"})), ("mail.next", json!({}))]),
        ("writing", vec![("mail.next", json!({})), ("mail.replyAll", json!({})), ("compose.attach", json!({"name": "a.txt", "data": "aGk="}))]),
        ("calendar day", vec![("view.day", json!({}))]),
        ("calendar work week", vec![("view.workWeek", json!({}))]),
        ("calendar week", vec![("view.week", json!({})), ("view.next", json!({}))]),
        ("calendar month", vec![("view.month", json!({}))]),
        ("calendar at the end of time", vec![("view.month", json!({})), ("view.goToDate", json!({"date": "9999-12-31"}))]),
        ("calendar at the start of time", vec![("view.week", json!({})), ("view.goToDate", json!({"date": "0001-01-01"}))]),
        ("people", vec![("view.people", json!({}))]),
        ("people, searching", vec![("view.people", json!({})), ("people.search", json!({"query": "zzzz"}))]),
        ("tasks", vec![("view.tasks", json!({})), ("view.taskFilter", json!({"value": "all"}))]),
        ("an empty mailbox", vec![("file.new", json!({})), ("view.calendar", json!({}))]),
        ("empty people and tasks", vec![("file.new", json!({})), ("view.people", json!({}))]),
        ("file: info", vec![("ui.backstage", json!({"value": true, "page": "info"}))]),
        ("file: open", vec![("ui.backstage", json!({"value": true, "page": "open"}))]),
        ("file: options", vec![("ui.backstage", json!({"value": true, "page": "options"}))]),
        ("file: about", vec![("ui.backstage", json!({"value": true, "page": "about"}))]),
    ];
    let dialogs = [
        "commands",
        "folder",
        "goToDate",
        "about",
        "contributors",
        "testers",
        "discardDraft",
        "event",
        "meeting",
        "contact",
        "task",
        "account",
        "categories",
        "rules",
        "folderProperties",
    ];
    for theme in ["light", "dark"] {
        for size in [(1280.0, 800.0), (320.0, 200.0)] {
            for (what, steps) in &setups {
                let mut a = app();
                a.execute("ui.theme", json!({"value": theme})).unwrap();
                for (id, params) in steps {
                    a.execute(id, params.clone()).unwrap_or_else(|e| panic!("{what}: {id}: {e}"));
                }
                let _ = frames(a, size, 4);
            }
            for name in dialogs {
                let mut a = app();
                a.execute("ui.theme", json!({"value": theme})).unwrap();
                a.execute("ui.dialog", json!({"name": name})).unwrap_or_else(|e| panic!("dialog {name}: {e}"));
                let a = frames(a, size, 4);
                drop(a);
            }
            // The edit forms, on something selected in each module.
            for (select, list, key, name) in [
                ("calendar.select", "calendar.list", "events", "editEvent"),
                ("people.select", "people.list", "contacts", "editContact"),
                ("tasks.select", "tasks.list", "tasks", "editTask"),
            ] {
                let mut a = app();
                let id = a.execute(list, json!({"from": "2026-10-01", "to": "2026-10-31", "filter": "all"})).unwrap()[key][0]["id"].clone();
                a.execute(select, json!({"id": id})).unwrap();
                a.execute("ui.dialog", json!({"name": name})).unwrap_or_else(|e| panic!("dialog {name}: {e}"));
                let _ = frames(a, size, 4);
            }
        }
    }
}

/// The whole window in a harness that is kept, for tests that click and look at the result.
fn window(app: MailApp) -> egui_kittest::Harness<'static, MailApp> {
    let mut harness =
        egui_kittest::Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(1280.0, 800.0)).build_ui_state(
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

/// An account that signs in on its provider's page: Send/Receive has the host sign in first and
/// takes the token along (a password is never asked for), reuses it while it is good, renews it
/// after a refusal, and the wait can be given up.
#[test]
fn send_receive_signs_in_first_for_an_account_without_a_password() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};

    use mailcraft_model::sync::{SyncRequest, SyncResult, Tokens};

    type Answer = Result<Tokens, String>;
    // What each Send/Receive was handed (token, password), and each sign-in (address, refresh token).
    let synced: Arc<Mutex<Vec<(String, String)>>> = Default::default();
    let asked: Arc<Mutex<Vec<(String, String)>>> = Default::default();
    let refuse = Arc::new(AtomicBool::new(false));
    // An error the next Send/Receive ends with, once.
    let error: Arc<Mutex<Option<String>>> = Default::default();
    // What the next sign-in answers; `None` leaves the owner in the browser.
    let answer: Arc<Mutex<Option<Answer>>> = Default::default();
    let waiting: Arc<Mutex<Vec<(mpsc::Sender<Answer>, Arc<AtomicBool>)>>> = Default::default();
    let good =
        |access: &str| Ok(Tokens { access: access.into(), refresh: "ref-1".into(), expires_at: mailcraft_time::now() + 3600, ..Default::default() });

    let mut a = app();
    let (synced2, refuse2, error2) = (synced.clone(), refuse.clone(), error.clone());
    a.services.sync = Some(Box::new(move |req: SyncRequest| {
        synced2.lock().unwrap().push((req.access_token.to_string(), req.password.to_string()));
        let refused = refuse2.load(Ordering::Relaxed);
        let mut errors = if refused { vec!["The server refused the sign-in".to_string()] } else { Vec::new() };
        // (The run says a refusal itself, as `mailcraft-net` does: a token let go of part-way too.)
        let ended = error2.lock().unwrap().take();
        let spent = ended.as_deref().is_some_and(|e| e.contains("AccessTokenExpired"));
        errors.extend(ended);
        let (tx, rx) = mpsc::channel();
        tx.send(SyncResult { account: req.account.id, errors, auth_refused: Some(refused || spent), ..Default::default() }).unwrap();
        rx
    }));
    let (asked2, answer2, waiting2) = (asked.clone(), answer.clone(), waiting.clone());
    a.services.sign_in = Some(Box::new(move |req: crate::SignInRequest| {
        asked2.lock().unwrap().push((req.email.clone(), req.refresh.clone()));
        let (tx, rx) = mpsc::channel();
        match answer2.lock().unwrap().take() {
            Some(answer) => tx.send(answer).unwrap(),
            None => waiting2.lock().unwrap().push((tx, req.cancel.clone())),
        }
        rx
    }));
    let added = a.execute(
        "account.add",
        json!({"email": "avery@mail.example", "auth": "oauth2", "provider": "microsoft", "incoming": {"host": "imap.mail.example"}}),
    );
    let id = added.unwrap()["id"].as_u64().unwrap();

    // The first time: sign in, then the Send/Receive that asked for it goes ahead by itself.
    *answer.lock().unwrap() = Some(good("tok-1"));
    assert_eq!(a.execute("ui.sync", json!({"account": id})).unwrap()["pending"], "signIn");
    assert!(a.dialog.is_none(), "no password is asked for");
    assert!(a.signing_in() && !a.enabled("ui.sync") && a.enabled("ui.cancelSignIn"));
    a.poll_sign_in();
    assert!(!a.signing_in() && a.syncing());
    a.poll_sync();
    assert_eq!(*asked.lock().unwrap(), [("avery@mail.example".to_string(), String::new())]);
    assert_eq!(*synced.lock().unwrap(), [("tok-1".to_string(), String::new())]);

    // While the token is good nobody is asked again.
    assert_eq!(a.execute("ui.sync", json!({"account": id})).unwrap()["started"], true);
    a.poll_sync();
    assert_eq!((asked.lock().unwrap().len(), synced.lock().unwrap().len()), (1, 2));

    // The server refuses the token: the same Send/Receive renews it with the refresh token and
    // goes again, nobody having to press anything.
    refuse.store(true, Ordering::Relaxed);
    a.execute("ui.sync", json!({"account": id})).unwrap();
    refuse.store(false, Ordering::Relaxed);
    *answer.lock().unwrap() = Some(good("tok-2"));
    a.poll_sync();
    assert!(a.signing_in(), "the refused token is renewed at once");
    a.poll_sign_in();
    assert!(a.syncing(), "and the run goes again");
    a.poll_sync();
    assert_eq!(asked.lock().unwrap().last().unwrap().1, "ref-1");
    assert_eq!(synced.lock().unwrap().last().unwrap().0, "tok-2");
    assert!(!a.signing_in() && !a.syncing());

    // Refused again with the renewed token: tried once more, never in a loop; the next
    // Send/Receive renews it.
    let (signs, runs) = (asked.lock().unwrap().len(), synced.lock().unwrap().len());
    refuse.store(true, Ordering::Relaxed);
    *answer.lock().unwrap() = Some(good("tok-x"));
    a.execute("ui.sync", json!({"account": id})).unwrap();
    a.poll_sync();
    a.poll_sign_in();
    a.poll_sync();
    assert!(!a.signing_in() && !a.syncing(), "a second refusal waits for the next Send/Receive");
    assert_eq!((asked.lock().unwrap().len(), synced.lock().unwrap().len()), (signs + 1, runs + 2));
    refuse.store(false, Ordering::Relaxed);
    *answer.lock().unwrap() = Some(good("tok-2"));
    assert_eq!(a.execute("ui.sync", json!({"account": id})).unwrap()["pending"], "signIn");
    a.poll_sign_in();
    a.poll_sync();
    assert_eq!(synced.lock().unwrap().last().unwrap().0, "tok-2");

    // A token that runs out before a run could be over is renewed first, not taken along.
    a.tokens.get_mut(&id).unwrap().expires_at = mailcraft_time::now() + 300;
    *answer.lock().unwrap() = Some(good("tok-3"));
    assert_eq!(a.execute("ui.sync", json!({"account": id})).unwrap()["pending"], "signIn");
    a.poll_sign_in();
    a.poll_sync();
    assert_eq!(synced.lock().unwrap().last().unwrap().0, "tok-3");

    // Microsoft ends the session when the token runs out during the run: renewed, and the run
    // goes again.
    *error.lock().unwrap() = Some("Couldn't open \"Inbox\": the server ended the session: Session invalidated - AccessTokenExpired".into());
    a.execute("ui.sync", json!({"account": id})).unwrap();
    *answer.lock().unwrap() = Some(good("tok-4"));
    a.poll_sync();
    a.poll_sign_in();
    a.poll_sync();
    assert_eq!(synced.lock().unwrap().last().unwrap().0, "tok-4");

    // A sign-in that fails says so. What was kept to renew with stays (the trouble may have been
    // the network); the host decides when the provider has refused it for good.
    refuse.store(true, Ordering::Relaxed);
    a.execute("ui.sync", json!({"account": id})).unwrap();
    refuse.store(false, Ordering::Relaxed);
    *answer.lock().unwrap() = Some(Err("Microsoft didn't sign you in: the request was declined".into()));
    a.poll_sync();
    assert!(a.signing_in());
    a.status_msg = None;
    a.poll_sign_in();
    assert!(!a.signing_in() && !a.syncing());
    assert!(a.status_msg.as_ref().unwrap().0.contains("declined"));

    // Still in the browser: the wait can be given up, and the host is told to stop.
    let runs = synced.lock().unwrap().len();
    assert_eq!(a.execute("ui.sync", json!({"account": id})).unwrap()["pending"], "signIn");
    assert_eq!(asked.lock().unwrap().last().unwrap().1, "ref-1", "still there to renew with");
    a.poll_sign_in();
    assert!(a.signing_in());
    assert!(a.execute("ui.sync", json!({"account": id})).is_err(), "one sign-in at a time");
    a.execute("ui.cancelSignIn", json!({})).unwrap();
    assert!(!a.signing_in() && waiting.lock().unwrap()[0].1.load(Ordering::Relaxed));
    assert!(a.execute("ui.cancelSignIn", json!({})).is_err());
    assert_eq!(synced.lock().unwrap().len(), runs);

    // Without a host that can sign in (the browser build), it says so instead of asking for a password.
    a.services.sign_in = None;
    assert!(a.execute("ui.sync", json!({"account": id})).unwrap_err().contains("sign in"));
    assert!(a.dialog.is_none());
}

/// What the system is asked to remember: a password once a Send/Receive with it went through, a
/// sign-in once it succeeded. Both are used at the next start, dropped when a server refuses
/// them, when remembering is switched off, and with the account they belong to.
#[test]
fn the_system_remembers_passwords_and_sign_ins_only_when_wanted() {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};

    use mailcraft_model::sync::{SyncRequest, SyncResult, Tokens};

    #[derive(Clone, Default)]
    struct Store(Arc<Mutex<HashMap<String, String>>>);
    impl crate::SecretStore for Store {
        fn get(&self, key: &str) -> Option<String> {
            self.0.lock().unwrap().get(key).cloned()
        }
        fn set(&self, key: &str, secret: &str) -> Result<(), mailcraft_host::SecretError> {
            self.0.lock().unwrap().insert(key.to_string(), secret.to_string());
            Ok(())
        }
        fn delete(&self, key: &str) {
            self.0.lock().unwrap().remove(key);
        }
    }
    let store = Store::default();
    let kept = |key: &str| store.0.lock().unwrap().get(key).cloned();
    let refuse = Arc::new(AtomicBool::new(false));
    // What each Send/Receive carried (password, token) and each sign-in was handed to renew with.
    let synced: Arc<Mutex<Vec<(String, String)>>> = Default::default();
    let renewals: Arc<Mutex<Vec<String>>> = Default::default();
    // An app as it starts: the same mailbox and the same system store, nothing in memory.
    let start = |mailbox: mailcraft_model::Mailbox| {
        let mut a = MailApp::new(Session::at(mailbox, NOW, 0), Services::default());
        a.autosave = false;
        let (synced, refuse) = (synced.clone(), refuse.clone());
        a.services.sync = Some(Box::new(move |req: SyncRequest| {
            synced.lock().unwrap().push((req.password.to_string(), req.access_token.to_string()));
            let refused = refuse.load(Ordering::Relaxed);
            let errors = if refused { vec!["The server refused the sign-in".to_string()] } else { Vec::new() };
            let (tx, rx) = mpsc::channel();
            // (The run says the refusal itself, as `mailcraft-net` does.)
            tx.send(SyncResult { account: req.account.id, errors, auth_refused: Some(refused), ..Default::default() }).unwrap();
            rx
        }));
        let renewals = renewals.clone();
        a.services.sign_in = Some(Box::new(move |req: crate::SignInRequest| {
            renewals.lock().unwrap().push(req.refresh.clone());
            let (tx, rx) = mpsc::channel();
            let tokens = Tokens { access: "tok".into(), refresh: "ref-kept".into(), expires_at: mailcraft_time::now() + 3600, ..Default::default() };
            tx.send(Ok(tokens)).unwrap();
            rx
        }));
        a.services.secrets = Some(std::sync::Arc::new(store.clone()));
        a
    };

    let mut a = start(mailcraft_engine::sample::mailbox(NOW, 0));
    let plain =
        a.execute("account.add", json!({"email": "Avery@Mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    let signed = a.execute("account.add", json!({"email": "quinn@mail.example", "auth": "oauth2", "incoming": {"host": "imap.mail.example"}}));
    let signed = signed.unwrap()["id"].as_u64().unwrap();

    // A password is remembered once it has worked, not when it is typed.
    a.execute("ui.sync", json!({"account": plain, "password": "pw-one"})).unwrap();
    assert_eq!(kept("password:avery@mail.example|imap=imap.mail.example:0|smtp=none"), None);
    a.poll_sync();
    assert_eq!(kept("password:avery@mail.example|imap=imap.mail.example:0|smtp=none").as_deref(), Some("pw-one"));
    // A sign-in is remembered as its refresh token; the access token is not kept anywhere.
    a.execute("ui.sync", json!({"account": signed})).unwrap();
    crate::secret_read_tests::settle(&mut a);
    a.poll_sign_in();
    a.poll_sync();
    assert_eq!(kept("refresh:quinn@mail.example|imap=imap.mail.example:0|smtp=none").as_deref(), Some("ref-kept"));
    assert!(!store.0.lock().unwrap().values().any(|v| v == "tok"));
    // Neither reaches the settings or the mailbox.
    let written = format!("{}{}", serde_json::to_string(&a.prefs()).unwrap(), serde_json::to_string(&a.session.mailbox).unwrap());
    assert!(!written.contains("pw-one") && !written.contains("ref-kept") && !written.contains("\"tok\""));

    // The next start: nobody is asked for the password, and the sign-in renews without a browser.
    let mut b = start(a.session.mailbox.clone());
    // (The store is asked again first, off the window's thread, and the run goes on with the answer.)
    assert_eq!(b.execute("ui.sync", json!({"account": plain})).unwrap()["pending"], "secrets");
    crate::secret_read_tests::settle(&mut b);
    assert!(b.syncing() && b.dialog.is_none());
    b.poll_sync();
    assert_eq!(synced.lock().unwrap().last().unwrap().0, "pw-one");
    b.execute("ui.sync", json!({"account": signed})).unwrap();
    crate::secret_read_tests::settle(&mut b);
    assert_eq!(renewals.lock().unwrap().last().unwrap(), "ref-kept");
    b.poll_sign_in();
    b.poll_sync();

    // A server that refuses the password: it is forgotten, and the next run asks.
    refuse.store(true, Ordering::Relaxed);
    b.execute("ui.sync", json!({"account": plain})).unwrap();
    b.poll_sync();
    refuse.store(false, Ordering::Relaxed);
    assert_eq!(kept("password:avery@mail.example|imap=imap.mail.example:0|smtp=none"), None);
    assert_eq!(b.execute("ui.sync", json!({"account": plain})).unwrap()["pending"], "secrets");
    crate::secret_read_tests::settle(&mut b);
    assert_eq!(b.dialog.as_ref().map(|d| d.name()), Some("password"));
    b.dialog = None;

    // Switched off: what was kept goes, and nothing new is kept.
    b.execute("ui.sync", json!({"account": plain, "password": "pw-two"})).unwrap();
    b.poll_sync();
    assert_eq!(kept("password:avery@mail.example|imap=imap.mail.example:0|smtp=none").as_deref(), Some("pw-two"));
    assert_eq!(b.execute("ui.rememberSignIn", json!({"value": false})).unwrap()["value"], false);
    assert!(store.0.lock().unwrap().is_empty());
    b.execute("ui.sync", json!({"account": plain})).unwrap();
    b.poll_sync();
    assert!(store.0.lock().unwrap().is_empty());

    // An account that is removed takes what was remembered for it along.
    b.execute("ui.rememberSignIn", json!({"value": true})).unwrap();
    b.execute("ui.sync", json!({"account": plain})).unwrap();
    b.poll_sync();
    assert!(kept("password:avery@mail.example|imap=imap.mail.example:0|smtp=none").is_some());
    b.execute("account.remove", json!({"id": plain})).unwrap();
    assert_eq!(kept("password:avery@mail.example|imap=imap.mail.example:0|smtp=none"), None);
}

/// (#103) An account that exists is signed in again, and on the provider's page the owner picks
/// somebody else: those tokens are neither used nor remembered, mail's or Graph's, however they
/// come in, and the owner is told who to sign in as. The account's own address in any case, its
/// user name, and a sign-in that names nobody are the account's, as before.
#[test]
fn a_sign_in_as_somebody_else_is_never_taken_for_an_account_that_exists() {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, mpsc};

    use mailcraft_model::sync::{SyncRequest, SyncResult, Tokens};

    #[derive(Clone, Default)]
    struct Store(Arc<Mutex<HashMap<String, String>>>);
    impl crate::SecretStore for Store {
        fn get(&self, key: &str) -> Option<String> {
            self.0.lock().unwrap().get(key).cloned()
        }
        fn set(&self, key: &str, secret: &str) -> Result<(), mailcraft_host::SecretError> {
            self.0.lock().unwrap().insert(key.to_string(), secret.to_string());
            Ok(())
        }
        fn delete(&self, key: &str) {
            self.0.lock().unwrap().remove(key);
        }
    }
    let store = Store::default();
    let who: Arc<Mutex<String>> = Arc::new(Mutex::new("admin@mail.example".into()));
    let synced: Arc<Mutex<Vec<String>>> = Default::default();
    let mut a = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    a.autosave = false;
    a.session.driver.set_auto_sync(false);
    let log = synced.clone();
    a.services.sync = Some(Box::new(move |req: SyncRequest| {
        log.lock().unwrap().push(req.access_token.to_string());
        let (tx, rx) = mpsc::channel();
        tx.send(SyncResult { account: req.account.id, ..Default::default() }).unwrap();
        rx
    }));
    let signs = who.clone();
    a.services.sign_in = Some(Box::new(move |_req: crate::SignInRequest| {
        let (tx, rx) = mpsc::channel();
        let email = signs.lock().unwrap().clone();
        let tokens =
            Tokens { access: "tok-other".into(), refresh: "ref-other".into(), expires_at: mailcraft_time::now() + 3600, email, ..Default::default() };
        tx.send(Ok(tokens)).unwrap();
        rx
    }));
    a.services.secrets = Some(std::sync::Arc::new(store.clone()));
    let id = a.execute(
        "account.add",
        json!({"email": "quinn@mail.example", "auth": "oauth2", "provider": "microsoft", "incoming": {"host": "outlook.office365.com"}}),
    );
    let id = id.unwrap()["id"].as_u64().unwrap();
    let said = "You signed in as admin@mail.example, but this account is quinn@mail.example. Sign in again as quinn@mail.example.";
    let nothing_kept = |a: &MailApp| !a.tokens.contains_key(&id) && !a.graph_tokens.contains_key(&id) && store.0.lock().unwrap().is_empty();

    // Send/Receive signs in for mail: refused, said, and no run with the other one's token.
    a.execute("ui.sync", json!({"account": id})).unwrap();
    crate::secret_read_tests::settle(&mut a);
    a.poll_sign_in();
    assert!(nothing_kept(&a) && synced.lock().unwrap().is_empty() && !a.syncing());
    assert_eq!(a.status_msg.as_ref().map(|(m, _)| m.as_str()), Some(said));
    // "Connect calendar and contacts" signs in for Graph: the same.
    a.status_msg = None;
    a.execute("ui.connectMicrosoft", json!({"account": id})).unwrap();
    a.poll_sign_in();
    assert!(nothing_kept(&a));
    assert_eq!(a.status_msg.as_ref().map(|(m, _)| m.as_str()), Some(said));
    // Tokens a background job renewed for it are looked at the same way.
    a.keep_graph_tokens(
        id,
        Tokens { access: "tok-other".into(), refresh: "ref-other".into(), email: "admin@mail.example".into(), ..Default::default() },
    );
    assert!(nothing_kept(&a));

    // The account's own address, whatever its case: used and remembered as before.
    *who.lock().unwrap() = "Quinn@Mail.Example".into();
    a.execute("ui.sync", json!({"account": id})).unwrap();
    crate::secret_read_tests::settle(&mut a);
    a.poll_sign_in();
    assert_eq!(a.tokens.get(&id).map(|t| t.access.as_str()), Some("tok-other"));
    assert_eq!(
        store.0.lock().unwrap().get("refresh:quinn@mail.example|imap=outlook.office365.com:0|smtp=none").map(String::as_str),
        Some("ref-other")
    );
    assert_eq!(synced.lock().unwrap().as_slice(), ["tok-other"]);
    a.poll_sync();
    // A sign-in that names nobody: the account's, as it always was.
    a.tokens.clear();
    store.0.lock().unwrap().clear();
    who.lock().unwrap().clear();
    a.execute("ui.sync", json!({"account": id})).unwrap();
    crate::secret_read_tests::settle(&mut a);
    a.poll_sign_in();
    assert!(a.tokens.contains_key(&id));
    a.poll_sync();
    // An address that is another name for the one that signs in: its user name is who signs in.
    a.tokens.clear();
    a.execute("account.edit", json!({"id": id, "username": "q.admin@mail.example"})).unwrap();
    *who.lock().unwrap() = "Q.Admin@mail.example".into();
    a.execute("ui.sync", json!({"account": id})).unwrap();
    crate::secret_read_tests::settle(&mut a);
    a.poll_sign_in();
    assert!(a.tokens.contains_key(&id));
}

/// A change made here (a read mark, a message to send) goes to the server without waiting for
/// the next round; one the server doesn't take is left for a while instead of starting a run
/// every few seconds.
#[test]
fn a_change_made_here_goes_out_soon_and_a_refused_one_backs_off() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};

    use mailcraft_model::sync::{FlagsPushed, FolderDelta, RemoteOp, SyncRequest, SyncResult};
    use mailcraft_model::{Address, FolderKind, Message};

    let runs: Arc<Mutex<Vec<(usize, usize)>>> = Default::default();
    let accept = Arc::new(AtomicBool::new(false));
    let mut a = app();
    let (runs2, accept2) = (runs.clone(), accept.clone());
    a.services.sync = Some(Box::new(move |req: SyncRequest| {
        runs2.lock().unwrap().push((req.ops.len(), req.outbox.len()));
        let mut result = SyncResult { account: req.account.id, ..Default::default() };
        if accept2.load(Ordering::Relaxed) {
            for op in &req.ops {
                if let RemoteOp::Flags { folder, uid, read, flagged, answered } = op {
                    result.flagged.push(FlagsPushed { folder: folder.clone(), uid: *uid, read: *read, flagged: *flagged, answered: *answered });
                }
            }
            result.sent = req.outbox.iter().map(|m| m.id).collect();
        }
        let (tx, rx) = mpsc::channel();
        tx.send(result).unwrap();
        rx
    }));
    let id =
        a.execute("account.add", json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    a.passwords.insert(id, "pw".into());
    // Two messages that came from the server.
    let inbox = a.session.mailbox.folder_of_kind(id, FolderKind::Inbox).unwrap();
    let mail =
        |uid: u32| Message { uid, subject: format!("Message {uid}"), from: Address::new("", "x@example.org"), date: NOW, ..Default::default() };
    let came = SyncResult {
        account: id,
        folders: vec![FolderDelta {
            id: Some(inbox),
            remote: "INBOX".into(),
            kind: FolderKind::Inbox,
            uid_validity: 7,
            uid_seen: 2,
            new: vec![mail(1), mail(2)],
            ..Default::default()
        }],
        ..Default::default()
    };
    mailcraft_engine::cmd::account::apply_sync(&mut a.session, came).unwrap();
    let ids: Vec<u64> = a.session.mailbox.messages_in(inbox).map(|m| m.id).collect();
    // A look that is due now, with the round that starts by itself not due.
    let look = |a: &mut MailApp| {
        a.session.driver.round.last_auto = crate::now_ms();
        a.session.driver.round.push_checked = 0.0;
        for _ in 0..6 {
            a.poll_sync();
            a.auto_sync();
        }
    };

    // Nothing waits: nothing runs.
    look(&mut a);
    assert!(runs.lock().unwrap().is_empty());

    // A read mark goes out at the next look. The server doesn't take it: no run every look.
    a.execute("mail.markRead", json!({"ids": [ids[0]]})).unwrap();
    look(&mut a);
    assert_eq!(*runs.lock().unwrap(), [(1, 0)]);
    look(&mut a);
    look(&mut a);
    assert_eq!(runs.lock().unwrap().len(), 1, "a change that didn't go through waits");
    // More to tell is a reason to try again, and so is time.
    a.execute("mail.markRead", json!({"ids": [ids[1]]})).unwrap();
    look(&mut a);
    assert_eq!(runs.lock().unwrap().last(), Some(&(2, 0)));
    a.session.driver.round.push_seen.get_mut(&id).unwrap().1 = 0.0;
    look(&mut a);
    assert_eq!(runs.lock().unwrap().len(), 3);

    // The server takes them: nothing is left, so nothing more runs.
    accept.store(true, Ordering::Relaxed);
    a.session.driver.round.push_seen.get_mut(&id).unwrap().1 = 0.0;
    look(&mut a);
    assert_eq!(mailcraft_engine::cmd::account::unpushed(&a.session, id), 0);
    let done = runs.lock().unwrap().len();
    look(&mut a);
    assert_eq!(runs.lock().unwrap().len(), done);

    // A message put in the Outbox is sent at the next look, not at the next round.
    a.execute("mail.new", json!({"to": "maya@lumen.example", "subject": "Soon", "account": id})).unwrap();
    assert_eq!(a.execute("compose.send", json!({})).unwrap()["queued"], true);
    look(&mut a);
    assert_eq!(runs.lock().unwrap().last(), Some(&(0, 1)));
    assert_eq!(a.session.mailbox.count(a.session.mailbox.folder_of_kind(id, FolderKind::Outbox).unwrap()), 0);

    // Not without a password at hand, and not when the owner wants to ask for every run.
    a.execute("mail.markUnread", json!({"ids": [ids[0]]})).unwrap();
    a.passwords.clear();
    let before = runs.lock().unwrap().len();
    look(&mut a);
    a.passwords.insert(id, "pw".into());
    a.session.driver.set_auto_sync(false);
    look(&mut a);
    assert_eq!(runs.lock().unwrap().len(), before);
    assert!(a.dialog.is_none());
}

/// Messages can be dragged out of the list and let go over a folder, which files them there; a
/// drag that ends anywhere else moves nothing, and a click still just selects.
#[test]
fn a_message_dragged_onto_a_folder_is_filed_there() {
    use mailcraft_model::FolderKind;

    let mut harness = window(app());
    let account = harness.state().session.mailbox.accounts.first().unwrap().id;
    let archive = harness.state().session.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
    let row = harness.state_mut().session.rows().first().cloned().unwrap();
    let from = harness.state().session.mailbox.message(row.id).unwrap().folder;
    let start = harness.state().hit.rect("message", row.id).unwrap().center();
    let target = harness.state().hit.rect("folder", archive).unwrap().center();
    let drag = |harness: &mut egui_kittest::Harness<'static, MailApp>, to: egui::Pos2| {
        harness.event(egui::Event::PointerMoved(start));
        harness.step();
        harness.event(egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        // In steps, as a hand would: far enough to be a drag, then on to where it ends.
        for k in 1..=8 {
            harness.event(egui::Event::PointerMoved(start + (to - start) * (k as f32 / 8.0)));
            harness.step();
        }
        harness.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
        harness.run_steps(3);
    };

    // Let go over nothing in particular (the reading pane): nothing moves.
    drag(&mut harness, egui::pos2(1100.0, 600.0));
    assert_eq!(harness.state().session.mailbox.message(row.id).unwrap().folder, from);

    // Let go over Archive: the message is there, as one undoable step.
    drag(&mut harness, target);
    assert_eq!(harness.state().session.mailbox.message(row.id).unwrap().folder, archive);
    assert!(harness.state_mut().session.undo());
    assert_eq!(harness.state().session.mailbox.message(row.id).unwrap().folder, from);

    // A selection goes together when one of its rows is dragged.
    harness.run_steps(2);
    let rows: Vec<u64> = harness.state_mut().session.rows().iter().take(2).map(|r| r.id).collect();
    harness.state_mut().execute("mail.select", json!({"id": rows[0]})).unwrap();
    harness.state_mut().execute("mail.select", json!({"id": rows[1], "extend": true})).unwrap();
    harness.run_steps(2);
    assert_eq!(rows[0], row.id);
    drag(&mut harness, target);
    for id in &rows {
        assert_eq!(harness.state().session.mailbox.message(*id).unwrap().folder, archive, "{id}");
    }
}

/// What can't be taken back is asked about first when a person does it (deleting for good,
/// emptying or deleting a folder, removing an account); an ordinary delete is not, and neither is
/// a script, which said what it meant.
#[test]
fn what_cant_be_taken_back_is_asked_about_first() {
    use mailcraft_model::FolderKind;

    let mut a = app();
    let account = a.session.mailbox.accounts.first().unwrap().id;
    let bin = a.session.mailbox.folder_of_kind(account, FolderKind::Deleted).unwrap();
    let first = first_message(&mut a);
    let total = a.session.mailbox.messages.len();
    let asked = |a: &MailApp| matches!(&a.dialog, Some(crate::dialogs::Dialog::Confirm { .. }));

    // An ordinary delete moves to Deleted Items and asks nothing.
    a.run("mail.delete", json!({"ids": [first]})).unwrap();
    assert!(!asked(&a));
    assert_eq!(a.session.mailbox.message(first).unwrap().folder, bin);
    // Deleting it from there is for good: asked, and nothing happens until the answer.
    assert_eq!(a.run("mail.delete", json!({"ids": [first]})).unwrap()["pending"], "confirm");
    assert!(asked(&a) && a.session.mailbox.message(first).is_some());
    let Some(crate::dialogs::Dialog::Confirm { ask, .. }) = &a.dialog else { panic!("no question") };
    assert!(ask.text.contains("permanently") && !ask.text.contains("server"), "{}", ask.text);
    // Cancelled: still there. Confirmed: gone.
    a.dialog = None;
    assert_eq!(a.session.mailbox.messages.len(), total);
    a.run("mail.delete", json!({"ids": [first], "confirmed": true})).unwrap();
    assert!(a.session.mailbox.message(first).is_none() && a.dialog.is_none());

    // The same for the permanent delete, wherever the message is; a script is not asked.
    let second = first_message(&mut a);
    assert_eq!(a.run("mail.deletePermanently", json!({"ids": [second]})).unwrap()["pending"], "confirm");
    a.dialog = None;
    assert!(a.session.mailbox.message(second).is_some());
    a.execute("mail.deletePermanently", json!({"ids": [second]})).unwrap();
    assert!(a.session.mailbox.message(second).is_none());

    // A message on a mail server: the question says the server loses it too.
    let server =
        a.execute("account.add", json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    let inbox = a.session.mailbox.folder_of_kind(server, FolderKind::Inbox).unwrap();
    let id = a.session.mailbox.add_message(mailcraft_model::Message { folder: inbox, subject: "On a server".into(), ..Default::default() }).unwrap();
    a.run("mail.deletePermanently", json!({"ids": [id]})).unwrap();
    let Some(crate::dialogs::Dialog::Confirm { ask, .. }) = &a.dialog else { panic!("no question") };
    assert!(ask.text.contains("mail server"), "{}", ask.text);
    a.dialog = None;

    // Emptying a folder that has something in it, deleting a folder, removing an account.
    let third = first_message(&mut a);
    a.run("mail.delete", json!({"ids": [third]})).unwrap();
    assert_eq!(a.run("folder.empty", json!({"id": bin})).unwrap()["pending"], "confirm");
    a.dialog = None;
    assert_eq!(a.run("account.remove", json!({"id": server})).unwrap()["pending"], "confirm");
    a.dialog = None;
    assert!(a.session.mailbox.account(server).is_some());
    a.run("account.remove", json!({"id": server, "confirmed": true})).unwrap();
    assert!(a.session.mailbox.account(server).is_none());

    // The question lays out, and its Cancel leaves everything as it was.
    a.run("folder.empty", json!({"id": bin})).unwrap();
    let kept = a.session.mailbox.count(bin);
    let a = frames(a, (1280.0, 800.0), 3);
    assert_eq!(a.session.mailbox.count(bin), kept);
}

/// An account that signs in with Microsoft: before its mail is synchronised, Graph sends what
/// waits in the Outbox (so the mail server isn't asked to send it again) and brings the calendar
/// and contacts down, every quarter of an hour; without the owner's permission mail goes on as it
/// was, and "Connect calendar and contacts" asks for it.
#[test]
fn microsoft_graph_sends_and_brings_the_calendar_before_the_mail() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};

    use mailcraft_engine::cmd::sync_progress::RunState;
    use mailcraft_model::FolderKind;
    use mailcraft_model::remote::{ContactsDownload, EventsDownload, RemoteContact, RemoteEvent};
    use mailcraft_model::sync::{SyncPhase, SyncRequest, SyncResult, Tokens};

    // What Graph was asked (outbox, directory, had a token) and what the mail server was asked to send.
    let asked: Arc<Mutex<Vec<(usize, bool, bool)>>> = Default::default();
    let smtp: Arc<Mutex<Vec<usize>>> = Default::default();
    let sign_ins: Arc<Mutex<Vec<bool>>> = Default::default();
    let consent = Arc::new(AtomicBool::new(true));
    let fresh =
        |access: &str| Tokens { access: access.into(), refresh: "ref".into(), expires_at: mailcraft_time::now() + 3600, ..Default::default() };

    let mut a = app();
    let smtp2 = smtp.clone();
    a.services.sync = Some(Box::new(move |req: SyncRequest| {
        smtp2.lock().unwrap().push(req.outbox.len());
        let (tx, rx) = mpsc::channel();
        tx.send(SyncResult { account: req.account.id, ..Default::default() }).unwrap();
        rx
    }));
    let (asked2, consent2) = (asked.clone(), consent.clone());
    a.services.graph = Some(Box::new(move |req: crate::GraphRequest| {
        asked2.lock().unwrap().push((req.outbox.len(), req.directory, !req.access.is_empty()));
        let mut out = crate::GraphResult { account: req.account.id, ..Default::default() };
        if !consent2.load(Ordering::Relaxed) {
            out.consent_needed = true;
        } else {
            if req.access.is_empty() {
                out.tokens = Some(Tokens {
                    access: "graph-tok".into(),
                    refresh: "ref-2".into(),
                    expires_at: mailcraft_time::now() + 3600,
                    ..Default::default()
                });
            }
            out.sent = req.outbox.iter().map(|m| m.id).collect();
            if req.directory {
                let event =
                    RemoteEvent { id: "ev-1".into(), title: "From the server".into(), start: NOW + 3600, end: NOW + 7200, ..Default::default() };
                out.events = Some(
                    EventsDownload { from: NOW - 86_400, to: NOW + 86_400, complete: true, events: vec![event], ..Default::default() }
                        .for_account(&req.account),
                );
                let contact = RemoteContact { id: "c-1".into(), display_name: "Remote Person".into(), ..Default::default() };
                out.contacts = Some(ContactsDownload { complete: true, contacts: vec![contact], ..Default::default() }.for_account(&req.account));
            }
        }
        let (tx, rx) = mpsc::channel();
        tx.send(out).unwrap();
        rx
    }));
    let sign_ins2 = sign_ins.clone();
    a.services.sign_in = Some(Box::new(move |req: crate::SignInRequest| {
        sign_ins2.lock().unwrap().push(req.graph);
        let (tx, rx) = mpsc::channel();
        let tokens = Tokens { access: "graph-tok-2".into(), refresh: "ref-3".into(), expires_at: mailcraft_time::now() + 3600, ..Default::default() };
        tx.send(Ok(tokens)).unwrap();
        rx
    }));
    let added = a.execute(
        "account.add",
        json!({"email": "avery@mail.example", "auth": "oauth2", "provider": "microsoft", "incoming": {"host": "imap.mail.example"}}),
    );
    let id = added.unwrap()["id"].as_u64().unwrap();
    a.tokens.insert(id, fresh("mail-tok"));
    let settle = |a: &mut MailApp| {
        for _ in 0..8 {
            a.poll_sign_in();
            a.poll_graph();
            a.poll_sync();
        }
    };

    // The calendar's own job, which follows a round (#276): looked at, then answered.
    let mut clock = crate::now_ms();
    let calendar = |a: &mut MailApp, clock: &mut f64| {
        *clock += 400_000.0;
        let started = a.calendar_tick_at(true, *clock);
        for _ in 0..4 {
            a.poll_calendar();
        }
        started
    };

    // A message to send, and the first run: Graph sends it; the calendar and contacts follow.
    a.execute("mail.new", json!({"to": "maya@lumen.example", "subject": "Through Graph", "account": id})).unwrap();
    assert_eq!(a.execute("compose.send", json!({})).unwrap()["queued"], true);
    assert_eq!(a.execute("ui.sync", json!({"account": id})).unwrap()["pending"], "graph");
    assert!(!a.enabled("ui.sync"), "one run at a time");
    // Send/Receive Progress: sending first, through Microsoft.
    let row = |a: &MailApp| a.session.sync_progress.accounts.iter().find(|r| r.account == id).cloned().unwrap();
    assert_eq!((row(&a).state, row(&a).phase), (RunState::Running, Some(SyncPhase::Sending)));
    settle(&mut a);
    assert_eq!(*asked.lock().unwrap(), [(1, false, false)], "what is sent, and nothing of the calendar");
    assert_eq!(*smtp.lock().unwrap(), [0], "what Graph sent is not sent again by the mail server");
    // What Graph sent is part of the run, not the end of it: the mail server's leg comes after,
    // in the same row, which counts the message as sent by this run (not one kept from before).
    let r = row(&a);
    assert_eq!((r.state, r.sent, r.kept, a.session.sync_progress.accounts.len()), (RunState::Done, 1, false, 1));
    let (outbox, sent) =
        (a.session.mailbox.folder_of_kind(id, FolderKind::Outbox).unwrap(), a.session.mailbox.folder_of_kind(id, FolderKind::Sent).unwrap());
    assert_eq!((a.session.mailbox.count(outbox), a.session.mailbox.count(sent)), (0, 1));
    assert!(a.session.mailbox.events.values().all(|e| e.title != "From the server"), "not in the run");
    // The round is over: the calendar and contacts come, with the wide stretch.
    assert!(calendar(&mut a, &mut clock));
    assert_eq!(*asked.lock().unwrap(), [(1, false, false), (0, true, false)]);
    assert!(a.session.mailbox.events.values().any(|e| e.title == "From the server"));
    assert!(a.session.mailbox.contacts.values().any(|c| c.name() == "Remote Person"));
    assert_eq!(a.tokens.get(&id).unwrap().refresh, "ref-2", "the newest refresh token is the account's");

    // Soon after, with nothing to send: a Send/Receive the owner asked for is the mail alone, and
    // the days on screen follow it (not the wide stretch, nor the contacts).
    assert_eq!(a.execute("ui.sync", json!({"account": id})).unwrap()["started"], true);
    settle(&mut a);
    assert_eq!(asked.lock().unwrap().len(), 2);
    assert!(calendar(&mut a, &mut clock));
    assert_eq!(asked.lock().unwrap().last().map(|x| (x.0, x.1)), Some((0, false)));
    // One that started by itself goes straight to the mail: the calendar keeps itself current.
    assert_eq!(a.execute("ui.sync", json!({"account": id, "quiet": true})).unwrap()["started"], true);
    settle(&mut a);
    assert_eq!(asked.lock().unwrap().len(), 3);
    // A quarter of an hour on: the wide stretch again, with the token it has.
    a.session.driver.calendar.checked.insert(id, 0.0);
    a.execute("ui.sync", json!({"account": id})).unwrap();
    settle(&mut a);
    assert!(calendar(&mut a, &mut clock));
    assert_eq!(asked.lock().unwrap().last().map(|x| (x.0, x.1)), Some((0, true)));
    assert_eq!(a.session.mailbox.events.values().filter(|e| e.title == "From the server").count(), 1, "the same event, once");

    // No permission for Graph: mail goes on by the mail server, and Graph isn't asked every run.
    consent.store(false, Ordering::Relaxed);
    a.session.driver.calendar.checked.insert(id, 0.0);
    a.graph_tokens.clear();
    a.execute("mail.new", json!({"to": "maya@lumen.example", "subject": "By SMTP", "account": id})).unwrap();
    a.execute("compose.send", json!({})).unwrap();
    a.execute("ui.sync", json!({"account": id})).unwrap();
    settle(&mut a);
    calendar(&mut a, &mut clock);
    assert!(a.graph_consent_needed(id));
    assert_eq!(smtp.lock().unwrap().last(), Some(&1), "the mail server sends it");
    let before = asked.lock().unwrap().len();
    a.execute("ui.sync", json!({"account": id})).unwrap();
    settle(&mut a);
    assert_eq!(asked.lock().unwrap().len(), before);

    // "Connect calendar and contacts": a sign-in for Graph, then Graph is back.
    consent.store(true, Ordering::Relaxed);
    assert_eq!(a.execute("ui.connectMicrosoft", json!({"account": id})).unwrap()["pending"], "signIn");
    settle(&mut a);
    assert_eq!(sign_ins.lock().unwrap().last(), Some(&true));
    calendar(&mut a, &mut clock);
    assert!(!a.graph_consent_needed(id));
    assert_eq!(asked.lock().unwrap().last().map(|x| x.1), Some(true));

    // The account goes: what came from its server goes with it.
    a.execute("account.remove", json!({"id": id})).unwrap();
    assert!(!a.session.mailbox.events.values().any(|e| e.title == "From the server"));
    assert!(!a.session.mailbox.contacts.values().any(|c| c.name() == "Remote Person"));
}

/// A Send/Receive arrives in pieces: mail shows as each piece comes, the status bar says how far
/// it is, the run ends with the last piece, and it can be called off (what arrived stays).
#[test]
fn mail_arrives_in_pieces_and_a_run_can_be_called_off() {
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex, mpsc};

    use mailcraft_model::sync::{FolderDelta, SyncRequest, SyncResult};
    use mailcraft_model::{Address, FolderKind, Message};

    // The test hands the pieces over itself, one at a time.
    let pipe: Arc<Mutex<Option<mpsc::Sender<SyncResult>>>> = Default::default();
    let mut a = app();
    let pipe2 = pipe.clone();
    a.services.sync = Some(Box::new(move |_req: SyncRequest| {
        let (tx, rx) = mpsc::channel();
        *pipe2.lock().unwrap() = Some(tx);
        rx
    }));
    let id =
        a.execute("account.add", json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    let inbox = a.session.mailbox.folder_of_kind(id, FolderKind::Inbox).unwrap();
    let mail =
        |uid: u32| Message { uid, subject: format!("Message {uid}"), from: Address::new("", "x@example.org"), date: NOW, ..Default::default() };
    let piece = |uids: &[u32], seen: u32, partial: bool, progress: &str| SyncResult {
        account: id,
        partial,
        progress: progress.into(),
        folders: vec![FolderDelta {
            id: Some(inbox),
            remote: "INBOX".into(),
            kind: FolderKind::Inbox,
            uid_validity: 7,
            uid_seen: seen,
            new: uids.iter().map(|u| mail(*u)).collect(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let send = |p: SyncResult| pipe.lock().unwrap().as_ref().unwrap().send(p).unwrap();

    a.execute("ui.sync", json!({"account": id, "password": "pw"})).unwrap();
    assert!(a.syncing() && a.enabled("ui.cancelSync"));
    // The first piece: its mail is there at once, the run goes on, the status says how far.
    send(piece(&[4, 5], 3, true, "Inbox: 2 of 5"));
    a.poll_sync();
    assert_eq!(a.session.mailbox.count(inbox), 2);
    assert!(a.syncing());
    assert_eq!(a.session.sync_status, "Inbox: 2 of 5");
    // More, then the last piece ends it and says what the whole run came to.
    send(piece(&[2, 3], 1, true, "Inbox: 4 of 5"));
    send(piece(&[1], 5, false, ""));
    a.poll_sync();
    assert!(!a.syncing());
    assert_eq!(a.session.mailbox.count(inbox), 5);
    assert!(a.session.sync_status.starts_with("5 new messages"), "{}", a.session.sync_status);
    assert!(!a.enabled("ui.cancelSync") && a.execute("ui.cancelSync", json!({})).is_err());

    // Called off: the host is told, what came stays, and the round's other accounts are let be.
    a.execute("ui.sync", json!({"account": id})).unwrap();
    send(piece(&[6], 5, true, "Inbox: 1 of 3"));
    a.poll_sync();
    a.session.driver.round.queue.push_back((id, true));
    a.execute("ui.cancelSync", json!({})).unwrap();
    assert!(a.services.sync_cancel.load(Ordering::Relaxed) && a.session.driver.round.queue.is_empty());
    assert!(a.syncing(), "until the host has said it stopped");
    send(SyncResult { account: id, stopped: true, ..Default::default() });
    a.poll_sync();
    assert!(!a.syncing());
    assert_eq!(a.session.mailbox.count(inbox), 6);

    // A host that goes away mid-run is said to have stopped; nothing hangs.
    a.execute("ui.sync", json!({"account": id})).unwrap();
    send(piece(&[7], 6, true, "Inbox: 1 of 2"));
    *pipe.lock().unwrap() = None;
    a.poll_sync();
    a.poll_sync();
    assert!(!a.syncing());
    assert_eq!(a.session.mailbox.count(inbox), 7);
}

/// Something the owner does while a long run is still bringing mail down doesn't wait for the
/// run to end: the run is called off (what it brought stays), and the next one starts at once,
/// with the change to tell the server first.
#[test]
fn a_change_made_during_a_long_download_goes_out_without_waiting_for_it() {
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex, mpsc};

    use mailcraft_model::sync::{FolderDelta, SyncRequest, SyncResult};
    use mailcraft_model::{Address, FolderKind, Message};

    // Every run: what it was asked to tell the server, and the pipe its pieces come through.
    let asked: Arc<Mutex<Vec<usize>>> = Default::default();
    let pipe: Arc<Mutex<Option<mpsc::Sender<SyncResult>>>> = Default::default();
    let mut a = app();
    let (asked2, pipe2) = (asked.clone(), pipe.clone());
    a.services.sync = Some(Box::new(move |req: SyncRequest| {
        asked2.lock().unwrap().push(req.ops.len());
        let (tx, rx) = mpsc::channel();
        *pipe2.lock().unwrap() = Some(tx);
        rx
    }));
    let id =
        a.execute("account.add", json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    a.passwords.insert(id, "pw".into());
    let inbox = a.session.mailbox.folder_of_kind(id, FolderKind::Inbox).unwrap();
    let mail =
        |uid: u32| Message { uid, subject: format!("Message {uid}"), from: Address::new("", "x@example.org"), date: NOW, ..Default::default() };
    let piece = |uids: &[u32], seen: u32, partial: bool| SyncResult {
        account: id,
        partial,
        folders: vec![FolderDelta {
            id: Some(inbox),
            remote: "INBOX".into(),
            kind: FolderKind::Inbox,
            uid_validity: 7,
            uid_seen: seen,
            new: uids.iter().map(|u| mail(*u)).collect(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let send = |p: SyncResult| pipe.lock().unwrap().as_ref().unwrap().send(p).unwrap();
    // A look that is due, with no round of its own due.
    let look = |a: &mut MailApp| {
        a.session.driver.round.last_auto = crate::now_ms();
        a.session.driver.round.push_checked = 0.0;
        a.poll_sync();
        a.auto_sync();
    };

    // A long run is bringing mail down.
    a.execute("ui.sync", json!({"account": id})).unwrap();
    send(piece(&[2, 3], 1, true));
    look(&mut a);
    assert!(a.syncing() && !a.services.sync_cancel.load(Ordering::Relaxed), "nothing waits: the run goes on");

    // The owner marks a message read: at the next look the run is called off.
    let first = a.session.mailbox.messages_in(inbox).next().unwrap().id;
    a.execute("mail.markRead", json!({"ids": [first]})).unwrap();
    look(&mut a);
    assert!(a.services.sync_cancel.load(Ordering::Relaxed));
    assert!(a.syncing(), "until the host says it stopped");
    look(&mut a);
    assert_eq!(asked.lock().unwrap().len(), 1, "one run at a time");

    // The host stops; the next run starts by itself and has the change to tell.
    send(SyncResult { account: id, stopped: true, ..Default::default() });
    look(&mut a);
    look(&mut a);
    assert_eq!(*asked.lock().unwrap(), [0, 1]);
    assert_eq!(a.session.mailbox.count(inbox), 2, "what the first run brought is still here");

    // A run the owner calls off is not started again behind their back.
    send(piece(&[4], 3, true));
    look(&mut a);
    a.execute("ui.cancelSync", json!({})).unwrap();
    send(SyncResult { account: id, stopped: true, ..Default::default() });
    look(&mut a);
    look(&mut a);
    assert_eq!(asked.lock().unwrap().len(), 2);
    assert!(!a.syncing());
}

/// Started with a `mailto:` link (MailCraft is the system's mail program and a link was clicked
/// somewhere), the program opens a new message to whoever the link names.
#[test]
fn a_mailto_link_handed_to_the_program_starts_a_message() {
    let mut a = app();
    a.open_path(" mailto:maya@lumen.example?subject=Hello%20there&body=Hi%20Maya ");
    let c = a.session.compose.clone().unwrap();
    assert_eq!((c.to.as_str(), c.subject.as_str()), ("maya@lumen.example", "Hello there"));
    assert!(c.body.plain().starts_with("Hi Maya"));
    // Something that only looks like a file is still treated as one (and isn't found).
    let mut b = app();
    b.open_path("mailto.eml");
    assert!(b.session.compose.is_none());
}

#[test]
fn opening_a_damaged_mailbox_file_says_what_was_left_out() {
    let said = |v: Value| crate::feedback("file.open", &v);
    // Part of the file itself left out is said first, whichever of the counts says it.
    let damaged = crate::damaged_mailbox_notice();
    assert_eq!(said(json!({"lostSaves": 1, "unfinished": 300, "unavailable": 2})), Some(damaged.clone()));
    assert_eq!(said(json!({"lostSaves": 0, "unfinished": 300})), Some(damaged.clone()));
    // A damaged item of the file's first save is that too.
    assert_eq!(said(json!({"lostSaves": 0, "unfinished": 0, "lostRecords": 1})), Some(damaged));
    // Otherwise what the content folder lost, and nothing when nothing was.
    assert!(said(json!({"lostSaves": 0, "unfinished": 0, "unavailable": 2})).unwrap().starts_with("2 parts of messages"));
    assert_eq!(said(json!({"lostSaves": 0, "unfinished": 0, "unavailable": 0})), None);
}

#[test]
fn a_copy_of_the_mailbox_that_is_not_whole_says_so() {
    let said = |v: Value| crate::feedback("file.saveAs", &v);
    assert_eq!(said(json!({"copy": true, "unavailable": 1})).as_deref(), Some("The copy is not complete: 1 file of the mailbox couldn't be read"));
    assert_eq!(said(json!({"copy": true, "unavailable": 3})).as_deref(), Some("The copy is not complete: 3 files of the mailbox couldn't be read"));
    assert_eq!(said(json!({"copy": true, "unavailable": 0, "held": 0})), None);
}

/// R3 spec S30: mail imported for a Microsoft account goes to a local folder, and the status bar
/// says how it gets into the account: moved there, it is put on the server by the next run (#451).
#[test]
fn imported_mail_for_a_microsoft_account_goes_to_a_local_folder_and_says_how_it_gets_there() {
    let mut a = app();
    let account = a.run("account.add", json!({"email": "owner@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let inbox = a.session.mailbox.folder_of_kind(account, mailcraft_model::FolderKind::Inbox).unwrap();
    let id = first_message(&mut a);
    let eml = a.execute("file.exportMessage", json!({"id": id})).unwrap();
    let r = a.run("file.import", json!({"name": "in.eml", "data": eml["data"], "folder": inbox})).unwrap();
    let said = a.status_msg.as_ref().map(|(text, _)| text.clone()).unwrap_or_default();
    assert_eq!(said, "Imported 1 message into a local folder: move it into the account to put it on Microsoft's server");
    let imported = r["ids"][0].as_u64().unwrap();
    assert_ne!(a.session.mailbox.message(imported).unwrap().folder, inbox);
    a.run("mail.move", json!({"ids": [imported], "folder": inbox})).unwrap();
    assert_eq!(a.session.mailbox.message(imported).unwrap().folder, inbox);
    let waits = |q: &mailcraft_model::Queued| matches!(q, mailcraft_model::Queued::PlaceMessage { message, .. } if *message == imported);
    assert!(a.session.mailbox.queued.iter().any(waits));
    // What Microsoft's server leaves out of it is said, not hidden.
    let said = a.status_msg.as_ref().map(|(text, _)| text.clone()).unwrap_or_default();
    assert_eq!(said, "1 message moved into the account: Send/Receive puts it on Microsoft's server, without most of its headers (such as Received)");
}

/// #313: File › Info has Remove for the only account too, beside its Settings, and the question
/// says MailCraft will have no account afterwards. The empty mailbox left has nothing to remove.
#[test]
fn the_only_account_can_be_removed_in_file_info() {
    use egui_kittest::kittest::Queryable;
    let mut a = app();
    let _ = a.execute("ui.dismissReminder", json!({"all": true}));
    let only = match a.session.mailbox.accounts.as_slice() {
        [only] => only.id,
        more => panic!("the sample has one account: {more:?}"),
    };
    a.execute("ui.backstage", json!({"value": true, "page": "info"})).unwrap();
    let mut h = window(a);
    h.run_steps(3);
    let (settings, remove) = (h.get_by_label("Settings").rect(), h.get_by_label("Remove").rect());
    assert!(settings.max.x < remove.min.x, "Settings {settings:?} beside Remove {remove:?}");
    h.get_by_label("Remove").click();
    h.run_steps(3);
    let Some(crate::dialogs::Dialog::Confirm { ask, .. }) = &h.state().dialog else { panic!("no question") };
    assert!(ask.text.contains("MailCraft will have no account afterwards"), "{}", ask.text);
    assert!(h.state().session.mailbox.account(only).is_some(), "only asked so far");

    // Not said for an account that isn't the last.
    let a = h.state_mut();
    a.dialog = None;
    let other = a.execute("account.add", json!({"email": "ada@lumen.example"})).unwrap()["id"].as_u64().unwrap();
    a.run("account.remove", json!({"id": other})).unwrap();
    let Some(crate::dialogs::Dialog::Confirm { ask, .. }) = &a.dialog else { panic!("no question") };
    assert!(!ask.text.contains("no account afterwards"), "{}", ask.text);
    a.dialog = None;
    a.execute("account.remove", json!({"id": other})).unwrap();

    a.run("account.remove", json!({"id": only, "confirmed": true})).unwrap();
    assert!(matches!(a.session.mailbox.accounts.as_slice(), [fresh] if fresh.email.is_empty()), "{:?}", a.session.mailbox.accounts);
    h.run_steps(3);
    assert!(h.state().ui.backstage && h.state().ui.backstage_page == "info");
    assert!(h.query_by_label("Remove").is_none() && h.query_by_label("Settings").is_none());
    // Asked for anyway, nothing is asked: the command says there is nothing to remove.
    let a = h.state_mut();
    let placeholder = a.session.mailbox.placeholder().unwrap();
    assert!(a.run("account.remove", json!({"id": placeholder})).is_err());
    assert!(a.dialog.is_none());
}
