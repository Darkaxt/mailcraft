// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An mbox file of any size imported by its path (#3366): read a message at a time, its content on
//! disk before the whole of it is read, put in in one go or not at all, and what didn't come in
//! said. The caps are made small, so that no test writes gigabytes.

use std::io::{BufReader, Read};
use std::sync::Arc;

use serde_json::{Value, json};

use crate::import_mbox::{Caps, Job, Progress, job, read, read_from};
use crate::import_pst_memory_tests::{Temp, noise, now};
use crate::{Session, store};

const PARTED: &str = "Content-Type: multipart/mixed; boundary=\"b\"\n\n--b\nContent-Type: text/plain; charset=utf-8\n\n";

/// Message `i` as it is in the file: a text of its own over what a mailbox file keeps inline, and
/// an attachment.
fn message(i: usize) -> String {
    let file = crate::cmd::base64_encode(&noise(i as u64, 3_000));
    format!(
        "From: Ada <ada@example.org>\nTo: bo@example.org\nSubject: Letter {i}\nMessage-ID: <letter-{i}@example.org>\nDate: Mon, 12 Oct 2026 10:00:{:02} +0000\n{PARTED}Letter {i}.\n\n>From here on it is quoted.\n{}\n--b\nContent-Type: application/octet-stream; name=\"f{i}.bin\"\nContent-Transfer-Encoding: base64\nContent-Disposition: attachment; filename=\"f{i}.bin\"\n\n{file}\n--b--\n",
        i % 60,
        "A line of the letter.\n".repeat(80),
    )
}

fn mbox(messages: impl IntoIterator<Item = usize>) -> String {
    messages.into_iter().map(|i| format!("From ada@example.org Mon Oct 12 10:00:00 2026\n{}\n", message(i))).collect()
}

/// A mailbox kept in a file in `dir`.
fn kept(dir: &Temp) -> Session {
    let mut s = Session::at(mailcraft_model::Mailbox::with_local_account("", ""), now(), 0);
    s.run("file.save", &json!({"path": dir.mailbox()})).unwrap();
    s
}

fn write(dir: &Temp, text: &str) -> String {
    let path = dir.0.join("old.mbox");
    std::fs::write(&path, text).unwrap();
    path.display().to_string()
}

fn small(caps: &mut Caps) {
    caps.held = 10_000;
}

fn staged(s: &mut Session, job: Job) -> Result<Value, String> {
    s.staged_mbox = Some(read(job, &Progress::default()).map_err(|e| e.to_string())?);
    s.run("file.import", &json!({"staged": true})).map_err(|e| e.to_string())
}

fn subjects(s: &Session) -> Vec<String> {
    s.mailbox.messages.values().map(|m| m.subject.clone()).collect()
}

#[test]
fn what_is_over_a_cap_is_left_out_and_said_and_the_file_again_brings_the_rest() {
    let dir = Temp::new("mbox-caps");
    let big = format!("From x@example.org Mon Oct 12 10:00:00 2026\nSubject: Big\nMessage-ID: <big@example.org>\n\n{}\n\n", "x".repeat(50_000));
    let path = write(&dir, &format!("{}{big}{}", mbox(0..2), mbox(2..9)));
    let mut s = kept(&dir);
    let capped = |s: &Session| {
        job(s, &path, &path, None).unwrap().with_caps(|c| {
            small(c);
            (c.message, c.messages) = (20_000, 5);
        })
    };
    let first = capped(&s);
    let r = staged(&mut s, first).unwrap();
    assert_eq!(
        (r["messages"].as_u64(), r["tooLarge"].as_u64(), r["notRead"].as_u64(), r["stoppedAfter"].as_u64()),
        (Some(5), Some(1), Some(4), Some(5))
    );
    assert_eq!(subjects(&s), (0..5).map(|i| format!("Letter {i}")).collect::<Vec<_>>(), "the neighbours of the one left out are here");
    let again = capped(&s);
    let r = staged(&mut s, again).unwrap();
    assert_eq!((r["messages"].as_u64(), r["already"].as_u64(), r["notRead"].as_u64()), (Some(4), Some(5), Some(0)));
    assert!(r["stoppedAfter"].is_null());
    assert_eq!(subjects(&s), (0..9).map(|i| format!("Letter {i}")).collect::<Vec<_>>());
}

/// Does something to the file at `path` once `after` bytes of `text` have been read.
struct Meddled<'a, F: FnMut()> {
    text: &'a [u8],
    after: usize,
    then: Option<F>,
}

impl<F: FnMut()> Read for Meddled<'_, F> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.after == 0
            && let Some(mut then) = self.then.take()
        {
            then();
            return Err(std::io::Error::other("the drive went"));
        }
        let n = self.text.len().min(buf.len()).min(self.after.max(1));
        buf[..n].copy_from_slice(&self.text[..n]);
        self.text = &self.text[n..];
        self.after = self.after.saturating_sub(n);
        Ok(n)
    }
}

#[test]
fn an_error_or_a_cancel_part_way_changes_nothing() {
    let dir = Temp::new("mbox-error");
    let text = mbox(0..20);
    let path = write(&dir, &text);
    let s = kept(&dir);
    let new = || job(&s, &path, &path, None).unwrap().with_caps(small);
    let half = text.len() / 2;
    let on_disk = std::cell::Cell::new(0);
    let look = || on_disk.set(dir.blobs());
    let e = read_from(BufReader::new(Meddled { text: text.as_bytes(), after: half, then: Some(look) }), new(), &Progress::default());
    assert!(e.err().unwrap().to_string().contains("the drive went"));
    assert!(on_disk.get() > 0, "content had gone to disk by then");
    assert_eq!(dir.blobs(), 0, "and is taken away again");
    let progress = Progress::default();
    let cancel = Meddled { text: text.as_bytes(), after: half, then: Some(|| progress.cancel()) };
    assert_eq!(read_from(BufReader::new(cancel), new(), &progress).err().unwrap().to_string(), "cancelled");
    assert_eq!(dir.blobs(), 0);
    let cancelled = Progress::default();
    cancelled.cancel();
    assert_eq!(read(new(), &cancelled).err().unwrap().to_string(), "cancelled");
    assert!(s.mailbox.messages.is_empty());
}

#[test]
fn a_mailbox_moved_meanwhile_takes_nothing_in() {
    let dir = Temp::new("mbox-moved");
    let path = write(&dir, &mbox(0..5));
    let mut s = kept(&dir);
    let job = job(&s, &path, &path, None).unwrap().with_caps(small);
    let progress = Arc::new(Progress::default());
    s.mbox_reading = Arc::downgrade(&progress);
    let e = s.run("file.save", &json!({"path": dir.0.join("elsewhere.mailcraft")})).unwrap_err().to_string();
    assert!(e.contains("being imported"), "{e}");
    let read = read(job, &progress).unwrap();
    drop(progress);
    s.run("file.save", &json!({"path": dir.0.join("elsewhere.mailcraft")})).unwrap();
    s.staged_mbox = Some(read);
    let e = s.run("file.import", &json!({"staged": true})).unwrap_err().to_string();
    assert!(e.contains("moved to another file"), "{e}");
    assert!(s.mailbox.messages.is_empty());
}

#[test]
fn an_encrypted_mailbox_gets_its_content_encrypted() {
    use store::{convert, seal};
    let dir = Temp::new("mbox-sealed");
    drop(kept(&dir));
    let (id, key) = (seal::MailboxId::random().unwrap(), seal::MailboxKey::random().unwrap());
    convert::encrypt(&dir.mailbox(), id, &key, &convert::Agreed::default(), &convert::ConvertProgress::default()).unwrap();
    let mut s = Session::at(store::open(&dir.mailbox()).unwrap().mailbox, now(), 0);
    s.path = Some(dir.mailbox());
    let path = write(&dir, &mbox(0..10));
    let job = job(&s, &path, &path, None).unwrap().with_caps(small);
    staged(&mut s, job).unwrap();
    std::fs::remove_file(&path).unwrap();
    let ids: Vec<_> = s.mailbox.messages.keys().copied().collect();
    for (i, id) in ids.iter().enumerate() {
        assert_eq!(*s.loaded_message(*id).unwrap().attachments[0].data, noise(i as u64, 3_000));
    }
    let mut dirs = vec![dir.0.clone()];
    let mut files = 0;
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.file_type().unwrap().is_dir() {
                dirs.push(e.path());
                continue;
            }
            files += 1;
            let bytes = std::fs::read(e.path()).unwrap();
            assert!(!bytes.windows(20).any(|w| w == b"A line of the letter"), "{} is in the clear", e.path().display());
        }
    }
    assert!(files > 20, "each text and each attachment");
}

/// Content that was there before a reading, though nothing this program knows of names it, is not
/// the reading's to take away.
#[test]
fn content_that_was_there_before_a_reading_stays() {
    let dir = Temp::new("mbox-there");
    let path = write(&dir, &mbox(0..20));
    let s = kept(&dir);
    let new = || read(job(&s, &path, &path, None).unwrap().with_caps(small), &Progress::default()).unwrap();
    let earlier = new();
    let written = earlier.written.as_ref().unwrap();
    earlier.messages.iter().for_each(|m| written.comes_in(m));
    written.keep();
    drop(earlier);
    store::end_session_for_test(&dir.mailbox());
    let there = dir.blobs();
    assert!(there > 0);
    drop(new());
    assert_eq!(dir.blobs(), there);
}
