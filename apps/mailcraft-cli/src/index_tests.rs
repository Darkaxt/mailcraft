// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Finite offline mode reuses the actual maintained index; no CLI child, live
//! mailbox, account sign-in, GUI or server is started by these unit workflows.

use mailcraft_model::{Body, Mailbox, Message};

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).into()).collect()
}

#[test]
fn offline_index_mode_requires_an_explicit_file() {
    let error = super::run(&args(&["run", "--index", "--sample"])).unwrap_err().to_string();
    assert!(error.contains("--index requires an explicit offline --file"));
}

#[test]
fn finite_offline_commands_persist_the_index_and_observe_original_completion() {
    let scratch = tempfile::tempdir().unwrap();
    let path = scratch.path().join("offline.mailcraft");
    let mut mailbox = Mailbox::with_local_account("Avery", "avery@example.org");
    let folder = mailbox.inbox().unwrap();
    mailbox
        .add_message(Message {
            folder,
            account: mailbox.accounts[0].id,
            subject: "Offline source".into(),
            body: Body { text: "PersistedCobalt".into(), html: None },
            ..Default::default()
        })
        .unwrap();
    mailcraft_engine::store::save(&path, &mailbox).unwrap();
    super::run(&args(&[
        "run",
        "--file",
        path.to_str().unwrap(),
        "--index",
        "--cmd",
        "view.search={\"query\":\"PersistedCobalt\"}",
        "--cmd",
        "mail.list={\"limit\":10}",
    ]))
    .unwrap();
    let index = mailcraft_engine::store::content_index_file(&path);
    assert!(index.is_file());
    let mut session = mailcraft_engine::Session::new(mailcraft_engine::store::open(&path).unwrap().mailbox);
    session.path = Some(path);
    session.index_words = true;
    session.view.search = "PersistedCobalt".into();
    session.wait_for_word_index();
    assert_eq!(session.rows().len(), 1);
    assert!(session.content_index_status()["complete"].as_bool().unwrap());
}

#[test]
fn an_index_isnt_written_beside_a_mailbox_another_program_holds() {
    let scratch = tempfile::tempdir().unwrap();
    let (free, held) = (scratch.path().join("free.mailcraft"), scratch.path().join("held.mailcraft"));
    for path in [&free, &held] {
        mailcraft_engine::store::save(path, &Mailbox::with_local_account("Avery", "avery@example.org")).unwrap();
    }
    let _window = mailcraft_engine::mailbox_lock::lock(&held).unwrap().unwrap();
    assert!(super::run(&args(&["run", "--file", held.to_str().unwrap(), "--index"])).is_err());
    let open = format!("file.open={}", serde_json::json!({"path": held}));
    assert!(super::run(&args(&["run", "--file", free.to_str().unwrap(), "--index", "--cmd", &open])).is_err());
    // Nor one that can't be locked.
    let unlocked = scratch.path().join("unlocked.mailcraft");
    std::fs::copy(&free, &unlocked).unwrap();
    std::fs::remove_file(mailcraft_engine::mailbox_lock::lock_path(&unlocked)).ok();
    std::fs::create_dir(mailcraft_engine::mailbox_lock::lock_path(&unlocked)).unwrap();
    assert!(super::run(&args(&["run", "--file", unlocked.to_str().unwrap(), "--index"])).is_err());
    // Nor one that the mailbox would be saved to on the way.
    let before = std::fs::read(&unlocked).unwrap();
    let save = format!("file.saveAs={}", serde_json::json!({"path": unlocked}));
    assert!(super::run(&args(&["run", "--file", free.to_str().unwrap(), "--index", "--cmd", &save])).is_err());
    assert_eq!(std::fs::read(&unlocked).unwrap(), before);
    for path in [&free, &held, &unlocked] {
        assert!(!mailcraft_engine::store::content_index_file(path).exists());
    }
}
