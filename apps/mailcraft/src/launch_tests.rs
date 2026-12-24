// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mailcraft_model::{Address, Message};

use super::*;

/// A folder of its own under the system's temporary one, removed when the test is over.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("mailcraft-launch-{}-{name}", std::process::id()));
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

fn mailbox(n: usize) -> Mailbox {
    let mut mb = Mailbox::with_local_account("Avery Quinn", "avery@example.org");
    let inbox = mb.inbox().unwrap();
    for i in 0..n {
        let m = Message {
            folder: inbox,
            subject: format!("Note {i}"),
            from: Address::new("Blake Rivera", "blake@example.org"),
            date: 1_700_000_000 + i as i64,
            ..Default::default()
        };
        mb.add_message(m).unwrap();
    }
    mb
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
fn a_mailbox_file_opens_on_its_thread_and_counts_what_it_reads_and_writes_nothing() {
    let tmp = Temp::new("good");
    let file = tmp.0.join("mailbox.mailcraft");
    mailcraft_engine::store::save(&file, &mailbox(6)).unwrap();
    let before = everything(&tmp.0);
    let progress = Arc::new(OpenProgress::default());
    let (path, counted) = (file.clone(), progress.clone());
    let rx = start(move || first_mailbox(false, Some(path), &counted, false, None, None), || {});
    let arrival = rx.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(arrival.trouble, None);
    assert_eq!(arrival.path.as_deref(), Some(file.as_path()));
    assert_eq!(arrival.mailbox.messages.len(), 6);
    let len = std::fs::metadata(&file).unwrap().len();
    assert_eq!((progress.read(), progress.total()), (len, len));
    // Opening only reads: the window closed meanwhile would leave the file as it was.
    drop(arrival);
    assert_eq!(everything(&tmp.0), before);
}

#[test]
fn a_file_that_isnt_a_mailbox_says_why_and_is_kept_nowhere() {
    let tmp = Temp::new("bad");
    let file = tmp.0.join("mailbox.mailcraft");
    std::fs::write(&file, b"{ this is not a mailbox").unwrap();
    let arrival = first_mailbox(false, Some(file.clone()), &OpenProgress::default(), false, None, None);
    match &arrival.trouble {
        Some(Trouble::Unreadable(why)) => assert!(why.contains("isn't a MailCraft mailbox"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(arrival.path.is_none());
    assert_eq!(std::fs::read(&file).unwrap(), b"{ this is not a mailbox");
}

/// A credential store in memory.
#[derive(Default)]
struct Store(std::sync::Mutex<std::collections::HashMap<String, String>>);

impl mailcraft_host::SecretStore for Store {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, secret: &str) -> Result<(), mailcraft_host::SecretError> {
        self.0.lock().unwrap().insert(key.into(), secret.into());
        Ok(())
    }
    fn delete(&self, key: &str) {
        self.0.lock().unwrap().remove(key);
    }
}

#[test]
fn an_encrypted_mailbox_without_its_key_is_kept_nowhere_and_opens_with_the_recovery_key() {
    use mailcraft_engine::store::{self, convert, seal};
    let tmp = Temp::new("encrypted");
    let file = tmp.0.join("mailbox.mailcraft");
    let mut mb = mailcraft_model::Mailbox::with_local_account("Avery Quinn", "avery@example.org");
    let folder = mb.inbox().unwrap();
    mb.add_message(mailcraft_model::Message { folder, subject: "Hello".into(), ..Default::default() }).unwrap();
    store::save(&file, &mb).unwrap();
    let (id, key) = (seal::MailboxId::random().unwrap(), seal::MailboxKey::random().unwrap());
    convert::encrypt(&file, id, &key, &Default::default(), &Default::default()).unwrap();
    store::lock_again(&file).unwrap();
    let before = everything(&tmp.0);
    let keys: std::sync::Arc<dyn mailcraft_host::SecretStore> = std::sync::Arc::new(Store::default());
    let start = |keys: Option<&_>, typed: Option<&str>| {
        first_mailbox(false, Some(file.clone()), &OpenProgress::default(), false, keys, typed.map(|t| zeroize::Zeroizing::new(t.to_string())))
    };
    // No store, a store without the key, a store that holds nonsense, a wrong key, no key at all.
    let wrong = seal::MailboxKey::random().unwrap().recovery();
    for (keys, typed) in [(None, None), (Some(&keys), None), (Some(&keys), Some(wrong.as_str())), (Some(&keys), Some("nonsense"))] {
        let arrival = start(keys, typed);
        assert!(matches!(&arrival.trouble, Some(Trouble::Locked(_))), "{:?}", arrival.trouble);
        assert!(arrival.path.is_none() && arrival.mailbox.messages.is_empty(), "an empty mailbox that is kept nowhere");
        assert_eq!(everything(&tmp.0), before);
    }
    assert!(keys.get(&mailcraft_host::mailbox_keys::entry(&id)).is_none(), "a wrong key isn't kept");
    let arrival = start(Some(&keys), Some(&key.recovery()));
    assert_eq!((arrival.trouble, arrival.mailbox.messages.len()), (None, 1));
    assert_eq!(arrival.path.as_deref(), Some(file.as_path()));
    // From then on the store has it.
    store::lock_again(&file).unwrap();
    assert_eq!(start(Some(&keys), None).mailbox.messages.len(), 1);
}

/// Its encrypted content without its file, or beside one in the clear, is no first start.
#[test]
fn an_encrypted_mailbox_whose_file_is_gone_is_not_begun_anew() {
    let tmp = Temp::new("sealed-gone");
    let file = tmp.0.join("mailbox.mailcraft");
    std::fs::create_dir_all(tmp.0.join("mailbox.mailcraft.sealed/ab")).unwrap();
    std::fs::write(tmp.0.join("mailbox.mailcraft.sealed/ab").join(format!("ab{}", "0".repeat(62))), "x").unwrap();
    let start = || first_mailbox(false, Some(file.clone()), &OpenProgress::default(), false, None, None);
    let arrival = start();
    assert_eq!(arrival.trouble, Some(Trouble::PlainHere(file.clone())));
    assert!(arrival.path.is_none() && !file.exists());
    mailcraft_engine::store::convert::accept_plain(&file);
    assert_eq!(start().path.as_deref(), Some(file.as_path()));
}

#[test]
fn a_mailbox_not_there_yet_starts_empty_where_it_will_be_kept() {
    let tmp = Temp::new("new");
    let file = tmp.0.join("mailbox.mailcraft");
    let arrival = first_mailbox(false, Some(file.clone()), &OpenProgress::default(), false, None, None);
    assert_eq!(arrival.trouble, None);
    assert_eq!(arrival.path.as_deref(), Some(file.as_path()));
    assert!(!file.exists());
}

#[test]
fn headless_start_keeps_large_bodies_on_disk_while_desktop_start_warms_inbox_rows() {
    let tmp = Temp::new("headless-lazy");
    let file = tmp.0.join("mailbox.mailcraft");
    let mut original = mailbox(3);
    for message in original.messages.values_mut() {
        Arc::make_mut(message).body.text = "An offline message for on-demand reading. ".repeat(128);
    }
    mailcraft_engine::store::save(&file, &original).unwrap();
    let before = everything(&tmp.0);
    let headless = first_mailbox(false, Some(file.clone()), &OpenProgress::default(), true, None, None);
    assert_eq!(headless.trouble, None);
    assert!(headless.mailbox.messages.values().all(|m| m.body_is_kept()));
    let desktop = first_mailbox(false, Some(file), &OpenProgress::default(), false, None, None);
    assert_eq!(desktop.trouble, None);
    assert!(desktop.mailbox.messages.values().all(|m| !m.body_is_kept() && !m.body.text.is_empty()));
    assert_eq!(everything(&tmp.0), before);
}

/// A mailbox file whose presence can't be told is no first start: nothing is kept in its place,
/// so nothing can be saved over it (#1425). (A file standing where its folder should be makes
/// the look fail on Unix; Windows says "not found" for that.)
#[cfg(unix)]
#[test]
fn a_mailbox_that_cant_be_looked_at_is_never_taken_for_a_first_start() {
    let tmp = Temp::new("cant-look");
    let not_a_folder = tmp.0.join("settings");
    std::fs::write(&not_a_folder, b"a file, not a folder").unwrap();
    let path = not_a_folder.join("mailbox.mailcraft");
    let arrival = first_mailbox(false, Some(path), &OpenProgress::default(), false, None, None);
    assert!(arrival.path.is_none(), "an empty mailbox is never kept where the real one may be");
    assert!(matches!(arrival.trouble, Some(Trouble::Unreadable(_))), "the owner is told: {:?}", arrival.trouble);
    // Nothing was written or made.
    assert_eq!(std::fs::read(&not_a_folder).unwrap(), b"a file, not a folder");
}
