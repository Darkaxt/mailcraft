// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The host side of the owner's own keys (#30 R13): GnuPG's listings read, and imports kept in
//! a stand-in credential store, with synthetic `example.org` keys made for these tests alone.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mailcraft_charset::base64::STANDARD;
use mailcraft_engine::model::digital_signature::SignatureFormat;
use mailcraft_host::SecretStore;
use mailcraft_ui_egui::own_keys::{Imported, KeyFile, OwnKeysAnswer, OwnKeysJob, Passphrase};
use zeroize::Zeroizing;

use super::fixtures_tests::{CAROL_SECRET, DAN_SECRET, EC_P12, ERIN_SECRET, LIST_KEYS};
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use super::gnupg::valid_in;

#[derive(Default)]
struct Store(Mutex<HashMap<String, String>>);

impl SecretStore for Store {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, secret: &str) -> Result<(), mailcraft_host::SecretError> {
        self.0.lock().unwrap().insert(key.into(), secret.into());
        Ok(())
    }
    fn delete(&self, key: &str) {
        self.0.lock().unwrap().remove(key);
    }
}

fn import(format: SignatureFormat, bytes: &[u8], passphrase: Option<&str>, store: Option<Arc<Store>>) -> Result<Imported, String> {
    let job = OwnKeysJob::Import { format, file: KeyFile(Zeroizing::new(bytes.to_vec())), passphrase: passphrase.map(|p| Passphrase::new(p.into())) };
    match super::run(job, store.map(|s| s as Arc<dyn SecretStore>)) {
        OwnKeysAnswer::Imported(result) => result,
        other => panic!("{other:?}"),
    }
}

#[test]
fn only_full_and_ultimate_user_ids_are_valid() {
    let pairs = valid_in(LIST_KEYS.as_bytes());
    assert_eq!(pairs.len(), 3);
    assert_eq!(pairs[0], ("B218EB030C441424207AA6C010C35688F1ADA5A2".into(), "carol@example.org".into()));
    let marginal = "pub:m:::\nfpr:::::::::B218EB030C441424207AA6C010C35688F1ADA5A2:\nuid:m::::::::Carol <carol@example.org>:\n";
    assert!(valid_in(marginal.as_bytes()).is_empty());
    let revoked = "pub:r:::\nfpr:::::::::B218EB030C441424207AA6C010C35688F1ADA5A2:\nuid:f::::::::Carol <carol@example.org>:\n";
    assert!(valid_in(revoked.as_bytes()).is_empty());
}

/// The runner stops a program that takes too long, or writes more than is read, at once.
#[cfg(unix)]
#[test]
fn a_program_is_stopped_past_its_time_or_its_output() {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use super::gnupg::run_within;
    let started = Instant::now();
    let err = run_within(Path::new("/bin/sleep"), &["30"], Duration::from_millis(300), 1024).unwrap_err();
    assert!(err.contains("didn't finish in time"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(10));
    if let Some(yes) = ["/usr/bin/yes", "/bin/yes"].into_iter().map(Path::new).find(|p| p.exists()) {
        let started = Instant::now();
        let err = run_within(yes, &[], Duration::from_secs(20), 4096).unwrap_err();
        assert!(err.contains("listed more"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(10), "stopped at once, not at the time limit");
    }
    if let Some(echo) = ["/bin/echo", "/usr/bin/echo"].into_iter().map(Path::new).find(|p| p.exists()) {
        assert_eq!(run_within(echo, &["example"], Duration::from_secs(20), 4096).unwrap(), b"example\n");
    }
}

#[test]
fn an_openpgp_key_is_kept_by_its_fingerprint_with_its_public_half() {
    let store = Arc::new(Store::default());
    let Imported::Kept { key, public } = import(SignatureFormat::OpenPgp, CAROL_SECRET.as_bytes(), None, Some(store.clone())).unwrap() else {
        panic!("not kept")
    };
    assert_eq!(key.store_key, "key:openpgp:b218eb030c441424207aa6c010c35688f1ada5a2");
    assert_eq!(key.addresses, ["carol@example.org"]);
    assert!(public.is_some_and(|p| !p.is_empty()));
    let kept = store.get(&key.store_key).unwrap();
    assert_eq!(STANDARD.decode(kept).unwrap(), CAROL_SECRET.as_bytes());
    assert_eq!(store.0.lock().unwrap().len(), 1);
}

#[test]
fn what_the_rules_refuse_is_never_kept() {
    let store = Arc::new(Store::default());
    assert!(import(SignatureFormat::OpenPgp, DAN_SECRET.as_bytes(), None, Some(store.clone())).unwrap_err().contains("no passphrase"));
    assert!(import(SignatureFormat::OpenPgp, ERIN_SECRET.as_bytes(), None, Some(store.clone())).unwrap_err().contains("RSA"));
    assert!(import(SignatureFormat::OpenPgp, CAROL_SECRET.as_bytes(), None, None).unwrap_err().contains("no credential store"));
    assert!(import(SignatureFormat::Smime, &STANDARD.decode(EC_P12).unwrap(), None, Some(store.clone())).is_err());
    assert!(store.0.lock().unwrap().is_empty());
}
