// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The rules for the owner's own private keys (#30 R13, the owner's decisions of 2026-11-11),
//! and a contact card's keys: with synthetic `example.org` keys made for these tests alone.

use crate::private_keys::openpgp_import;
use crate::private_keys_fixtures_tests::{CAROL_PUBLIC, CAROL_SECRET, DAN_SECRET, ERIN_SECRET, FAY_SECRET};

#[test]
fn an_openpgp_key_without_a_passphrase_is_refused() {
    let err = openpgp_import(DAN_SECRET.as_bytes()).unwrap_err().to_string();
    assert!(err.contains("no passphrase"), "{err}");
}

#[test]
fn an_rsa_openpgp_key_is_refused_and_ed25519_is_taken() {
    let err = openpgp_import(ERIN_SECRET.as_bytes()).unwrap_err().to_string();
    assert!(err.contains("RSA"), "{err}");
    let carol = openpgp_import(CAROL_SECRET.as_bytes()).unwrap();
    assert!(carol.protected && carol.can_sign);
    assert!(carol.addresses.iter().any(|a| a == "carol@example.org"));
    assert!(openpgp_import(CAROL_PUBLIC.as_bytes()).is_err());
    assert!(openpgp_import(b"not a key").is_err());
}

/// An Ed25519 key that signs, with an RSA subkey for encryption (as GnuPG makes one on asking):
/// an RSA part all the same, never used in this process.
#[test]
fn an_ed25519_key_with_an_rsa_subkey_is_refused() {
    let err = openpgp_import(FAY_SECRET.as_bytes()).unwrap_err().to_string();
    assert!(err.contains("RSA"), "{err}");
}

/// The whole file is kept, so it holds the one key checked and nothing else.
#[test]
fn a_file_of_two_keys_is_refused() {
    let two = format!("{CAROL_SECRET}\n{DAN_SECRET}");
    let err = openpgp_import(two.as_bytes()).unwrap_err().to_string();
    assert!(err.contains("more than one key"), "{err}");
    let err = openpgp_import(format!("{CAROL_SECRET}\n{CAROL_PUBLIC}").as_bytes()).unwrap_err().to_string();
    assert!(err.contains("more than one key"), "{err}");
}
