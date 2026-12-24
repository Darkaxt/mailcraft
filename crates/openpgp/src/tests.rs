// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Checking Digital signatures end to end: keys and signatures made here, and RFC 9580's samples.

use pgp::crypto::hash::HashAlgorithm;

use crate::fixtures::*;
use crate::{CantCheck, Fingerprint, KeyRing, NotVerified, Outcome, PublicKey};

const ALICE: &str = "Alice <alice@example.org>";

fn ring(keys: &[&pgp::composed::SignedSecretKey]) -> KeyRing {
    keys.iter().map(|k| public(k)).collect()
}

fn yes(_: &Fingerprint, _: &str) -> bool {
    true
}

fn no(_: &Fingerprint, _: &str) -> bool {
    false
}

/// The outcome alone, for the tests that don't look at what is covered.
fn verify(message: &[u8], from: &str, keys: &KeyRing, now: u64, verified: impl Fn(&Fingerprint, &str) -> bool) -> Option<Outcome> {
    crate::message::verify(message, from, keys, now, verified).map(|c| c.outcome)
}

#[test]
fn pgp_mime_by_a_verified_key_from_its_address_is_verified() {
    let alice = secret(ALICE, Make::default());
    let message = signed_message(&alice, HashAlgorithm::Sha256);
    let outcome = verify(&message, "Alice <alice@example.org>", &ring(&[&alice]), LATER, yes);
    let Some(Outcome::Verified(signer)) = outcome else { panic!("{outcome:?}") };
    assert_eq!(&signer.fingerprint, public(&alice).fingerprint());
    assert_eq!(signer.subkey, None);
    assert_eq!(signer.addresses, vec!["alice@example.org".to_string()]);
    assert_eq!(signer.hash, "SHA-256");
    assert_eq!(signer.algorithm, "EdDSA");
    assert!(signer.signed > 0);
}

#[test]
fn a_key_not_verified_is_valid_but_not_verified() {
    let alice = secret(ALICE, Make::default());
    let message = signed_message(&alice, HashAlgorithm::Sha256);
    let outcome = verify(&message, "alice@example.org", &ring(&[&alice]), LATER, no);
    let Some(Outcome::Valid { why, .. }) = outcome else { panic!("{outcome:?}") };
    assert_eq!(why, NotVerified { key_unverified: true, ..NotVerified::default() });
}

#[test]
fn a_from_address_not_on_the_key_is_valid_but_not_verified() {
    let alice = secret(ALICE, Make::default());
    let message = signed_message(&alice, HashAlgorithm::Sha256);
    let outcome = verify(&message, "Mallory <mallory@example.org>", &ring(&[&alice]), LATER, yes);
    let Some(Outcome::Valid { why, .. }) = outcome else { panic!("{outcome:?}") };
    assert_eq!(why, NotVerified { address_differs: true, ..NotVerified::default() });
}

#[test]
fn a_signed_part_changed_after_signing_is_changed() {
    let alice = secret(ALICE, Make::default());
    let armour = detached(&alice, SIGNED_PART.as_bytes(), HashAlgorithm::Sha256, false);
    let message = pgp_mime("alice@example.org", &SIGNED_PART.replace("attached", "lost"), &armour);
    let outcome = verify(&message, ALICE, &ring(&[&alice]), LATER, yes);
    assert!(matches!(outcome, Some(Outcome::Changed(_))), "{outcome:?}");
}

#[test]
fn no_public_key_cant_be_checked_and_names_the_signer() {
    let alice = secret(ALICE, Make::default());
    let bob = secret("Bob <bob@example.org>", Make { seed: 2, ..Make::default() });
    let message = signed_message(&alice, HashAlgorithm::Sha256);
    let outcome = verify(&message, ALICE, &ring(&[&bob]), LATER, yes);
    let Some(Outcome::CantCheck { why: CantCheck::NoPublicKey, issuer }) = outcome else { panic!("{outcome:?}") };
    assert_eq!(issuer.fingerprint.as_ref(), Some(public(&alice).fingerprint()));
    // rPGP writes the key id in the unhashed area, which anybody can change: not believed.
    assert_eq!(issuer.key_id, None);
}

#[test]
fn sha1_and_md5_are_algorithms_no_longer_safe() {
    let alice = secret(ALICE, Make { rsa: Some(2048), ..Make::default() });
    for (hash, name) in [(HashAlgorithm::Sha1, "SHA-1"), (HashAlgorithm::Md5, "MD5")] {
        let armour = detached(&alice, SIGNED_PART.as_bytes(), hash, false);
        let message = pgp_mime("alice@example.org", SIGNED_PART, &armour);
        let outcome = verify(&message, ALICE, &ring(&[&alice]), LATER, yes);
        assert!(matches!(outcome, Some(Outcome::CantCheck { why: CantCheck::WeakAlgorithm(n), .. }) if n == name), "{outcome:?}");
    }
}

#[test]
fn inline_cleartext_signed_text_checks() {
    let alice = secret(ALICE, Make::default());
    // (Trailing white space, which a reader drops, is in `armour_tests`: rPGP signs it as it is.)
    let text = "Hello Bob,\n- a line that starts with a dash\n-----\nAlice\n";
    let message = plain(ALICE, "7bit", &cleartext(&alice, text));
    assert!(matches!(verify(&message, ALICE, &ring(&[&alice]), LATER, yes), Some(Outcome::Verified(_))));
}

#[test]
fn inline_text_changed_after_signing_is_changed() {
    let alice = secret(ALICE, Make::default());
    let signed = cleartext(&alice, "Pay 10 EUR to Bob.\n").replace("10 EUR", "99 EUR");
    let message = plain(ALICE, "7bit", &signed);
    assert!(matches!(verify(&message, ALICE, &ring(&[&alice]), LATER, yes), Some(Outcome::Changed(_))));
}

#[test]
fn rfc9580_sample_cleartext_message_checks_against_the_sample_certificate() {
    let keys: KeyRing = PublicKey::parse(RFC9580_A3_CERT.as_bytes()).unwrap().into_iter().collect();
    assert_eq!(keys.keys()[0].fingerprint().to_hex(), RFC9580_A3_FINGERPRINT);
    // The sample certificate has no User ID, so no address is its own.
    assert!(keys.keys()[0].addresses().is_empty());
    let message = plain("someone@example.org", "7bit", RFC9580_A6_CLEARTEXT);
    let outcome = verify(&message, "someone@example.org", &keys, LATER, yes);
    let Some(Outcome::Valid { signer, why }) = outcome else { panic!("{outcome:?}") };
    assert_eq!(why, NotVerified { address_differs: true, ..NotVerified::default() });
    assert_eq!(signer.algorithm, "Ed25519");
    // A changed grocery list is a changed message.
    let changed = plain("someone@example.org", "7bit", &RFC9580_A6_CLEARTEXT.replace("tofu", "tempeh"));
    assert!(matches!(verify(&changed, "someone@example.org", &keys, LATER, yes), Some(Outcome::Changed(_))));
}

#[test]
fn a_signature_by_another_key_with_the_same_address_is_changed_only_when_named() {
    // Two keys for one address: the signature names the first, which doesn't match the text.
    let alice = secret(ALICE, Make::default());
    let other = secret(ALICE, Make { seed: 5, ..Make::default() });
    let armour = detached(&alice, b"something else", HashAlgorithm::Sha256, false);
    let message = pgp_mime("alice@example.org", SIGNED_PART, &armour);
    assert!(matches!(verify(&message, ALICE, &ring(&[&alice, &other]), LATER, yes), Some(Outcome::Changed(_))));
    // Without the named key, the other key of the address isn't blamed.
    assert!(matches!(verify(&message, ALICE, &ring(&[&other]), LATER, yes), Some(Outcome::CantCheck { why: CantCheck::NoMatchingKey, .. })));
}

#[test]
fn a_revoked_key_cant_be_checked() {
    use pgp::packet::{SignatureConfig, SignatureType, Subpacket, SubpacketData};
    use pgp::types::{KeyDetails, Password, Timestamp};
    use rand::SeedableRng;
    let alice = secret(ALICE, Make::default());
    let mut public_key = pgp::composed::SignedPublicKey::from(alice.clone());
    let mut config = SignatureConfig::from_key(rand::rngs::StdRng::seed_from_u64(11), &alice.primary_key, SignatureType::KeyRevocation).unwrap();
    config.hashed_subpackets = vec![
        Subpacket::regular(SubpacketData::SignatureCreationTime(Timestamp::now())).unwrap(),
        Subpacket::regular(SubpacketData::IssuerFingerprint(alice.primary_key.fingerprint())).unwrap(),
    ];
    let revocation = config.sign_key(&alice.primary_key, &Password::empty(), &public_key.primary_key).unwrap();
    public_key.details.revocation_signatures.push(revocation);
    let keys: KeyRing = PublicKey::parse(&pgp::ser::Serialize::to_bytes(&public_key).unwrap()).unwrap().into_iter().collect();
    assert!(keys.keys()[0].revoked());
    let message = signed_message(&alice, HashAlgorithm::Sha256);
    let outcome = verify(&message, ALICE, &keys, LATER, yes);
    assert!(matches!(outcome, Some(Outcome::CantCheck { why: CantCheck::KeyRevoked, .. })), "{outcome:?}");
}

/// Binary signature packets by `secret`'s signing key over `data`, made at `at`.
fn packets(secret: &pgp::composed::SignedSecretKey, data: &[u8], at: u32) -> Vec<u8> {
    let key = signer(secret);
    let sig = config(&key, pgp::packet::SignatureType::Binary, at, vec![]).sign(&key, &pgp::types::Password::empty(), data).unwrap();
    pgp::ser::Serialize::to_bytes(&pgp::composed::DetachedSignature::new(sig)).unwrap()
}

fn context(keys: &KeyRing) -> crate::check::Context<'_> {
    crate::check::Context {
        from: "alice@example.org".into(),
        keys,
        now: LATER,
        verified: &|_, _| true,
        verifications: Default::default(),
        data_passes: Default::default(),
    }
}

#[test]
fn keys_tried_for_one_signature_and_one_message_are_capped_and_the_text_hashed_once() {
    // Twenty keys claim the address; the signature is by another, not here.
    let keys: KeyRing = (10..30).map(|seed| public(&secret(ALICE, Make { seed, ..Make::default() }))).collect();
    let stranger = secret(ALICE, Make { seed: 40, ..Make::default() });
    let t = made(&stranger);
    let cx = context(&keys);
    let outcome = crate::check::check(&packets(&stranger, b"data", t), b"data", &cx);
    assert!(matches!(outcome, Outcome::CantCheck { why: CantCheck::NoMatchingKey, .. }), "{outcome:?}");
    assert_eq!(cx.verifications.get(), 8, "eight keys a signature");
    // Eight such signatures together: the message's budget, and one pass over the text.
    let cx = context(&keys);
    let many: Vec<u8> = (0..8).flat_map(|i| packets(&stranger, b"data", t + i)).collect();
    let _ = crate::check::check(&many, b"data", &cx);
    assert_eq!(cx.verifications.get(), 24, "twenty-four checks a message");
    assert_eq!(cx.data_passes.get(), 1);
}

/// A PGP/MIME message whose signature is `sig`, over [`SIGNED_PART`].
fn with_signature(sig: pgp::packet::Signature) -> Vec<u8> {
    let armour = pgp::composed::DetachedSignature::new(sig).to_armored_string(Default::default()).unwrap();
    pgp_mime("alice@example.org", SIGNED_PART, &armour)
}

fn two_mpis() -> pgp::types::SignatureBytes {
    pgp::types::SignatureBytes::Mpis(vec![pgp::types::Mpi::from_slice(&[1; 32]), pgp::types::Mpi::from_slice(&[1; 32])])
}

#[test]
fn dsa_and_version_3_signatures_are_refused() {
    use pgp::crypto::public_key::PublicKeyAlgorithm;
    use pgp::packet::{Signature, SignatureConfig, SignatureType, Subpacket, SubpacketData};
    use pgp::types::{KeyDetails, Timestamp};
    let alice = secret(ALICE, Make::default());
    let keys = ring(&[&alice]);
    let mut dsa = SignatureConfig::v4(SignatureType::Binary, PublicKeyAlgorithm::DSA, HashAlgorithm::Sha256);
    dsa.hashed_subpackets = vec![Subpacket::regular(SubpacketData::SignatureCreationTime(Timestamp::from_secs(made(&alice)))).unwrap()];
    let outcome = verify(&with_signature(Signature::from_config(dsa, [0, 0], two_mpis()).unwrap()), ALICE, &keys, LATER, yes);
    assert!(matches!(outcome, Some(Outcome::CantCheck { why: CantCheck::WeakAlgorithm("DSA"), .. })), "{outcome:?}");
    let v3 = SignatureConfig::v3(
        SignatureType::Binary,
        PublicKeyAlgorithm::EdDSALegacy,
        HashAlgorithm::Sha256,
        Timestamp::from_secs(made(&alice)),
        alice.primary_key.legacy_key_id(),
    );
    let outcome = verify(&with_signature(Signature::from_config(v3, [0, 0], two_mpis()).unwrap()), ALICE, &keys, LATER, yes);
    assert!(matches!(outcome, Some(Outcome::CantCheck { why: CantCheck::UnknownAlgorithm, .. })), "{outcome:?}");
}

#[test]
fn the_unhashed_area_never_decides_who_is_blamed() {
    use pgp::packet::{Subpacket, SubpacketData};
    use pgp::types::{KeyDetails, Password};
    // Mallory's key is older than Alice's (2026-01-01), which is made below.
    let mallory = secret("Mallory <mallory@example.org>", Make { seed: 6, created: Some(1_767_225_600), ..Make::default() });
    let bob = secret("Bob <bob@example.org>", Make { seed: 2, ..Make::default() });
    let keys = ring(&[&bob]);
    let t = made(&mallory);
    let sign = |unhashed: Vec<SubpacketData>| {
        let mut config = config(&mallory.primary_key, pgp::packet::SignatureType::Binary, t, vec![]);
        config.unhashed_subpackets = unhashed.into_iter().map(|d| Subpacket::regular(d).unwrap()).collect();
        with_signature(config.sign(&mallory.primary_key, &Password::empty(), SIGNED_PART.as_bytes()).unwrap())
    };
    // Mallory's signature, its unhashed area naming Bob: Bob isn't blamed for it.
    let framed = verify(&sign(vec![SubpacketData::IssuerFingerprint(bob.primary_key.fingerprint())]), ALICE, &keys, LATER, yes);
    assert!(matches!(framed, Some(Outcome::CantCheck { why: CantCheck::NoPublicKey, .. })), "{framed:?}");
    assert_eq!(framed, verify(&sign(vec![]), ALICE, &keys, LATER, yes));

    // An issuer only in the unhashed area finds a key, which counts because it fits.
    let alice = secret(ALICE, Make::default());
    let mut config = config(&alice.primary_key, pgp::packet::SignatureType::Binary, made(&alice), vec![]);
    config.hashed_subpackets.retain(|p| matches!(p.data, SubpacketData::SignatureCreationTime(_)));
    config.unhashed_subpackets = vec![Subpacket::regular(SubpacketData::IssuerFingerprint(alice.primary_key.fingerprint())).unwrap()];
    let sig = config.sign(&alice.primary_key, &Password::empty(), SIGNED_PART.as_bytes()).unwrap();
    let outcome = verify(&with_signature(sig), "Carol <carol@example.org>", &ring(&[&alice, &bob]), LATER, yes);
    assert!(matches!(outcome, Some(Outcome::Valid { .. })), "{outcome:?}");
}

#[test]
fn keys_claiming_the_address_cant_push_out_the_key_the_signature_hints_at() {
    use pgp::packet::{Subpacket, SubpacketData};
    use pgp::types::{KeyDetails, Password};
    let alice = secret(ALICE, Make::default());
    // Eight keys claim Alice's address, and come before hers.
    let mut keys: KeyRing = (50..58).map(|seed| public(&secret(ALICE, Make { seed, ..Make::default() }))).collect();
    keys.insert(public(&alice));
    // Her signature names her only in the unhashed area, as some writers do.
    let mut config = config(&alice.primary_key, pgp::packet::SignatureType::Binary, made(&alice), vec![]);
    config.hashed_subpackets.retain(|p| matches!(p.data, SubpacketData::SignatureCreationTime(_)));
    config.unhashed_subpackets = vec![Subpacket::regular(SubpacketData::IssuerFingerprint(alice.primary_key.fingerprint())).unwrap()];
    let sig = config.sign(&alice.primary_key, &Password::empty(), SIGNED_PART.as_bytes()).unwrap();
    let outcome = verify(&with_signature(sig), ALICE, &keys, LATER, yes);
    assert!(matches!(outcome, Some(Outcome::Verified(_))), "{outcome:?}");
}
