// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! fork: File › Options › "Send and receive several accounts at once" (`file.options`
//! `parallelSync`): off unless turned on, and kept with the mailbox.

use serde_json::json;

use crate::{Prefs, Session};

#[test]
fn parallel_sync_is_off_by_default() {
    let mut s = Session::empty();
    assert!(!s.prefs.parallel_sync);
    assert_eq!(s.run("file.options", &json!({})).unwrap()["parallelSync"], false);
}

#[test]
fn file_options_turn_parallel_sync_on_and_off() {
    let mut s = Session::empty();
    assert_eq!(s.run("file.options", &json!({"parallelSync": true})).unwrap()["parallelSync"], true);
    assert!(s.prefs.parallel_sync);
    assert_eq!(s.run("file.options", &json!({"parallelSync": false})).unwrap()["parallelSync"], false);
    assert!(!s.prefs.parallel_sync);
}

#[test]
fn parallel_sync_is_kept_with_the_mailbox() {
    let prefs = Prefs { parallel_sync: true, ..Prefs::default() };
    let back: Prefs = serde_json::from_value(serde_json::to_value(&prefs).unwrap()).unwrap();
    assert!(back.parallel_sync);
    let old: Prefs = serde_json::from_value(json!({"syncMinutes": 5})).unwrap();
    assert!(!old.parallel_sync);
}
