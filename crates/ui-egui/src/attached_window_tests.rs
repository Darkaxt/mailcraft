// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An attached message (#3112): shown by its subject, opened in a window of MailCraft's own and
//! never handed to another program unless the owner picks one, and the files of that window opened and saved from what it
//! holds, by the rules a mailbox attachment's are.
//!
//! The people and files are invented.

use std::sync::{Arc, Mutex};

use mailcraft_engine::Session;
use mailcraft_engine::agent::{self, Access};
use mailcraft_model::{Attachment, Id, Mailbox, Message};
use serde_json::{Value, json};

use crate::{MailApp, Services};

type Opened = Arc<Mutex<Vec<(String, Vec<u8>)>>>;
type Answer = Arc<Mutex<Option<std::sync::mpsc::Sender<Option<Vec<String>>>>>>;

const WINDOW_COMMANDS: [&str; 3] = ["ui.openWindowAttachment", "ui.saveWindowAttachment", "ui.saveAllWindowAttachments"];

/// Bo's message `subject`, as it is forwarded as an attachment, with `files` (name, type, text) in
/// it; a file with no name is a part with none of its own.
fn forwarded(subject: &str, files: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut s = format!(
        "From: Bo Brandt <bo@example.org>\r\nTo: Ada <ada@example.org>\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nAttached.\r\n"
    );
    for (name, mime, body) in files {
        if name.is_empty() {
            s.push_str(&format!("--b\r\nContent-Type: {mime}\r\nContent-Disposition: attachment\r\n\r\n{body}\r\n"));
        } else {
            s.push_str(&format!(
                "--b\r\nContent-Type: {mime}; name=\"{name}\"\r\nContent-Disposition: attachment; filename=\"{name}\"\r\n\r\n{body}\r\n"
            ));
        }
    }
    s.push_str("--b--\r\n");
    s.into_bytes()
}

/// Cleo's drawings, a message forwarded inside Bo's.
const DRAWINGS: &str = "From: Cleo Ng <cleo@example.org>\r\nSubject: Drawings\r\n\r\nThe drawings.";

/// Bo's plans: a PDF, a web page, a program, two files of the same name and Cleo's drawings.
fn plans() -> Vec<u8> {
    forwarded(
        "The plans",
        &[
            ("plans.pdf", "application/pdf", "%PDF-1.4 plans"),
            ("plans.html", "text/html", "<p>plans</p>"),
            ("setup.exe", "application/octet-stream", "MZ"),
            ("notes.txt", "text/plain", "first"),
            ("notes.txt", "text/plain", "second"),
            ("", "message/rfc822", DRAWINGS),
        ],
    )
}

/// Ada's mailbox with one message, being read, which carries `attached`; what the window is
/// asked to open is recorded.
fn app(attached: Attachment) -> (MailApp, Id, Opened) {
    let mut mb = Mailbox::with_local_account("Ada", "ada@example.org");
    let inbox = mb.inbox().unwrap();
    let m = Message { folder: inbox, subject: "Fw: The plans".into(), attachments: vec![attached], ..Default::default() };
    let id = mb.add_message(m).unwrap();
    let mut app = MailApp::new(Session::new(mb), Services::default());
    app.autosave = false;
    app.run("mail.select", json!({"id": id})).unwrap();
    let opened: Opened = Default::default();
    let sink = opened.clone();
    app.services.open_file = Some(Box::new(move |name, bytes| {
        sink.lock().unwrap().push((name.to_string(), bytes.to_vec()));
        Ok(())
    }));
    (app, id, opened)
}

/// Answers the window's file dialogs with what the test sends.
fn answering(app: &mut MailApp) -> Answer {
    let answer: Answer = Default::default();
    let keep = answer.clone();
    app.services.file_dialog = Some(Box::new(move |_| {
        let (tx, rx) = std::sync::mpsc::channel();
        *keep.lock().unwrap() = Some(tx);
        rx
    }));
    answer
}

fn file_windows(a: &MailApp) -> Vec<Value> {
    crate::windows::inspect(a).as_array().unwrap().iter().filter(|w| w["kind"] == "file").cloned().collect()
}

/// [`app`] with Bo's plans attached, opened in a window: the window's number and its files' numbers
/// by name (the last of two of the same name).
fn opened_plans() -> (MailApp, Id, Opened, u64, std::collections::HashMap<String, usize>) {
    let (mut app, id, opened) = app(Attachment::new("The plans.eml", "message/rfc822", plans()));
    let window = app.run("mail.openAttachment", json!({"id": id, "index": 0})).unwrap()["window"].as_u64().unwrap();
    let (_, message, _) = crate::windows::file_attachment(&app, &json!({"window": window, "index": 0})).unwrap();
    let files = message.listed_attachments().map(|(i, a)| (a.name.clone(), i)).collect();
    (app, id, opened, window, files)
}

#[test]
fn junk_parameters_are_refused_and_never_panic() {
    let (mut app, id, _, window, _) = opened_plans();
    let dir = tempfile::tempdir().unwrap();
    // A window that shows a message of the mailbox.
    let shows_mail = app.run("ui.openWindow", json!({"message": id})).unwrap()["window"].as_u64().unwrap();
    let junk = [
        json!({"window": window}),
        json!({"window": window, "index": 99}),
        json!({"window": window, "index": -1}),
        json!({"window": window, "index": u64::MAX}),
        json!({"window": window, "index": "0"}),
        json!({"window": window, "index": 1.5}),
        json!({"window": "1", "index": 0}),
        json!({"window": -1, "index": 0}),
        json!({"window": 1e300, "index": 0}),
        json!({"window": 987_654, "index": 0}),
        json!({"window": shows_mail, "index": 0}),
        json!({"window": [window], "index": 0}),
    ];
    for command in ["ui.openWindowAttachment", "ui.saveWindowAttachment"] {
        for p in &junk {
            let p = {
                let mut p = p.clone();
                p["path"] = json!(dir.path().join("x"));
                p
            };
            assert!(app.execute(command, p.clone()).is_err(), "{command} {p}");
        }
        assert!(app.execute(command, json!(null)).is_err() && app.execute(command, json!([1])).is_err(), "{command}");
    }
    for p in junk.iter().skip(6) {
        assert!(app.execute("ui.saveAllWindowAttachments", json!({"window": p["window"], "path": dir.path()})).is_err(), "{p}");
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn the_window_commands_are_the_owners_alone() {
    for command in WINDOW_COMMANDS {
        assert_eq!(agent::access(command), Some(Access::Never), "{command}");
        assert!(crate::UI_COMMANDS.iter().any(|c| c.0 == command && c.3.ends_with("Never for an agent")), "{command}");
    }
}

/// A message `levels` attached messages deep: each level carries the next, down to Cleo's
/// drawings, each with a boundary of its own.
fn nested(levels: usize) -> Vec<u8> {
    let mut m = DRAWINGS.to_string();
    for n in 1..=levels {
        m = format!(
            "From: Bo Brandt <bo@example.org>\r\nSubject: Level {n}\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b{n}\"\r\n\r\n--b{n}\r\nContent-Type: text/plain\r\n\r\nInside.\r\n--b{n}\r\nContent-Type: message/rfc822\r\nContent-Disposition: attachment\r\n\r\n{m}\r\n--b{n}--\r\n"
        );
    }
    m.into_bytes()
}

/// malard on #3115: a window opened from an attached message holds its message in memory, and a
/// message can carry another, and that one another: they open so many deep, and no more.
#[test]
fn attached_messages_open_in_windows_so_many_deep_and_no_more() {
    let (mut app, id, opened) = app(Attachment::new("Level 12.eml", "message/rfc822", nested(12)));
    let mut window = app.run("mail.openAttachment", json!({"id": id, "index": 0})).unwrap()["window"].as_u64().unwrap();
    for depth in 2..=crate::windows::MAX_FILE_DEPTH {
        window = app.run("ui.openWindowAttachment", json!({"window": window, "index": 0})).unwrap()["window"].as_u64().unwrap();
        assert_eq!(app.windows.file_depth(window), depth);
    }
    let e = app.run("ui.openWindowAttachment", json!({"window": window, "index": 0})).unwrap_err();
    assert!(e.contains("inside too many others"), "{e}");
    assert_eq!(file_windows(&app).len(), crate::windows::MAX_FILE_DEPTH);
    // It can still be saved, and the saved file opened from there.
    assert_eq!(app.run("ui.saveWindowAttachment", json!({"window": window, "index": 0})).unwrap()["name"], "Level 4.eml");
    assert!(opened.lock().unwrap().is_empty(), "never handed over instead");
}

/// CodeRabbit on #3115: Save All Attachments in a message-file window, its folder picked, says how
/// many files it saved, and that some may be missing from a message past the reader's limits (#3139).
#[test]
fn the_windows_save_all_says_when_files_may_be_missing() {
    let many: Vec<(&str, &str, &str)> = vec![("", "message/rfc822", DRAWINGS); 1100];
    let (mut app, id, _) = app(Attachment::new("The plans.eml", "message/rfc822", forwarded("The plans", &many)));
    let window = app.run("mail.openAttachment", json!({"id": id, "index": 0})).unwrap()["window"].as_u64().unwrap();
    let (_, message) = crate::windows::file_window(&app, &json!({"window": window})).unwrap();
    assert!(message.parts_cut);
    let (dir, answer) = (tempfile::tempdir().unwrap(), answering(&mut app));
    app.run("ui.saveAllWindowAttachments", json!({"window": window})).unwrap();
    answer.lock().unwrap().take().unwrap().send(Some(vec![dir.path().display().to_string()])).unwrap();
    let saved = crate::files::poll(&mut app).unwrap().unwrap()["saved"].as_u64().unwrap();
    assert_eq!(saved, message.listed_attachments().count() as u64);
    let said = app.status_msg.as_ref().map(|(text, _)| text.clone()).unwrap();
    assert_eq!(said, format!("Saved {saved} attachments The message has more parts than MailCraft reads: some files may be missing."));
}

/// CodeRabbit on #3115: a command that names no window is about the one in front when it is given.
/// What is asked before it is done (where to save, whether to open) stays about that window: with
/// another in front by then it is still its files, and closed meanwhile, nothing is done, though
/// another message-file window is there.
#[test]
fn what_is_asked_about_a_window_stays_about_that_window() {
    let (mut app, id, opened, behind, files) = opened_plans();
    let answer = answering(&mut app);
    let front = |app: &mut MailApp| app.run("mail.openAttachment", json!({"id": id, "index": 0})).unwrap()["window"].as_u64().unwrap();
    for (command, params, whole, saves) in [
        ("ui.saveWindowAttachment", json!({"index": files["plans.pdf"]}), false, 1),
        ("ui.saveAllWindowAttachments", json!({}), true, files.len() + 1),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = if whole { dir.path().display().to_string() } else { dir.path().join("plans.pdf").display().to_string() };
        let reply = |app: &mut MailApp| {
            answer.lock().unwrap().take().unwrap().send(Some(vec![path.clone()])).unwrap();
            crate::files::poll(app).unwrap()
        };
        let saved = || std::fs::read_dir(dir.path()).unwrap().count();
        // Closed before the answer: nothing is saved from the one behind.
        let window = front(&mut app);
        assert_eq!(app.run(command, params.clone()).unwrap()["pending"], "fileDialog");
        app.run("ui.closeWindow", json!({"window": window})).unwrap();
        let e = reply(&mut app).unwrap_err();
        assert!(e.contains("No window shows a message file"), "{command}: {e}");
        assert_eq!(saved(), 0, "{command}");
        // Answered with another in front, Cleo's, which has no files: it is this one's that are saved.
        let window = front(&mut app);
        assert_eq!(app.run(command, params.clone()).unwrap()["pending"], "fileDialog");
        let cleo = app.run("ui.openWindowAttachment", json!({"window": window, "index": files["Drawings.eml"]})).unwrap()["window"].clone();
        reply(&mut app).unwrap();
        assert_eq!(saved(), saves, "{command}");
        assert_eq!(std::fs::read(dir.path().join("plans.pdf")).unwrap(), b"%PDF-1.4 plans", "{command}");
        for opened in [cleo, json!(window)] {
            app.run("ui.closeWindow", json!({"window": opened})).unwrap();
        }
    }
    // The question before a web page opens, likewise.
    let window = front(&mut app);
    let page = json!({"index": files["plans.html"]});
    let ask = crate::dialogs::confirmation(&app, "ui.openWindowAttachment", &page).unwrap();
    assert_eq!(ask.with, json!({"confirmed": true, "window": window}));
    app.run("ui.closeWindow", json!({"window": window})).unwrap();
    let yes = json!({"index": files["plans.html"], "confirmed": true, "window": window});
    assert!(app.execute("ui.openWindowAttachment", yes).is_err());
    assert!(opened.lock().unwrap().is_empty());
    assert_eq!(file_windows(&app).iter().map(|w| w["id"].as_u64().unwrap()).collect::<Vec<_>>(), [behind]);
}
