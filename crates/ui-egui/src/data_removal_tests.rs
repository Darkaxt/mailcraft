// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Remove MailCraft's data from this computer (#177): what the window does, with a fake host and
//! a fake credential store.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mailcraft_engine::Session;

use super::*;
use crate::{SecretStore, Services};

const NOW: i64 = 1_791_993_600;

/// The system's store, in memory.
#[derive(Clone, Default)]
pub(super) struct Store(pub(super) Arc<Mutex<HashMap<String, String>>>);

impl SecretStore for Store {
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

/// A host that removes nothing and says what it was asked, and answers what it is told.
#[derive(Clone, Default)]
pub(super) struct Host {
    pub(super) asked: Arc<Mutex<Vec<Option<PathBuf>>>>,
    pub(super) answer: Arc<Mutex<WipeReport>>,
}

impl DataWipe for Host {
    fn erase(&self, mailbox: Option<&Path>) -> WipeReport {
        self.asked.lock().unwrap().push(mailbox.map(Path::to_path_buf));
        self.answer.lock().unwrap().clone()
    }
}

/// Frames until the files are gone (by hand they go on a thread of their own).
pub(super) fn finish(a: &mut MailApp) {
    let waited = std::time::Instant::now();
    while a.data_removal.is_some() {
        assert!(waited.elapsed() < std::time::Duration::from_secs(10), "the removal never finished");
        a.poll_data_removal();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

pub(super) fn app(host: &Host, store: &Store) -> MailApp {
    let mut a = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    a.autosave = false;
    a.services.data_wipe = Some(Box::new(host.clone()));
    a.services.secrets = Some(std::sync::Arc::new(store.clone()));
    a
}

#[test]
fn by_hand_it_asks_first_and_a_script_is_never_asked() {
    let (host, store) = (Host::default(), Store::default());
    let mut a = app(&host, &store);
    assert_eq!(a.run("ui.removeAllData", json!({})).unwrap()["pending"], "confirm");
    let Some(Dialog::Confirm { ask, .. }) = &a.dialog else { panic!("no question") };
    for said in [
        "every account's mail",
        "remembered in the system's credential store",
        "downloaded pictures",
        "opened attachments",
        "logs",
        "Mail on the servers is not touched",
    ] {
        assert!(ask.text.contains(said), "{said}: {}", ask.text);
    }
    assert!(host.asked.lock().unwrap().is_empty(), "removed before the answer");
    assert!(!a.data_removed);
    // The answer is the command with "confirmed".
    a.dialog = None;
    a.run("ui.removeAllData", json!({"confirmed": true})).unwrap();
    assert!(a.data_removed);
    finish(&mut a);
    assert_eq!(host.asked.lock().unwrap().len(), 1);
}

#[test]
fn waiting_mail_rules_stop_after_data_removal() {
    use mailcraft_model::{FlagStatus, Mailbox, Message, RuleWaiting, RulesWaiting};

    let mut a = app(&Host::default(), &Store::default());
    let inbox = a.session.mailbox.inbox().unwrap();
    let account = a.session.mailbox.folder(inbox).unwrap().account;
    a.execute(
        "rules.add",
        json!({"name": "Flag reminders", "conditions": [{"type": "subjectContains", "value": "Reminder"}], "actions": [{"type": "flag"}]}),
    )
    .unwrap();
    let rule = a.session.mailbox.rules[0].id;
    let waiting = |mailbox: &mut Mailbox, subject: &str| {
        let rules = RulesWaiting { folder: inbox, rules: vec![RuleWaiting { rule, delete_only: false }], deferred: true, ..Default::default() };
        mailbox
            .add_message(Message { account, folder: inbox, subject: subject.into(), rules_waiting: Some(Box::new(rules)), ..Default::default() })
            .unwrap()
    };
    a.session.rule_period = std::time::Duration::ZERO;
    let ctx = egui::Context::default();
    let before = waiting(&mut a.session.mailbox, "Reminder before removal");
    a.logic(&ctx);
    assert_eq!(a.session.mailbox.message(before).unwrap().flag, FlagStatus::Flagged);

    let after = waiting(&mut a.session.mailbox, "Reminder still waiting");
    a.execute("ui.removeAllData", json!({})).unwrap();
    assert!(a.data_removed);
    a.logic(&ctx);
    let message = a.session.mailbox.message(after).unwrap();
    assert_ne!(message.flag, FlagStatus::Flagged);
    assert!(message.rules_waiting.is_some());
}

#[test]
fn an_agent_may_never_run_it_and_nothing_is_offered_without_a_host() {
    assert_eq!(mailcraft_engine::agent::access("ui.removeAllData"), Some(mailcraft_engine::agent::Access::Never));
    let (host, store) = (Host::default(), Store::default());
    let mut a = app(&host, &store);
    a.services.data_wipe = None;
    assert!(a.run("ui.removeAllData", json!({})).is_err());
    assert!(a.dialog.is_none());
    assert!(a.execute("ui.removeAllData", json!({})).is_err());
    assert!(!a.data_removed);
}

#[test]
fn the_remembered_sign_ins_of_every_account_go_and_nothing_is_remembered_again() {
    let (host, store) = (Host::default(), Store::default());
    let mut a = app(&host, &store);
    a.execute("account.add", json!({"email": "Avery@Mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap();
    a.execute("account.add", json!({"email": "quinn@mail.example", "auth": "oauth2", "incoming": {"host": "imap.mail.example"}})).unwrap();
    store.set("password:avery@mail.example|imap=imap.mail.example:0|smtp=none", "pw").unwrap();
    store.set("refresh:quinn@mail.example|imap=imap.mail.example:0|smtp=none", "ref").unwrap();
    // Someone else's entry in the same store is none of ours.
    store.set("password:other", "x").ok();
    a.passwords.insert(7, "in memory".into());
    a.outgoing_passwords.insert(7, "in memory".into());
    a.older_passwords.insert((7, false), crate::OlderPassword { key: Default::default(), password: "in memory".into(), waits: Vec::new() });
    a.fetching.with.insert(mailcraft_engine::sync_driver::SignInFor::Owner, "in memory".into());
    a.ui.remember_sign_in = true;

    a.execute("ui.removeAllData", json!({})).unwrap();

    let left: Vec<String> = store.0.lock().unwrap().keys().filter(|k| k.contains("mail.example")).cloned().collect();
    assert!(left.is_empty(), "{left:?}");
    assert!(a.passwords.is_empty() && a.tokens.is_empty());
    assert!(a.outgoing_passwords.is_empty() && a.older_passwords.is_empty() && a.fetching.with.is_empty());
    // A Send/Receive that was still under way can't put one back.
    a.remember("password", a.account_at("avery@mail.example").map_or(0, |x| x.id), "late");
    assert!(store.get("password:avery@mail.example|imap=imap.mail.example:0|smtp=none").is_none());
    // And nothing is written on the way out.
    assert_eq!(a.save_on_exit(), Ok(()));
    assert!(a.session.path.is_none() && !a.autosave);
}

/// A store that is locked: it gives nothing back, removes nothing, and says why.
struct Locked;

impl SecretStore for Locked {
    fn get(&self, _: &str) -> Option<String> {
        None
    }
    fn set(&self, _: &str, _: &str) -> Result<(), mailcraft_host::SecretError> {
        Err(mailcraft_host::SecretError::Other("locked"))
    }
    fn delete(&self, _: &str) {}
    fn take_trouble(&self) -> Option<crate::StoreTrouble> {
        Some(crate::StoreTrouble::Locked)
    }
}

#[test]
fn an_unreachable_credential_store_is_reported_not_hidden() {
    let (host, store) = (Host::default(), Store::default());
    let mut a = app(&host, &store);
    a.services.secrets = Some(std::sync::Arc::new(Locked));
    let said = a.execute("ui.removeAllData", json!({})).unwrap();
    assert_eq!(said["failed"].as_array().unwrap().len(), 1, "{said}");
    assert!(matches!(a.dialog, Some(Dialog::Report { .. })));
}

#[test]
fn removing_an_account_forgets_its_sign_in_and_cannot_be_undone_into_its_mail() {
    let (host, store) = (Host::default(), Store::default());
    let mut a = app(&host, &store);
    let id =
        a.execute("account.add", json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    store.set("password:avery@mail.example|imap=imap.mail.example:0|smtp=none", "pw").unwrap();
    store.set("refresh:avery@mail.example|imap=imap.mail.example:0|smtp=none", "ref").unwrap();
    a.execute("account.remove", json!({"id": id})).unwrap();
    assert!(store.0.lock().unwrap().is_empty());
    assert!(!a.session.can_undo() && !a.session.can_redo());
    assert!(a.session.mailbox.account(id).is_none());
}

// ---- the review of #294 ----

/// A saver that is never idle: a save that is still running when the wait is over.
pub(super) struct Busy;

impl mailcraft_engine::io::BackgroundSave for Busy {
    fn follow(&self, _: &Path) {}
    fn submit(&self, _: &Path, _: &mailcraft_model::Mailbox, _: u64) {}
    fn reports(&self) -> Vec<mailcraft_engine::io::SaveReport> {
        Vec::new()
    }
    fn progress(&self) -> Option<mailcraft_engine::io::SaveProgress> {
        Some(Default::default())
    }
    fn flush(&self) {}
}

#[test]
fn a_save_still_running_refuses_the_removal_and_touches_nothing() {
    let (host, store) = (Host::default(), Store::default());
    let mut a = app(&host, &store);
    a.services.saver = Some(Box::new(Busy));
    a.session.path = Some(PathBuf::from("/somewhere/mailbox.mailcraft"));
    store.set("password:avery@lumen.example", "pw").unwrap();
    let refused = a.execute("ui.removeAllData", json!({}));
    assert!(refused.is_err(), "{refused:?}");
    assert!(host.asked.lock().unwrap().is_empty(), "the host removed with a save in flight");
    assert!(!a.data_removed && a.session.path.is_some());
    assert!(store.get("password:avery@lumen.example").is_some(), "a sign-in went with nothing removed");
    // It can be tried again: the same command, once the saver is idle.
    a.services.saver = None;
    assert!(a.execute("ui.removeAllData", json!({})).is_ok());
}

#[test]
fn sign_ins_go_after_the_files_and_not_before() {
    let log: Arc<Mutex<Vec<&'static str>>> = Arc::default();
    struct Ordered(Arc<Mutex<Vec<&'static str>>>);
    impl DataWipe for Ordered {
        fn erase(&self, _: Option<&Path>) -> WipeReport {
            self.0.lock().unwrap().push("files");
            WipeReport::default()
        }
    }
    struct Watching(Arc<Mutex<Vec<&'static str>>>);
    impl SecretStore for Watching {
        fn get(&self, _: &str) -> Option<String> {
            None
        }
        fn set(&self, _: &str, _: &str) -> Result<(), mailcraft_host::SecretError> {
            Ok(())
        }
        fn delete(&self, _: &str) {
            let mut log = self.0.lock().unwrap();
            if log.last() != Some(&"sign-ins") {
                log.push("sign-ins");
            }
        }
    }
    let (host, store) = (Host::default(), Store::default());
    let mut a = app(&host, &store);
    a.services.data_wipe = Some(Box::new(Ordered(log.clone())));
    a.services.secrets = Some(std::sync::Arc::new(Watching(log.clone())));
    a.execute("ui.removeAllData", json!({})).unwrap();
    assert_eq!(log.lock().unwrap().as_slice(), ["files", "sign-ins"]);
}

#[test]
fn nothing_starts_sending_or_receiving_once_the_data_is_removed() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (host, store) = (Host::default(), Store::default());
    let mut a = app(&host, &store);
    a.execute("account.add", json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap();
    let started = Arc::new(AtomicUsize::new(0));
    let seen = started.clone();
    a.services.sync = Some(Box::new(move |_| {
        seen.fetch_add(1, Ordering::SeqCst);
        std::sync::mpsc::channel().1
    }));
    a.session.driver.set_auto_sync(true);
    a.session.driver.round.queue.push_back((1, true));
    a.execute("ui.removeAllData", json!({})).unwrap();
    assert!(a.session.driver.round.queue.is_empty(), "a run was still waiting its turn");
    // Every way a run starts: the button and the command, and the timer in every frame.
    assert!(!a.enabled("ui.sync"));
    assert!(a.execute("ui.sync", json!({"password": "x"})).is_err());
    assert!(a.run("ui.sync", json!({})).is_err());
    let ctx = egui::Context::default();
    for _ in 0..3 {
        a.logic(&ctx);
    }
    assert_eq!(started.load(Ordering::SeqCst), 0, "a Send/Receive started after the removal");
}

/// Open MailCraft's data folder (#460): a host that opens nothing and notes which folder it was
/// asked to show, and fails when told to.
fn folder_host(path: impl Into<PathBuf>, fails: bool) -> (DataFolder, Arc<Mutex<Vec<PathBuf>>>) {
    let asked: Arc<Mutex<Vec<PathBuf>>> = Default::default();
    let noted = asked.clone();
    let open = Box::new(move |p: &Path| {
        noted.lock().unwrap().push(p.to_path_buf());
        if fails { Err(FolderTrouble::NoFileManager) } else { Ok(()) }
    });
    (DataFolder { path: path.into(), open }, asked)
}

/// A whole path on this platform: `at("home/ada")` is `/home/ada`, or `C:\home\ada` on Windows.
fn at(parts: &str) -> PathBuf {
    let root = if cfg!(windows) { PathBuf::from("C:\\") } else { PathBuf::from("/") };
    parts.split('/').fold(root, |path, part| path.join(part))
}

#[test]
fn the_data_folder_is_refused_without_a_host_for_an_agent_and_once_the_data_is_gone() {
    assert_eq!(mailcraft_engine::agent::access("ui.openDataFolder"), Some(mailcraft_engine::agent::Access::Never));
    let (host, store) = (Host::default(), Store::default());
    // The browser and a run that keeps nothing: no folder, so nothing is offered.
    let mut a = app(&host, &store);
    assert!(!a.enabled("ui.openDataFolder"));
    assert!(a.execute("ui.openDataFolder", json!({})).is_err());
    // A folder that isn't a whole path is never handed to the opener.
    let (folder, asked) = folder_host("relative/mailcraft", false);
    a.services.data_folder = Some(folder);
    assert!(a.execute("ui.openDataFolder", json!({})).is_err());
    assert!(asked.lock().unwrap().is_empty());
    // What the host couldn't do is said.
    let (folder, _) = folder_host(at("home/ada/.config/mailcraft"), true);
    a.services.data_folder = Some(folder);
    assert_eq!(a.execute("ui.openDataFolder", json!({})).unwrap_err(), FolderTrouble::NoFileManager.text());
    // Once the data is removed there is no folder to show.
    let (folder, asked) = folder_host(at("home/ada/.config/mailcraft"), false);
    a.services.data_folder = Some(folder);
    a.execute("ui.removeAllData", json!({})).unwrap();
    assert!(!a.enabled("ui.openDataFolder"));
    assert!(a.execute("ui.openDataFolder", json!({})).is_err());
    assert!(asked.lock().unwrap().is_empty());
}
