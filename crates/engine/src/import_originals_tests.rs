// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Digitally signed and Encrypted mail imported into a mailbox with no room left for the bytes it
//! came as (`MAX_ORIGINALS`, #3366): an Encrypted message could never be opened again, so it is
//! left out and counted; a signed one comes in, and the answer says its signature can't be checked.

use mailcraft_model::{ContentRef, Id, MAX_ORIGINALS, Message, Original};
use serde_json::{Value, json};

use crate::Session;
use crate::decrypt::Decryption;
use crate::decrypt_tests::{pgp_mime, smime};
use crate::import_pst_memory_tests::{Temp, now};

const INLINE: &str = "From: alice@example.org\r\nSubject: Inline\r\nContent-Type: text/plain\r\n\r\n-----BEGIN PGP MESSAGE-----\r\n\r\nwQ0DAQIDBAUGBwgBAAj/0ikBAQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyAhIiMkJSYnKA==\r\n-----END PGP MESSAGE-----\r\n";

fn encrypted() -> [Vec<u8>; 3] {
    [smime("alice@smime.example", "Vault"), pgp_mime("alice@example.org"), INLINE.into()]
}

fn mbox(messages: &[&[u8]]) -> Vec<u8> {
    messages.iter().flat_map(|m| [b"From a@example.org Mon Oct 12 10:00:00 2026\n", *m, b"\n"].concat()).collect()
}

/// A mailbox kept in a file in `dir`, whose originals leave room for `room` bytes more, and the
/// message that takes the rest (its bytes are only named, not there).
fn nearly_full(dir: &Temp, room: usize) -> (Session, Id) {
    let mut s = Session::at(mailcraft_model::Mailbox::with_local_account("", ""), now(), 0);
    s.run("file.save", &json!({"path": dir.mailbox()})).unwrap();
    let folder = s.mailbox.inbox().unwrap();
    let kept = Some(ContentRef { sha256: [7; 32], len: MAX_ORIGINALS - room as u64 });
    let original = Some(Original { data: Default::default(), kept });
    let id = s.mailbox.add_message(Message { folder, original, ..Default::default() }).unwrap();
    (s, id)
}

/// Saved without the message `filler`, and opened again.
fn reopened(dir: &Temp, s: &mut Session, filler: Id) -> Session {
    s.mailbox.messages.remove(&filler);
    s.run("file.save", &json!({"path": dir.mailbox()})).unwrap();
    Session::at(crate::io::open_path(&dir.mailbox()).unwrap(), now(), 0)
}

/// Why an import leaves them out: what the mailbox keeps of such a message is a shell.
#[test]
fn an_encrypted_message_without_the_bytes_it_came_as_never_opens_again() {
    let dir = Temp::new("originals-shell");
    let (mut s, filler) = nearly_full(&dir, 0);
    let folder = s.mailbox.inbox().unwrap();
    for bytes in encrypted() {
        let m = Message { folder, ..mailcraft_mime_model::parse_fetched(&bytes) };
        assert!(m.has_original());
        s.mailbox.add_message(m).unwrap();
    }
    let mut back = reopened(&dir, &mut s, filler);
    let ids: Vec<Id> = back.mailbox.messages.keys().copied().collect();
    assert_eq!(ids.len(), 3);
    for id in ids {
        assert!(!matches!(back.decryption(id), Decryption::Waiting(_)) && back.begin_decrypt(id).is_none());
        assert!(back.run("mail.checkAgain", &json!({"id": id})).is_err(), "nor is there a server to ask for them");
    }
}

fn counts(r: &Value) -> (u64, u64, u64) {
    let n = |k: &str| r[k].as_u64().unwrap_or_else(|| panic!("{k} in {r}"));
    (n("messages"), n("noRoom"), n("unchecked"))
}

/// The same mail once Encrypted and once not: the copy there is room for comes in, though the other
/// came first in the file.
#[test]
fn a_copy_with_no_room_does_not_keep_out_a_later_one() {
    let dated = |m: Vec<u8>| [&b"Message-ID: <vault@example.org>\r\nDate: Mon, 12 Oct 2026 10:00:00 +0000\r\n"[..], &m].concat();
    let sealed = dated(smime("alice@smime.example", "Vault"));
    let plain = dated(b"From: alice@smime.example\r\nTo: bob@smime.example\r\nSubject: Vault\r\n\r\nIn the clear.\r\n".to_vec());
    for (room, came) in [(0, (1, 1, 0)), (1 << 20, (1, 0, 0))] {
        let dir = Temp::new("originals-copies");
        let (mut s, _) = nearly_full(&dir, room);
        let path = dir.0.join("old.mbox");
        std::fs::write(&path, mbox(&[&sealed, &plain])).unwrap();
        let r = s.run("file.import", &json!({"path": path})).unwrap();
        assert_eq!((counts(&r), r["already"].as_u64()), (came, Some(u64::from(room > 0))), "{r}");
    }
}
