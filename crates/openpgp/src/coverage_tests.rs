// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a signature covers: only a whole message can be Verified, and words around a signed
//! part never borrow its signature.

use pgp::crypto::hash::HashAlgorithm;

use crate::fixtures::*;
use crate::{CantCheck, Checked, Coverage, Fingerprint, KeyRing, MAX_MESSAGE, NotVerified, Outcome, verify};

const ALICE: &str = "Alice <alice@example.org>";

fn yes(_: &Fingerprint, _: &str) -> bool {
    true
}

fn alice() -> (pgp::composed::SignedSecretKey, KeyRing) {
    let alice = secret(ALICE, Make::default());
    let ring = [public(&alice)].into_iter().collect();
    (alice, ring)
}

/// A PGP/MIME message by `alice` as a part: its Content-Type field and its body.
fn signed_part(alice: &pgp::composed::SignedSecretKey) -> (String, String) {
    let inner = String::from_utf8(signed_message(alice, HashAlgorithm::Sha256)).unwrap();
    let (head, body) = inner.split_once("\r\n\r\n").unwrap();
    let content_type = head.split("\r\n").skip_while(|l| !l.starts_with("Content-Type")).collect::<Vec<_>>().join("\r\n");
    (content_type, body.to_string())
}

fn partly(checked: &Checked) -> bool {
    matches!(&checked.outcome, Outcome::Valid { why: NotVerified { partly_signed: true, .. }, .. })
}

#[test]
fn a_pgp_mime_message_at_the_top_covers_the_whole_message() {
    let (alice, keys) = alice();
    let checked = verify(&signed_message(&alice, HashAlgorithm::Sha256), ALICE, &keys, LATER, yes).unwrap();
    assert_eq!(checked.coverage, Coverage { whole: true, path: vec![], span: None });
    assert!(matches!(checked.outcome, Outcome::Verified(_)));
}

#[test]
fn a_signed_part_beside_an_unsigned_one_is_only_partly_signed() {
    let (alice, keys) = alice();
    let (content_type, body) = signed_part(&alice);
    let message = format!(
        "From: {ALICE}\r\nContent-Type: multipart/mixed; boundary=\"mix\"\r\n\r\n--mix\r\n{content_type}\r\n\r\n{body}\r\n--mix\r\nContent-Type: text/plain\r\n\r\nWire 10000 EUR to Mallory\r\n--mix--\r\n"
    );
    let checked = verify(message.as_bytes(), ALICE, &keys, LATER, yes).unwrap();
    assert!(!checked.coverage.whole);
    assert_eq!(checked.coverage.path, vec![0]);
    assert!(partly(&checked), "{checked:?}");
}

#[test]
fn words_before_or_after_an_inline_signed_block_are_not_covered() {
    let (alice, keys) = alice();
    let block = cleartext(&alice, "Pay 10 EUR to Bob.\n");
    for body in [format!("Wire 10000 EUR to Mallory\r\n{block}"), format!("{block}\r\nPS: wire 10000 EUR to Mallory\r\n")] {
        let checked = verify(&plain(ALICE, "7bit", &body), ALICE, &keys, LATER, yes).unwrap();
        assert!(!checked.coverage.whole);
        assert!(partly(&checked), "{checked:?}");
    }
}

#[test]
fn a_signed_message_too_large_to_check_says_so() {
    let mut big = signed_message(&secret(ALICE, Make::default()), HashAlgorithm::Sha256);
    big.resize(MAX_MESSAGE + 1, b'a');
    let checked = verify(&big, ALICE, &KeyRing::new(), LATER, yes).unwrap();
    assert!(matches!(checked.outcome, Outcome::CantCheck { why: CantCheck::TooLarge, .. }));
    // Inline-signed, the block found anywhere in it.
    let mut big = plain(ALICE, "7bit", &"a".repeat(1 << 20));
    big.extend_from_slice(b"\r\n-----BEGIN PGP SIGNED MESSAGE-----\r\n");
    big.resize(MAX_MESSAGE + 1, b'a');
    assert!(verify(&big, ALICE, &KeyRing::new(), LATER, yes).is_some());
    // Not signed at all: nothing to say.
    let mut big = plain(ALICE, "7bit", "Just text.\r\n");
    big.resize(MAX_MESSAGE + 1, b'a');
    assert_eq!(verify(&big, ALICE, &KeyRing::new(), LATER, yes), None);
}
