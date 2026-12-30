// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1556: an account that has to be signed in again. One mark for every kind of account
//! (`Account::sign_in_needed`), noted by the host's side of a run, kept in the mailbox file,
//! said by `account.list`, and left alone by Undo.

use mailcraft_model::Id;
use serde_json::{Value, json};

use super::account::{note_sign_in_needed, signer};
use crate::Session;

fn add(s: &mut Session, params: Value) -> Id {
    s.run("account.add", &params).unwrap()["id"].as_u64().unwrap()
}

fn needed(s: &Session, id: Id) -> bool {
    s.mailbox.account(id).unwrap().sign_in_needed
}

/// An account on this computer alone has no sign-in to need; a shared mailbox's is its owner's,
/// whose sign-in reads it; an account that isn't there is nothing.
#[test]
fn a_shared_mailbox_marks_its_owner_and_a_local_account_never_is() {
    let mut s = Session::empty();
    let owner = add(&mut s, json!({"email": "noor@example.org", "kind": "microsoft"}));
    let shared = s.run("account.addSharedMailbox", &json!({"account": owner, "address": "team@example.org"})).unwrap()["id"].as_u64().unwrap();
    assert!(note_sign_in_needed(&mut s, shared, true));
    assert!(needed(&s, owner) && !needed(&s, shared));
    assert!(note_sign_in_needed(&mut s, shared, false));
    assert!(!needed(&s, owner));
    let local = add(&mut s, json!({"email": "here@example.org"}));
    assert!(!note_sign_in_needed(&mut s, local, true));
    assert!(!needed(&s, local));
    assert!(!note_sign_in_needed(&mut s, 999_999, true));
}

/// However many steps lie between: what the server last said of a sign-in is what an undo or a redo
/// that gives that sign-in back says, not what the step was made with.
#[test]
fn the_last_word_on_a_sign_in_outlives_several_undos() {
    for refused_first in [true, false] {
        let mut s = Session::empty();
        let id = add(&mut s, json!({"email": "ada@example.org", "incoming": {"host": "imap.example.org"}}));
        note_sign_in_needed(&mut s, id, refused_first);
        s.run("account.edit", &json!({"id": id, "email": "bo@example.org"})).unwrap();
        note_sign_in_needed(&mut s, id, refused_first);
        s.run("account.edit", &json!({"id": id, "email": "ada@example.org"})).unwrap();
        // The server's newest word on ada; bo's stays what it was.
        note_sign_in_needed(&mut s, id, !refused_first);
        for (command, email, want) in [
            ("edit.undo", "bo@example.org", refused_first),
            ("edit.undo", "ada@example.org", !refused_first),
            ("edit.redo", "bo@example.org", refused_first),
            ("edit.redo", "ada@example.org", !refused_first),
        ] {
            s.run(command, &json!({})).unwrap();
            assert_eq!(s.mailbox.account(id).unwrap().email, email);
            assert_eq!(needed(&s, id), want, "{command} to {email}, refused first: {refused_first}");
        }
    }
}

/// Who an account signs in as changes with its address and user name (what a run found of a sign-in
/// counts only while it is the same). A shared mailbox's run is its owner's sign-in.
#[test]
fn an_address_or_user_name_is_part_of_the_sign_in() {
    let mut s = Session::empty();
    let id = add(&mut s, json!({"email": "ada@example.org", "incoming": {"host": "imap.example.org"}}));
    let then = signer(&s.mailbox, id).unwrap();
    assert!(!then.is_empty());
    s.run("account.edit", &json!({"id": id, "email": "bo@example.org"})).unwrap();
    let now = signer(&s.mailbox, id).unwrap();
    assert_ne!(now, then);
    s.run("account.edit", &json!({"id": id, "username": "bo-login"})).unwrap();
    assert_ne!(signer(&s.mailbox, id).unwrap(), now);
    // Case and spaces in the address are no other sign-in.
    let same = signer(&s.mailbox, id).unwrap();
    s.run("account.edit", &json!({"id": id, "email": " BO@example.org "})).unwrap();
    assert_eq!(signer(&s.mailbox, id).unwrap(), same);
    // A shared mailbox's signer is its owner's.
    let owner = add(&mut s, json!({"email": "cy@example.org", "kind": "microsoft"}));
    let shared = s.run("account.addSharedMailbox", &json!({"account": owner, "address": "team@example.org"})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(signer(&s.mailbox, shared), signer(&s.mailbox, owner));
    assert_eq!(signer(&s.mailbox, 9_999), None);
}
