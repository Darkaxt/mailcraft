// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use proptest::prelude::*;

use crate::fake::{Canned, FakeAgent};
use crate::{Digest, Error, ErrorKind, GpgAgent, HashAlgorithm, Keygrip, Sexp};

const GRIP: &str = "0123456789ABCDEF0123456789ABCDEF01234567";

fn grip() -> Keygrip {
    Keygrip::parse(GRIP).unwrap()
}

#[test]
fn signing_a_digest_sends_the_key_the_description_and_the_hash() {
    let digest = Digest::new(HashAlgorithm::Sha256, &[0xAB; 32]).unwrap();
    let agent = FakeAgent::new()
        .on(&format!("SIGKEY {GRIP}"), "OK\n")
        .on("SETKEYDESC Sign+a+message+from+ann@example.org%0A100%25+sure", "OK\n")
        .on(&format!("SETHASH 8 {}", "AB".repeat(32)), "OK\n")
        .on("PKSIGN", "INQUIRE PINENTRY_LAUNCHED 1234 gtk2 1.2.1 - - -\n")
        .on("END", "S PROGRESS x\nD (7:sig-val(3:rsa(1:s4:\x01\x02\x03\x04)))\nOK\n");
    let mut agent = GpgAgent::open(agent).unwrap();
    let sig = agent.sign(&grip(), &digest, Some("Sign a message from ann@example.org\n100% sure")).unwrap();
    assert_eq!(sig.algorithm, "rsa");
    assert_eq!(sig.part("s"), Some(&b"\x01\x02\x03\x04"[..]));
    assert_eq!(sig.part("r"), None);
    let fake = agent.close();
    assert!(fake.wrong.is_empty(), "{:?}", fake.wrong);
}

#[test]
fn a_cancelled_pinentry_and_a_bad_signature() {
    let digest = Digest::new(HashAlgorithm::Sha256, &[0; 32]).unwrap();
    let agent = FakeAgent::new()
        .on("SIGKEY *", "OK\n")
        .on("SETHASH *", "OK\n")
        .on("PKSIGN", "ERR 83886179 Operation cancelled <Pinentry>\n")
        .on("SIGKEY *", "OK\n")
        .on("SETHASH *", "OK\n")
        .on("PKSIGN", "D (6:public)\nOK\n")
        .on("SIGKEY *", "OK\n")
        .on("SETHASH *", "OK\n")
        .on("PKSIGN", "D (7:sig-val)\nOK\n")
        .on("SIGKEY *", "OK\n")
        .on("SETHASH *", "OK\n")
        .on("PKSIGN", "D junk\nOK\n");
    let mut agent = GpgAgent::open(agent).unwrap();
    let e = agent.sign(&grip(), &digest, None).unwrap_err();
    assert_eq!(e.server().map(|e| e.kind()), Some(ErrorKind::Canceled));
    for _ in 0..3 {
        assert!(matches!(agent.sign(&grip(), &digest, None), Err(Error::Protocol(_))));
    }
}

#[test]
fn an_inquiry_other_than_pinentry_launched_is_refused_during_signing() {
    let digest = Digest::new(HashAlgorithm::Sha256, &[0; 32]).unwrap();
    let agent = FakeAgent::new().on("SIGKEY *", "OK\n").on("SETHASH *", "OK\n").on("PKSIGN", "INQUIRE CIPHERTEXT\n").on("CAN", "ERR 99 cancelled\n");
    let mut agent = GpgAgent::open(agent).unwrap();
    assert!(matches!(agent.sign(&grip(), &digest, None), Err(Error::Server(_))));
    assert!(agent.close().done());
}

#[test]
fn a_too_long_description_is_never_sent() {
    let digest = Digest::new(HashAlgorithm::Sha256, &[0; 32]).unwrap();
    let mut agent = GpgAgent::open(FakeAgent::new()).unwrap();
    assert!(matches!(agent.sign(&grip(), &digest, Some(&"x".repeat(301))), Err(Error::Refused(_))));
    assert!(agent.close().sent == ["BYE"]);
}

fn ciphertext() -> Sexp {
    crate::sexp::parse(b"(7:enc-val(3:rsa(1:a3:\n\r%)))").unwrap()
}

#[test]
fn decrypting_answers_the_ciphertext_inquiry() {
    let agent = FakeAgent::new()
        .on(&format!("SETKEY {GRIP}"), "OK\n")
        .on("SETKEYDESC Open+a+message", "OK\n")
        .on("PKDECRYPT", "S INQUIRE_MAXLEN 4096\nINQUIRE CIPHERTEXT\n")
        .on("D (7:enc-val(3:rsa(1:a3:%0A%0D%25)))", "")
        // gpg-agent ends the value with a NUL.
        .on("END", "S PADDING 0\nD (5:value6:\x09key%0A!)\x00\nOK\n");
    let mut agent = GpgAgent::open(agent).unwrap();
    let key = agent.decrypt(&grip(), &ciphertext(), Some("Open a message")).unwrap();
    assert_eq!(key.bytes(), b"\x09key\n!");
    assert_eq!(key.padding(), Some(0));
    assert_eq!(format!("{key:?}"), "SessionKey(<6 bytes>)");
    assert!(agent.close().wrong.is_empty());
}

#[test]
fn a_decrypted_value_must_be_a_value() {
    let agent = FakeAgent::new()
        .on("SETKEY *", "OK\n")
        .on("PKDECRYPT", "INQUIRE CIPHERTEXT\n")
        .on("D *", "")
        .on("END", "D (5:other1:x)\nOK\n")
        .on("SETKEY *", "OK\n")
        .on("PKDECRYPT", "INQUIRE CIPHERTEXT\n")
        .on("D *", "")
        .on("END", "D (5:value(1:x))\nOK\n")
        .on("SETKEY *", "OK\n")
        .on("PKDECRYPT", "ERR 67108881 No secret key\n");
    let mut agent = GpgAgent::open(agent).unwrap();
    assert!(matches!(agent.decrypt(&grip(), &ciphertext(), None), Err(Error::Protocol(_))));
    assert!(matches!(agent.decrypt(&grip(), &ciphertext(), None), Err(Error::Protocol(_))));
    let e = agent.decrypt(&grip(), &ciphertext(), None).unwrap_err();
    assert_eq!(e.server().map(|e| e.kind()), Some(ErrorKind::NoSecretKey));
    // Only an enc-val is sent at all.
    assert!(matches!(agent.decrypt(&grip(), &Sexp::token("x"), None), Err(Error::Refused(_))));
}

proptest! {
    #[test]
    fn any_agent_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..4096)) {
        let mut input = b"OK\n".to_vec();
        input.extend_from_slice(&bytes);
        let Ok(mut agent) = GpgAgent::open(Canned::new(&input)) else { return Ok(()) };
        let digest = Digest::new(HashAlgorithm::Sha256, &[7; 32]).unwrap();
        let _ = agent.key_info(&grip());
        let _ = agent.list_keys();
        let _ = agent.sign(&grip(), &digest, Some("x"));
        let _ = agent.decrypt(&grip(), &ciphertext(), None);
        let _ = agent.read_key(&grip());
    }
}
