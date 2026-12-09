// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Secret keys read for import (#30 R13), without anything decrypted: synthetic `example.org`
//! keys only.

use pgp::composed::{ArmorOptions, SignedSecretKey};
use pgp::ser::Serialize;
use pgp::types::Password;
use proptest::prelude::*;
use rand::SeedableRng;
use rand::rngs::StdRng;

use crate::fixtures::{Make, armoured_public, public, secret};
use crate::secret::{SigningKind, holds_secret, read};
use crate::{Error, KeyRing};

fn protect(key: &mut SignedSecretKey, primary: bool, subkeys: bool) {
    let password: Password = "correct horse".into();
    if primary {
        key.primary_key.set_password(StdRng::seed_from_u64(3), &password).unwrap();
    }
    if subkeys {
        for sub in &mut key.secret_subkeys {
            sub.key.set_password(StdRng::seed_from_u64(4), &password).unwrap();
        }
    }
}

#[test]
fn a_secret_key_is_read_armoured_or_binary_without_being_decrypted() {
    let key = secret("Ada <ada@example.org>", Make::default());
    let armoured = key.to_armored_string(ArmorOptions::default()).unwrap();
    for bytes in [armoured.as_bytes().to_vec(), key.to_bytes().unwrap()] {
        let info = read(&bytes).unwrap();
        assert_eq!(info.addresses, vec!["ada@example.org".to_string()]);
        assert_eq!(&info.fingerprint, public(&key).fingerprint());
        assert!(!info.protected, "a key with no passphrase");
        assert!(info.can_sign);
        assert_eq!(info.signing_kind, Some(SigningKind::EdDsa));
        // Its public half goes in a ring and finds its signatures.
        let ring: KeyRing = std::iter::once(info.public).collect();
        assert_eq!(ring.for_address("ada@example.org").count(), 1);
        assert!(holds_secret(&bytes));
    }
}

#[test]
fn whether_every_secret_part_is_protected_is_told() {
    let mut key = secret("Ada <ada@example.org>", Make { subkey: true, ..Make::default() });
    protect(&mut key, true, false);
    let info = read(&key.to_bytes().unwrap()).unwrap();
    assert!(!info.protected, "its subkey isn't");
    assert!(info.can_sign, "its signing subkey is here");
    protect(&mut key, false, true);
    assert!(read(&key.to_bytes().unwrap()).unwrap().protected);
}

/// The whole file is kept, so the one key checked must be all there is in it.
#[test]
fn a_file_with_more_than_one_key_is_refused() {
    let ada = secret("Ada <ada@example.org>", Make::default());
    let mut bea = secret("Bea <bea@example.org>", Make { seed: 2, ..Make::default() });
    protect(&mut bea, true, true);
    let (a, b) = (ada.to_armored_string(ArmorOptions::default()).unwrap(), bea.to_armored_string(ArmorOptions::default()).unwrap());
    assert_eq!(read(format!("{b}\n{a}").as_bytes()).err(), Some(Error::SeveralKeys), "two armour blocks");
    assert_eq!(read(format!("{b}\n{}", armoured_public(&ada)).as_bytes()).err(), Some(Error::SeveralKeys), "a key and another block");
    let mut both = bea.to_bytes().unwrap();
    both.extend(ada.to_bytes().unwrap());
    assert_eq!(read(&both).err(), Some(Error::SeveralKeys), "two binary keys");
    let mut trailing = bea.to_bytes().unwrap();
    trailing.extend(b"\0and then something else");
    assert_eq!(read(&trailing).err(), Some(Error::SeveralKeys), "something after the key");
    assert!(read(&bea.to_bytes().unwrap()).is_ok());
    assert!(read(b.as_bytes()).is_ok());
}

/// A passphrase that is empty protects nothing.
#[test]
fn an_empty_passphrase_is_no_protection() {
    let mut key = secret("Ada <ada@example.org>", Make { subkey: true, ..Make::default() });
    let empty = Password::empty();
    key.primary_key.set_password(StdRng::seed_from_u64(3), &empty).unwrap();
    for sub in &mut key.secret_subkeys {
        sub.key.set_password(StdRng::seed_from_u64(4), &empty).unwrap();
    }
    assert!(key.primary_key.secret_params().is_encrypted());
    assert!(!read(&key.to_bytes().unwrap()).unwrap().protected, "it opens with nothing typed");
    // Only the subkey's empty: still not protected.
    let mut key = secret("Ada <ada@example.org>", Make { subkey: true, ..Make::default() });
    protect(&mut key, true, false);
    for sub in &mut key.secret_subkeys {
        sub.key.set_password(StdRng::seed_from_u64(4), &empty).unwrap();
    }
    assert!(!read(&key.to_bytes().unwrap()).unwrap().protected);
    for sub in &mut key.secret_subkeys {
        sub.key.remove_password(&empty).unwrap();
    }
    protect(&mut key, false, true);
    assert!(read(&key.to_bytes().unwrap()).unwrap().protected);
}

proptest! {
    #[test]
    fn any_bytes_read_without_a_panic(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let _ = read(&bytes);
        let _ = holds_secret(&bytes);
    }
}
