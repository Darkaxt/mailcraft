// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A Digital signature checked away from the window's thread (#3328): no result
//! before the check has ended, and an answer for something else than what is there now let go of.
//! RFC 9216's example messages, taken for large ones by a limit of nothing.

use mailcraft_model::digital_signature::{Verdict, Why};
use mailcraft_model::{Id, Mailbox};
use serde_json::json;

use crate::Session;

const CA: &[u8] = include_bytes!("../../../smime/testdata/ca.rsa.der");
const DETACHED: &[u8] = include_bytes!("../../../smime/testdata/detached.eml");

/// 2026-11-09.
const NOW: i64 = 1_794_182_400;

fn mailbox(bytes: &[u8]) -> (Mailbox, Id) {
    let mut mb = Mailbox::with_local_account("Bob", "bob@smime.example");
    let mut m = mailcraft_mime_model::parse_fetched(bytes);
    m.folder = mb.inbox().unwrap();
    let id = mb.add_message(m).unwrap();
    (mb, id)
}

/// A session with one message, for which every message is a large one.
fn session(bytes: &[u8]) -> (Session, Id) {
    let (mb, id) = mailbox(bytes);
    let mut s = Session::at(mb, NOW, 0);
    s.set_trust_anchors([CA]);
    s.signature_at_once = 0;
    (s, id)
}

fn known(s: &Session, id: Id) -> Option<Verdict> {
    s.digital_signature_known(id).map(|d| d.verdict)
}

#[test]
fn a_large_message_has_no_result_until_its_check_has_ended() {
    let (mut s, id) = session(DETACHED);
    assert!(s.digital_signature_waits(id));
    let job = s.begin_signature_check(id).unwrap();
    let token = job.token;
    assert!(s.begin_signature_check(id).is_none(), "one check of it at a time");
    let checked = std::thread::spawn(move || job.check()).join().unwrap();
    assert!(s.digital_signature_waits(id));
    assert!(known(&s, id).is_none() && !s.digital_signature_checked(id));
    s.finish_signature_check(id, token, Some(checked));
    assert_eq!(known(&s, id), Some(Verdict::Verified));
    assert!(!s.digital_signature_waits(id));
    assert_eq!(s.digital_signature_part(id), Some(0));
    // The signer's certificate is kept, and that doesn't send the message to be checked again.
    assert_eq!(s.mailbox.public_keys.of("alice@smime.example").len(), 1);
    s.run("mail.flag", &json!({"id": id})).unwrap();
    assert_eq!(known(&s, id), Some(Verdict::Verified));
}

/// A check that ended without an answer isn't begun again and again.
#[test]
fn a_check_without_an_answer_is_a_signature_that_cant_be_read() {
    let (mut s, id) = session(DETACHED);
    let token = s.begin_signature_check(id).unwrap().token;
    s.finish_signature_check(id, token, None);
    let d = s.digital_signature_known(id).unwrap();
    assert_eq!((d.verdict, d.why), (Verdict::Unchecked, Some(Why::Unreadable)));
    assert!(!s.digital_signature_waits(id));
}
