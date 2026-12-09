// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The order the owner puts their accounts in (#702): kept apart from the accounts, followed by
//! the folder pane's list, and never the default account's say.

use serde_json::json;

use crate::*;

/// Four accounts of the owner's own, A to D in the order they were added, and a shared mailbox
/// opened through B (a Microsoft work account); their ids, the shared mailbox last.
fn four() -> (Mailbox, [Id; 5]) {
    let mut mb = Mailbox::with_local_account("Ada Lovelace", "a@example.org");
    let a = mb.accounts[0].id;
    let oauth = OAuth { provider: OAuthProvider::Microsoft, directory: Directory::Organisation, ..Default::default() };
    let b = mb.add_account(Account { email: "b@example.org".into(), kind: AccountKind::Microsoft, oauth: Some(oauth), ..Default::default() });
    let c = mb.add_account(Account { email: "c@example.org".into(), ..Default::default() });
    let d = mb.add_account(Account { email: "d@example.org".into(), ..Default::default() });
    let shared = mb.add_shared_mailbox(b, "team@example.org").unwrap();
    (mb, [a, b, c, d, shared])
}

fn order(mb: &Mailbox) -> Vec<Id> {
    mb.accounts_in_order().iter().map(|a| a.id).collect()
}

/// The order goes into the file and comes back from it.
#[test]
fn the_order_is_kept_in_the_file() {
    let (mut mb, [a, b, c, d, shared]) = four();
    mb.move_account(d, Some(a)).unwrap();
    let json = serde_json::to_string(&mb).unwrap();
    assert!(json.contains(&format!("\"accountOrder\":[{d},{a},{b},{c}]")), "{json}");
    let back: Mailbox = serde_json::from_str(&json).unwrap();
    assert_eq!(order(&back), [d, a, b, shared, c]);
    assert_eq!(back.default_account().map(|x| x.id), Some(a));
}

/// Whatever a file says the order is, the accounts are all listed once: an id twice counts where
/// it first stands, and ids of no account, of a shared mailbox, or in no list form are passed
/// over; repairing the file keeps only the owner's accounts, each once.
#[test]
fn a_hostile_order_lists_every_account_once() {
    let (mut mb, [a, b, c, d, shared]) = four();
    mb.account_order = vec![d, 424_242, shared, d, b, 0];
    assert_eq!(order(&mb), [d, b, shared, a, c]);
    assert!(mb.repair().iter().any(|line| line.contains("order")));
    assert_eq!(mb.account_order, [d, b]);
    assert!(mb.repair().is_empty(), "nothing more to tidy");
    let json = serde_json::to_string(&mb).unwrap();
    for odd in [r#""x""#, r#"{"a": 1}"#, r#"[1, "two", -3, null, 1.5]"#, "7"] {
        let file = json.replacen(&format!("\"accountOrder\":[{d},{b}]"), &format!("\"accountOrder\":{odd}"), 1);
        assert!(file.contains(odd), "{file}");
        let read: Mailbox = serde_json::from_str(&file).unwrap_or_else(|e| panic!("{odd}: {e}"));
        assert_eq!(read.accounts_in_order().len(), 5, "{odd}");
    }
}
