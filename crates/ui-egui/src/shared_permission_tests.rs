// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The shared mailboxes and the calendars shared with the owner as a part of the one question for
//! an older sign-in: what the question says, and File › Info's part. Hosts are fakes; every
//! address is invented.

use std::collections::VecDeque;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use mailcraft_engine::Session;
use mailcraft_model::{Directory, Id};
use serde_json::json;

use crate::dialogs::Dialog;
use crate::task_sync::{TasksJob, TasksResult};
use crate::{MailApp, Services};

const OWNER: &str = "noor@example.org";
const SHARED: &str = "rota@example.org";
const NOW: i64 = 1_791_993_600;

/// A window with one Microsoft account of `directory` whose sign-in doesn't cover its to-dos, and
/// a shared mailbox opened through it.
fn window(directory: Directory) -> (MailApp, Id, Id) {
    let mut s = Session::at(mailcraft_model::Mailbox::with_local_account("", ""), NOW, 0);
    let owner = s.run("account.add", &json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    if let Some(oauth) = s.mailbox.accounts.iter_mut().find(|a| a.id == owner).and_then(|a| a.oauth.as_mut()) {
        oauth.directory = directory;
    }
    let mut app = MailApp::new(s, Services::default());
    app.autosave = false;
    app.ui.todo_sync_accounts.push(OWNER.into());
    let fresh = mailcraft_model::sync::Tokens {
        access: "own".into(),
        refresh: "ref-1".into(),
        expires_at: mailcraft_time::now() + 3_600,
        ..Default::default()
    };
    app.tokens.insert(owner, fresh);
    let shared = app.execute("account.addSharedMailbox", json!({"address": SHARED, "account": owner})).map(|v| v["id"].as_u64().unwrap_or(0));
    let tasks: Arc<Mutex<VecDeque<TasksResult>>> = Default::default();
    tasks.lock().unwrap().push_back(TasksResult { account: owner, consent_needed: true, ..Default::default() });
    app.services.graph_tasks = Some(Box::new(move |_: TasksJob| {
        let (tx, rx) = mpsc::channel();
        tx.send(tasks.lock().unwrap().pop_front().unwrap_or_default()).unwrap();
        rx
    }));
    (app, owner, shared.unwrap_or(0))
}

fn question_text(app: &MailApp) -> String {
    let Some(Dialog::Confirm { command, ask, .. }) = &app.dialog else { panic!("asked") };
    assert_eq!(command, "ui.allowSync");
    ask.text.clone()
}

#[test]
fn the_one_question_says_its_page_asks_for_the_shared_mailboxes_too_except_of_a_personal_account() {
    for (directory, said) in [(Directory::Organisation, true), (Directory::Unknown, true), (Directory::Personal, false)] {
        let (mut app, owner, _) = window(directory);
        assert!(app.tasks_tick_at(0.0));
        app.poll_tasks();
        app.tasks_tick_at(1.0);
        // (The fork: To Do never asks by itself; the owner asks in File › Info.)
        assert!(app.dialog.is_none() && app.ask_sync_again(owner));
        let text = question_text(&app);
        assert!(text.contains("tasks"), "{text}");
        assert_eq!(text.contains("The same page asks to read and send from the shared mailboxes"), said, "{directory:?}: {text}");
        assert_eq!(app.shared_on_page(owner), said);
    }
}
