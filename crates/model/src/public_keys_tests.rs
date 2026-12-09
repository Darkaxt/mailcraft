// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Public keys kept per address (#30 R9), and the result of a check as agents get it.

use std::sync::Arc;

use crate::digital_signature::SignatureFormat;
use crate::public_keys::{KeySource, MAX_KEY_ADDRESSES, MAX_KEY_BYTES, MAX_KEYS_PER_ADDRESS, PublicKey, PublicKeys};

fn key(fingerprint: &str, seen: i64) -> PublicKey {
    PublicKey {
        format: SignatureFormat::Smime,
        data: Arc::new(vec![0x30, 1, 2]),
        fingerprint: fingerprint.into(),
        not_after: 0,
        seen,
        verified: false,
        source: KeySource::Collected,
    }
}

#[test]
fn a_key_is_kept_once_per_address_whatever_its_case() {
    let mut keys = PublicKeys::default();
    assert!(keys.add("Ada@Example.org", key("AA", 10)));
    assert!(!keys.add("ada@example.org", key("AA", 5)), "seen before: nothing changes");
    assert!(keys.add("ada@example.org", key("AA", 20)), "seen again later");
    assert_eq!(keys.of("ADA@example.org").len(), 1);
    assert_eq!(keys.of("ada@example.org").first().map(|k| k.seen), Some(20));
}

#[test]
fn the_caps_hold() {
    let mut keys = PublicKeys::default();
    for i in 0..(MAX_KEYS_PER_ADDRESS as i64 + 5) {
        keys.add("ada@example.org", key(&format!("K{i}"), i));
    }
    assert_eq!(keys.of("ada@example.org").len(), MAX_KEYS_PER_ADDRESS);
    assert_eq!(keys.of("ada@example.org").first().map(|k| k.seen), Some(MAX_KEYS_PER_ADDRESS as i64 + 4), "the newest stay");
    let big = PublicKey { data: Arc::new(vec![0; MAX_KEY_BYTES + 1]), ..key("B", 1) };
    assert!(!keys.add("bob@example.org", big));
    assert!(!keys.add("not an address", key("C", 1)));
    assert!(!keys.add("", key("C", 1)));
    assert!(!keys.add("bob@example.org", key("", 1)));
    for i in 0..(MAX_KEY_ADDRESSES + 3) {
        keys.add(&format!("p{i}@example.org"), key("F", i as i64 + 100));
    }
    assert_eq!(keys.len(), MAX_KEY_ADDRESSES);
    assert!(keys.of("ada@example.org").is_empty(), "the address seen longest ago went");
}

#[test]
fn keys_go_through_a_file_and_junk_is_left_out() {
    let mut keys = PublicKeys::default();
    keys.add("ada@example.org", key("AA", 10));
    let json = serde_json::to_value(&keys).unwrap_or_default();
    let back: PublicKeys = serde_json::from_value(json).unwrap_or_default();
    assert_eq!(back, keys);
    let junk =
        serde_json::json!({"ada@example.org": [{"format": "nope"}, {"format": "smime", "data": "MAEC", "fingerprint": "BB"}], "bob@example.org": 5});
    let read: PublicKeys = serde_json::from_value(junk).unwrap_or_default();
    assert_eq!(read.of("ada@example.org").len(), 1);
    assert!(read.of("bob@example.org").is_empty());
}

fn pgp(fingerprint: &str, seen: i64) -> PublicKey {
    PublicKey { format: SignatureFormat::OpenPgp, ..key(fingerprint, seen) }
}

/// A key given to `add` never comes Verified, and one kept keeps the owner's mark and its
/// imported source whatever copy of it arrives (#30 R6).
#[test]
fn add_never_marks_a_key_verified_and_keeps_the_owners_mark() {
    let mut keys = PublicKeys::default();
    assert!(keys.add("ada@example.org", PublicKey { verified: true, ..pgp("AA", 1) }));
    assert!(!keys.of("ada@example.org")[0].verified, "a key given to add is never Verified");
    assert!(keys.set_verified("ada@example.org", "AA", true));
    assert!(!keys.set_verified("ada@example.org", "AA", true), "unchanged");
    assert!(keys.add("ada@example.org", PublicKey { source: KeySource::Imported, ..pgp("AA", 2) }));
    assert!(keys.add("ada@example.org", pgp("AA", 3)));
    let kept = &keys.of("ada@example.org")[0];
    assert!(kept.verified, "the mark stays");
    assert_eq!(kept.source, KeySource::Imported, "imported stays imported");
    // S/MIME's trust is the authority's: never marked.
    keys.add("bob@example.org", key("BB", 1));
    assert!(!keys.set_verified("bob@example.org", "BB", true));
    assert!(!keys.set_verified("bob@example.org", "nope", true));
    let before = keys.revision();
    assert!(keys.set_verified("ada@example.org", "AA", false));
    assert_ne!(keys.revision(), before);
}

/// What the owner imported or marked never goes to make room before what was only collected.
#[test]
fn the_owners_keys_are_kept_before_collected_ones() {
    let mut keys = PublicKeys::default();
    keys.add("ada@example.org", PublicKey { source: KeySource::Imported, ..key("OLD", 0) });
    keys.add("ada@example.org", pgp("MARKED", 1));
    keys.set_verified("ada@example.org", "MARKED", true);
    for i in 0..(MAX_KEYS_PER_ADDRESS as i64 + 5) {
        keys.add("ada@example.org", key(&format!("K{i}"), i + 10));
    }
    let kept = keys.of("ada@example.org");
    assert_eq!(kept.len(), MAX_KEYS_PER_ADDRESS);
    assert!(kept.iter().any(|k| k.fingerprint == "OLD"));
    assert!(kept.iter().any(|k| k.fingerprint == "MARKED"));
    // A full list of the owner's: a collected one coming is the one that doesn't stay.
    let mut full = PublicKeys::default();
    for i in 0..MAX_KEYS_PER_ADDRESS as i64 {
        full.add("bob@example.org", PublicKey { source: KeySource::Imported, ..key(&format!("I{i}"), i) });
    }
    assert!(!full.add("bob@example.org", key("NEW", 1_000)), "nothing changed");
    assert!(full.of("bob@example.org").iter().all(|k| k.source == KeySource::Imported));
    // An address with something of the owner's stays past the cap of addresses.
    let mut many = PublicKeys::default();
    many.add("owner@example.org", PublicKey { source: KeySource::Imported, ..key("O", 0) });
    for i in 0..(MAX_KEY_ADDRESSES + 3) {
        many.add(&format!("p{i}@example.org"), key("F", i as i64 + 100));
    }
    assert_eq!(many.len(), MAX_KEY_ADDRESSES);
    assert_eq!(many.of("owner@example.org").len(), 1);
}

/// CodeRabbit on #1116: choose A, remove A, choose B, then undo the removal: A comes back, and B,
/// the latest choice, stays the one chosen.
#[test]
fn an_undo_never_leaves_two_keys_chosen() {
    let mut keys = PublicKeys::default();
    keys.add("ada@example.org", key("AA", 10));
    keys.add("ada@example.org", key("BB", 20));
    assert!(keys.choose("ada@example.org", SignatureFormat::Smime, "AA"));
    let before = keys.clone();
    keys.remove("ada@example.org", "AA");
    let step = keys.differences(&before);
    assert!(keys.choose("ada@example.org", SignatureFormat::Smime, "BB"));
    keys.put_back(&before, &step);
    let chosen: Vec<&str> = keys.of("ada@example.org").iter().filter(|k| k.source == KeySource::Chosen).map(|k| k.fingerprint.as_str()).collect();
    assert_eq!(chosen, ["BB"]);
    assert_eq!(keys.of("ada@example.org").len(), 2, "A is back");
}

/// #2422: a key the owner imports after choosing another takes the choice's place: the chosen one
/// is one among the others again, so a later copy of it, seen anew, is never the owner's.
#[test]
fn an_imported_key_ends_an_earlier_choice() {
    let mut keys = PublicKeys::default();
    keys.add("bob@example.org", key("AA", 10));
    keys.add("bob@example.org", key("BB", 20));
    assert!(keys.choose("bob@example.org", SignatureFormat::Smime, "BB"));
    keys.add("bob@example.org", PublicKey { source: KeySource::Imported, ..key("CC", 30) });
    keys.add("bob@example.org", key("BB", 40));
    let owners: Vec<&str> = keys.of("bob@example.org").iter().filter(|k| k.is_owners()).map(|k| k.fingerprint.as_str()).collect();
    assert_eq!(owners, ["CC"]);
    // An undo of the import gives the choice back.
    let mut keys = PublicKeys::default();
    keys.add("bob@example.org", key("AA", 10));
    keys.add("bob@example.org", key("BB", 20));
    keys.choose("bob@example.org", SignatureFormat::Smime, "BB");
    let before = keys.clone();
    keys.add("bob@example.org", PublicKey { source: KeySource::Imported, ..key("CC", 30) });
    let step = keys.differences(&before);
    keys.put_back(&before, &step);
    assert_eq!(keys, before);
}

/// #2422: a file that holds a chosen key beside an imported one of the same address and format
/// (written before the rule held) opens with the imported one alone the owner's.
#[test]
fn a_file_never_opens_with_a_choice_beside_an_imported_key() {
    let json = serde_json::json!({"bob@example.org": [
        {"format": "smime", "data": "MAEC", "fingerprint": "BB", "seen": 40, "source": "chosen"},
        {"format": "smime", "data": "MAEC", "fingerprint": "CC", "seen": 30, "source": "imported"},
    ]});
    let read: PublicKeys = serde_json::from_value(json).unwrap();
    let owners: Vec<&str> = read.of("bob@example.org").iter().filter(|k| k.is_owners()).map(|k| k.fingerprint.as_str()).collect();
    assert_eq!(owners, ["CC"]);
}
