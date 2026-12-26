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

#[test]
fn scans_that_cant_be_written_again_stop_the_change_and_stay() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mailbox.mailcraft");
    mailbox(&path);
    write_scans(&path, SCANNED).unwrap();
    let before = fs::read(&path).unwrap();
    let in_the_way = beside(&path, SEALED_SCANS);
    fs::create_dir(&in_the_way).unwrap();
    assert!(turn_on(&path).is_err());
    assert_eq!((fs::read(&path).unwrap(), read_scans(&path).as_deref()), (before, Some(SCANNED)));
    assert!(left_behind(&path).is_empty(), "nothing of the other form stays");
    fs::remove_dir(&in_the_way).unwrap();
    turn_on(&path).unwrap();
    assert_eq!(read_scans(&path).as_deref(), Some(SCANNED));
}

/// What `change` leaves when the power goes at its `step`.
fn cut_short(step: u32, change: impl FnOnce() -> Result<convert::Converted, Refused>) {
    convert::STOP_AT.set(step);
    let done = change();
    convert::STOP_AT.set(0);
    assert!(matches!(done, Err(Refused::Why(why)) if why == convert::STOPPED), "it stops there, and for nothing else");
    crate::store::clear_cache();
}

#[test]
fn scans_outlive_a_change_cut_short_right_after_the_switch() {
    // (A mailbox each: this process still knows the file of one whose change was cut short as it was.)
    for turned_off in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mailbox.mailcraft");
        mailbox(&path);
        write_scans(&path, SCANNED).unwrap();
        if turned_off {
            turn_on(&path).unwrap();
            cut_short(10, || decrypt(&path, &Lost::default(), &ConvertProgress::default()));
        } else {
            cut_short(10, || turn_on(&path));
        }
        assert_eq!(read_scans(&path).as_deref(), Some(SCANNED));
        assert_eq!(convert::remove_left(&path).unwrap(), Vec::<PathBuf>::new());
        assert_eq!(read_scans(&path).as_deref(), Some(SCANNED));
        assert_eq!((beside(&path, SCANS).exists(), beside(&path, SEALED_SCANS).exists()), (turned_off, !turned_off));
    }
}

#[test]
fn a_database_that_isnt_ours_stays_and_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mailbox.mailcraft");
    mailbox(&path);
    let foreign = beside(&path, INDEX);
    rusqlite::Connection::open(&foreign).unwrap().execute_batch("CREATE TABLE keep(x); PRAGMA user_version=1;").unwrap();
    let whole = fs::read(&foreign).unwrap();
    let done = turn_on(&path).unwrap();
    assert_eq!((&done.left, in_the_clear(&path)), (&vec![foreign.clone()], vec![foreign.clone()]));
    assert!(left_behind(&path).is_empty(), "and it is in the way of nothing");
    decrypt(&path, &Lost::default(), &ConvertProgress::default()).unwrap();
    assert_eq!(fs::read(&foreign).unwrap(), whole);
}

#[test]
fn a_write_of_scans_cut_short_leaves_nothing_readable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mailbox.mailcraft");
    mailbox(&path);
    let half = dir.path().join("mailbox.mailcraft.scans.json.1234-0abc-5.tmp");
    fs::write(&half, SCANNED).unwrap();
    assert_eq!(turn_on(&path).unwrap().left, Vec::<PathBuf>::new());
    assert!(!half.exists());
    // One that comes later (from a copy put back, say) is told.
    fs::write(&half, SCANNED).unwrap();
    assert_eq!(in_the_clear(&path), [half]);
}

#[cfg(unix)]
#[test]
fn a_write_of_scans_cut_short_beside_a_link_is_found_too() {
    let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (path, link) = (dir.path().join("mailbox.mailcraft"), other.path().join("mail.mailcraft"));
    mailbox(&path);
    std::os::unix::fs::symlink(&path, &link).unwrap();
    write_scans(&link, SCANNED).unwrap();
    let half = other.path().join("mail.mailcraft.scans.json.1234-0abc-5.tmp");
    fs::write(&half, SCANNED).unwrap();
    assert_eq!(turn_on(&link).unwrap().left, Vec::<PathBuf>::new());
    assert!(!half.exists() && !beside(&link, SCANS).exists());
    assert_eq!(read_scans(&link).as_deref(), Some(SCANNED));
}

#[test]
fn scans_a_conversion_didnt_write_outlive_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mailbox.mailcraft");
    mailbox(&path);
    write_scans(&path, SCANNED).unwrap();
    turn_on(&path).unwrap();
    // Put back from a copy, say, and then a change that fails after it began.
    let put_back: &[u8] = br#"{"version":1,"scans":{"older":{}}}"#;
    fs::write(beside(&path, SCANS), put_back).unwrap();
    cut_short(6, || decrypt(&path, &Lost::default(), &ConvertProgress::default()));
    assert_eq!(convert::remove_left(&path).unwrap(), Vec::<PathBuf>::new());
    let told = in_the_clear(&path);
    assert_eq!(told.iter().map(|p| fs::read(p).unwrap()).collect::<Vec<_>>(), [put_back]);
    assert_eq!(read_scans(&path).as_deref(), Some(SCANNED));
    decrypt(&path, &Lost::default(), &ConvertProgress::default()).unwrap();
    assert_eq!((read_scans(&path).as_deref(), fs::read(&told[0]).unwrap().as_slice()), (Some(SCANNED), put_back));
}

#[test]
fn a_write_of_scans_under_the_name_in_another_case_is_found_where_that_is_one_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mailbox.mailcraft");
    mailbox(&path);
    let half = dir.path().join("MailBox.mailcraft.scans.json.1234-0abc-5.tmp");
    fs::write(&half, SCANNED).unwrap();
    let one_name = dir.path().join("MailBox.mailcraft").exists();
    turn_on(&path).unwrap();
    assert_eq!(half.exists(), !one_name);
}

#[test]
fn scans_are_written_once_for_two_spellings_of_one_place() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mailbox.mailcraft");
    mailbox(&path);
    write_scans(&path, SCANNED).unwrap();
    // The same mailbox as a link it was opened through before, spelled in another way.
    fs::create_dir(dir.path().join("sub")).unwrap();
    let again = dir.path().join("sub").join("..").join("mailbox.mailcraft");
    let mut made = vec![];
    let key = MailboxKey::random().unwrap();
    let vault = Vault::new(MailboxId::random().unwrap(), &key).unwrap();
    stage_scans(&path, None, Some(&vault), &mut made).unwrap();
    stage_scans(&again, None, Some(&vault), &mut made).unwrap();
    assert_eq!(made, [beside(&path, SEALED_SCANS)]);
    // One that this didn't write is never written over.
    assert!(stage_scans(&path, None, Some(&vault), &mut Vec::new()).is_err());
}
