// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Making Digital signatures with a key holder that plays gpg-agent: keys made here from a seed,
//! the holder signing the digest it is handed with the secret half, and every signature read
//! back by the crate's own checking (`crate::message::verify`).

use std::sync::LazyLock;

use pgp::composed::{EncryptionCaps, KeyType, SecretKeyParamsBuilder, SignedPublicKey, SignedSecretKey, SubkeyParamsBuilder};
use pgp::crypto::ecc_curve::ECCCurve;
use pgp::packet::{SignatureType, SubpacketData};
use pgp::ser::Serialize;
use pgp::types::{Duration, KeyVersion, Password, SignatureBytes, SigningKey as _};
use proptest::prelude::*;
use rand::SeedableRng;
use rand::rngs::StdRng;

use crate::fixtures::*;
use crate::{Fingerprint, HashAlgorithm, KeyRing, Outcome, SignError, SignatureValue, SigningKey, sign_detached, signing_keys};

const ALICE: &str = "Alice <alice@example.org>";

/// RSA keys are slow to make: one, for every test that wants one.
static RSA: LazyLock<SignedSecretKey> = LazyLock::new(|| secret(ALICE, Make { rsa: Some(2048), seed: 21, ..Make::default() }));
/// EdDSA (legacy) with a signing subkey.
static ED: LazyLock<SignedSecretKey> = LazyLock::new(|| secret(ALICE, Make { subkey: true, seed: 22, ..Make::default() }));
/// ECDSA on NIST P-256.
static P256: LazyLock<SignedSecretKey> = LazyLock::new(|| made_with(KeyType::ECDSA(ECCCurve::P256), KeyVersion::V4, None, 23));

/// A key of `key_type` for alice@example.org, with `subkey` (encryption only) when given.
fn made_with(key_type: KeyType, version: KeyVersion, subkey: Option<KeyType>, seed: u64) -> SignedSecretKey {
    let mut params = SecretKeyParamsBuilder::default();
    params.version(version).key_type(key_type).can_certify(true).can_sign(true).primary_user_id(ALICE.into());
    if let Some(sub_type) = subkey {
        let mut sub = SubkeyParamsBuilder::default();
        sub.version(version).key_type(sub_type).can_sign(false).can_encrypt(EncryptionCaps::All);
        params.subkeys(vec![sub.build().unwrap()]);
    }
    params.build().unwrap().generate(StdRng::seed_from_u64(seed)).unwrap()
}

fn key_bytes(secret: &SignedSecretKey) -> Vec<u8> {
    SignedPublicKey::from(secret.clone()).to_bytes().unwrap()
}

fn only_key(secret: &SignedSecretKey) -> SigningKey {
    let mut keys = signing_keys(armoured_public(secret).as_bytes(), LATER);
    assert_eq!(keys.len(), 1, "{keys:?}");
    keys.remove(0)
}

fn pgp_hash(hash: HashAlgorithm) -> pgp::crypto::hash::HashAlgorithm {
    match hash {
        HashAlgorithm::Sha256 => pgp::crypto::hash::HashAlgorithm::Sha256,
        HashAlgorithm::Sha384 => pgp::crypto::hash::HashAlgorithm::Sha384,
        HashAlgorithm::Sha512 => pgp::crypto::hash::HashAlgorithm::Sha512,
    }
}

/// What gpg-agent's PKSIGN gives back for `digest`, made with `secret`'s signing key: RSA
/// PKCS #1 v1.5 with the hash's DigestInfo, ECDSA over the digest, EdDSA with the digest as
/// its message.
fn holder(secret: &SignedSecretKey, hash: HashAlgorithm, digest: &[u8]) -> SignatureValue {
    match signer(secret).sign(&Password::empty(), pgp_hash(hash), digest).unwrap() {
        SignatureBytes::Mpis(m) if m.len() == 1 => SignatureValue::Rsa { s: m[0].as_ref().to_vec() },
        SignatureBytes::Mpis(m) => SignatureValue::Ecc { r: m[0].as_ref().to_vec(), s: m[1].as_ref().to_vec() },
        SignatureBytes::Native(b) => SignatureValue::Ecc { r: b[..32].to_vec(), s: b[32..].to_vec() },
    }
}

fn sign(secret: &SignedSecretKey, key: &SigningKey, data: &[u8], hash: HashAlgorithm) -> String {
    let at = made(secret) + 60;
    sign_detached(data, key, at, hash, |d| Ok::<_, ()>(holder(secret, hash, d))).unwrap()
}

fn yes(_: &Fingerprint, _: &str) -> bool {
    true
}

fn checked(secret: &SignedSecretKey, part: &str, armour: &str) -> Outcome {
    let ring: KeyRing = [public(secret)].into_iter().collect();
    crate::message::verify(&pgp_mime("alice@example.org", part, armour), ALICE, &ring, LATER, yes).unwrap().outcome
}

fn round_trip(secret: &SignedSecretKey, hash: HashAlgorithm, algorithm: &str) -> SigningKey {
    let key = only_key(secret);
    assert_eq!(key.algorithm(), algorithm);
    let armour = sign(secret, &key, SIGNED_PART.as_bytes(), hash);
    assert!(armour.starts_with("-----BEGIN PGP SIGNATURE-----\r\n\r\n"), "{armour}");
    assert!(armour.ends_with("-----END PGP SIGNATURE-----\r\n"), "{armour}");
    let Outcome::Verified(signer) = checked(secret, SIGNED_PART, &armour) else { panic!("{armour}") };
    assert_eq!(&signer.fingerprint, key.primary());
    assert_eq!(signer.key_id, key.key_id());
    assert_eq!(signer.signed, u64::from(made(secret) + 60));
    // Altered after signing: changed.
    let outcome = checked(secret, &SIGNED_PART.replace("attached", "lost"), &armour);
    assert!(matches!(outcome, Outcome::Changed(_)), "{outcome:?}");
    key
}

#[test]
fn an_rsa_signature_round_trips() {
    let key = round_trip(&RSA, HashAlgorithm::Sha256, "RSA");
    assert_eq!(key.fingerprint(), key.primary());
    assert_eq!(key.addresses(), ["alice@example.org".to_string()]);
    assert_eq!(key.created(), u64::from(made(&RSA)));
    assert_eq!(key.expires(), None);
}

#[test]
fn an_eddsa_subkey_signature_round_trips_with_each_hash() {
    for hash in [HashAlgorithm::Sha256, HashAlgorithm::Sha384, HashAlgorithm::Sha512] {
        let key = round_trip(&ED, hash, "EdDSA");
        assert_ne!(key.fingerprint(), key.primary());
        assert_eq!(key.primary(), public(&ED).fingerprint());
    }
}

#[test]
fn an_ecdsa_p256_signature_round_trips() {
    round_trip(&P256, HashAlgorithm::Sha256, "ECDSA");
    round_trip(&P256, HashAlgorithm::Sha512, "ECDSA");
}

#[test]
fn garbage_from_the_holder_is_a_bad_signature() {
    let data = SIGNED_PART.as_bytes();
    for secret in [&*RSA, &*ED, &*P256] {
        let key = only_key(secret);
        let junk = [
            SignatureValue::Rsa { s: vec![0x5A; 256] },
            SignatureValue::Rsa { s: Vec::new() },
            SignatureValue::Ecc { r: vec![1; 32], s: vec![2; 32] },
            SignatureValue::Ecc { r: Vec::new(), s: Vec::new() },
            SignatureValue::Ecc { r: vec![0xFF; 4096], s: vec![1] },
        ];
        for value in junk {
            let result = sign_detached(data, &key, 1_700_000_000, HashAlgorithm::Sha256, |_| Ok::<_, ()>(value.clone()));
            assert_eq!(result, Err(SignError::BadSignature), "{value:?}");
        }
        // A real signature, but over another digest.
        let other = holder(secret, HashAlgorithm::Sha256, &[7; 32]);
        let result = sign_detached(data, &key, made(secret) + 60, HashAlgorithm::Sha256, |_| Ok::<_, ()>(other));
        assert_eq!(result, Err(SignError::BadSignature));
    }
}

#[test]
fn a_signature_by_another_key_is_a_bad_signature() {
    let key = only_key(&P256);
    let other = made_with(KeyType::ECDSA(ECCCurve::P256), KeyVersion::V4, None, 31);
    let result = sign_detached(SIGNED_PART.as_bytes(), &key, made(&P256) + 60, HashAlgorithm::Sha256, |d| {
        Ok::<_, ()>(holder(&other, HashAlgorithm::Sha256, d))
    });
    assert_eq!(result, Err(SignError::BadSignature));
}

#[test]
fn too_much_to_sign_is_too_large() {
    let key = only_key(&ED);
    let data = vec![0u8; crate::MAX_MESSAGE + 1];
    let result = sign_detached(&data, &key, 1, HashAlgorithm::Sha256, |_| -> Result<SignatureValue, ()> { panic!("not asked") });
    assert_eq!(result, Err(SignError::TooLarge));
}

#[test]
fn a_revoked_key_is_not_offered() {
    let mut key = SignedPublicKey::from(ED.clone());
    let sig = config(&ED.primary_key, SignatureType::KeyRevocation, made(&ED) + 10, vec![])
        .sign_key(&ED.primary_key, &Password::empty(), &key.primary_key)
        .unwrap();
    key.details.revocation_signatures.push(sig);
    assert!(signing_keys(&key.to_bytes().unwrap(), LATER).is_empty());
}

#[test]
fn an_expired_key_is_not_offered_after_it_expires() {
    let secret = made_with(KeyType::Ed25519Legacy, KeyVersion::V4, None, 43);
    let t = made(&secret);
    let mut key = SignedPublicKey::from(secret.clone());
    let id = key.details.users[0].id.clone();
    let sig = config(&secret.primary_key, SignatureType::CertPositive, t + 10, vec![SubpacketData::KeyExpirationTime(Duration::from_secs(1_000))])
        .sign_certification(&secret.primary_key, &key.primary_key, &Password::empty(), pgp::types::Tag::UserId, &id)
        .unwrap();
    key.details.users[0].signatures.push(sig);
    let bytes = key.to_bytes().unwrap();
    let before = signing_keys(&bytes, u64::from(t) + 500);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].expires(), Some(u64::from(t) + 1_000));
    assert!(signing_keys(&bytes, u64::from(t) + 1_000).is_empty());
    // Nor before it was made.
    assert!(signing_keys(&bytes, u64::from(t) - 1).is_empty());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn signing_keys_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..2048)) {
        let _ = signing_keys(&bytes, LATER);
    }

    #[test]
    fn signing_keys_never_panics_on_a_cut_or_flipped_key(cut in 0usize..4096, flip in 0usize..4096, bit in 0u8..8) {
        let mut bytes = key_bytes(&ED);
        let at = flip % bytes.len();
        bytes[at] ^= 1 << bit;
        bytes.truncate(cut % (bytes.len() + 1));
        let _ = signing_keys(&bytes, LATER);
        let mut armoured = String::from("-----BEGIN PGP PUBLIC KEY BLOCK-----\n\n");
        armoured.push_str(&base64(&bytes));
        armoured.push_str("\n-----END PGP PUBLIC KEY BLOCK-----\n");
        let _ = signing_keys(armoured.as_bytes(), LATER);
    }
}
