// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A mailbox with compressed content, a content index and attachment scans, encrypted and decrypted.

use mailcraft_model::{Body, FolderKind, Id, Mailbox, Message};

use super::*;
use crate::store::convert::{Agreed, ConvertProgress, Lost, Refused, decrypt, encrypt, in_the_clear, left_behind};
use crate::store::seal::{MailboxId, MailboxKey};
use crate::{Scope, Session};

const WORD: &str = "zebracorn";
const SCANNED: &[u8] = br#"{"version":1,"scans":{"zebracorn":{}}}"#;

/// A saved mailbox with one message whose text is kept compressed beside it; the message.
fn mailbox(path: &Path) -> Id {
    crate::store::compress_under_test(path);
    let mut mailbox = Mailbox::with_local_account("Avery", "avery@example.org");
    let account = mailbox.accounts[0].id;
    let folder = mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let text = format!("The figures of the {WORD} are here. ").repeat(300);
    let message = Message { account, folder, subject: "Figures".into(), body: Body { text, html: None }, ..Default::default() };
    let id = mailbox.add_message(message).unwrap();
    crate::store::save(path, &mailbox).unwrap();
    id
}

fn open(path: &Path) -> Session {
    crate::store::clear_cache();
    let mailbox = crate::store::with_budget(1, || crate::store::open(path)).unwrap().mailbox;
    let mut session = Session::new(mailbox);
    session.path = Some(path.to_path_buf());
    session.index_words = true;
    session
}

fn found(session: &mut Session) -> Vec<Id> {
    session.view.scope = Scope::Everywhere;
    session.view.search = WORD.into();
    session.wait_for_word_index();
    session.rows().iter().map(|row| row.id).collect()
}

/// Every file under `dir`.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() { out.extend(files(&path)) } else { out.push(path) }
    }
    out
}

/// The files under `dir` that say the word as it is.
fn telling(dir: &Path) -> Vec<PathBuf> {
    let says = |bytes: &[u8]| bytes.windows(WORD.len()).any(|w| w.eq_ignore_ascii_case(WORD.as_bytes()));
    files(dir).into_iter().filter(|p| says(&fs::read(p).unwrap_or_default())).collect()
}

fn compressed(dir: &Path) -> Vec<PathBuf> {
    files(dir).into_iter().filter(|p| p.extension().is_some_and(|e| e == "z")).collect()
}

fn turn_on(path: &Path) -> Result<convert::Converted, Refused> {
    encrypt(path, MailboxId::random().unwrap(), &MailboxKey::random().unwrap(), &Agreed::default(), &ConvertProgress::default())
}

#[test]
fn the_sqlite_linked_is_the_one_the_bindings_are_of() {
    assert_eq!(rusqlite::version(), mailcraft_sqlite::SQLITE);
    assert_eq!(rusqlite::ffi::SQLITE_VERSION.to_str(), Ok(mailcraft_sqlite::SQLITE));
}

#[test]
fn an_encrypted_mailbox_leaves_nothing_readable_and_is_still_searched_by_its_index() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mailbox.mailcraft");
    let id = mailbox(&path);
    assert_eq!(compressed(dir.path()).len(), 1, "the message's text is kept compressed");
    write_scans(&path, SCANNED).unwrap();
    let mut session = open(&path);
    assert_eq!(found(&mut session), [id]);
    let plain_index = content_index_file(&path);
    // (While it is open, its words may still be in its log alone.)
    let of_index = |p: &PathBuf| p.to_string_lossy().starts_with(&*plain_index.to_string_lossy());
    assert!(telling(dir.path()).iter().any(of_index));

    session.pause_content_index(true);
    let done = turn_on(&path).unwrap();
    session.pause_content_index(false);
    assert_eq!((done.missing, done.left), (0, Vec::new()));
    assert!(!plain_index.exists() && compressed(dir.path()).is_empty());
    let index = content_index_file(&path);
    assert_ne!(index, plain_index);
    assert_eq!(found(&mut session), [id], "its text was read from the encrypted folder");
    assert_eq!(session.word_index(), crate::WordIndex::Complete);
    assert!(index.exists());
    assert_eq!(read_scans(&path).as_deref(), Some(SCANNED));
    assert_eq!(telling(dir.path()), Vec::<PathBuf>::new(), "with the index open, its log beside it");
    drop(session);
    assert_eq!(telling(dir.path()), Vec::<PathBuf>::new());
    assert_eq!((in_the_clear(&path), left_behind(&path)), (Vec::new(), Vec::new()));

    // Opened again, the index is the one that was made.
    let mut session = open(&path);
    assert_eq!(found(&mut session), [id]);
    session.pause_content_index(true);
    let done = decrypt(&path, &Lost::default(), &ConvertProgress::default()).unwrap();
    session.pause_content_index(false);
    assert_eq!((done.missing, done.left), (0, Vec::new()));
    assert!(!index.exists());
    assert_eq!(read_scans(&path).as_deref(), Some(SCANNED));
    assert_eq!(found(&mut session), [id]);
    assert!(plain_index.exists());
}

#[test]
fn an_encrypted_index_of_another_key_is_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mailbox.mailcraft");
    let id = mailbox(&path);
    turn_on(&path).unwrap();
    fs::write(content_index_file(&path), [0x5a; 8192]).unwrap();
    let mut session = open(&path);
    assert_eq!(found(&mut session), [id]);
    assert_eq!(session.word_index(), crate::WordIndex::Complete);
}

#[test]
fn damaged_compressed_content_stops_the_change_and_nothing_goes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mailbox.mailcraft");
    mailbox(&path);
    let kept = compressed(dir.path()).remove(0);
    let whole = fs::read(&kept).unwrap();
    fs::write(&kept, whole.get(..whole.len() / 2).unwrap()).unwrap();
    let before = fs::read(&path).unwrap();
    let Err(Refused::Missing(lost)) = turn_on(&path) else { panic!("it went on without the message's text") };
    assert_eq!(lost.count(), 1);
    assert!(kept.exists());
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(left_behind(&path).is_empty(), "the encrypted folder is gone again");
    // Whole again, it is encrypted with all it has.
    fs::write(&kept, &whole).unwrap();
    assert_eq!(turn_on(&path).unwrap().missing, 0);
}
