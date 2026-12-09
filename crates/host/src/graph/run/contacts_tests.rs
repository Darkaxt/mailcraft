// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The contacts part of a calendar job (#1917) when the sign-in doesn't cover changing contacts:
//! nothing goes up, each change waits, and the window is told to ask. (What goes up when it does
//! is in mailcraft-net's graph/contacts_tests.rs, against a stand-in for Graph.)

use std::cell::Cell;

use mailcraft_model::contact_sync::{ContactChangeKind, ContactOp, ContactsUpload, FolderOwner};
use mailcraft_net::NetError;
use mailcraft_net::oauth::GraphTokens;

use super::{contacts_part, keep_newest};
use crate::graph::ContactsAsk;

fn ask(mailboxes: &[&str]) -> ContactsAsk {
    let op = ContactOp { kind: ContactChangeKind::Delete, contact: 3, remote: "c-bo".into(), owner: FolderOwner::Own, ..Default::default() };
    ContactsAsk {
        upload: ContactsUpload { account: 1, email: "ada@example.org".into(), ops: vec![op] },
        // (Not read here: that would ask Graph itself.)
        read: false,
        folders: Vec::new(),
        mailboxes: mailboxes.iter().map(|m| m.to_string()).collect(),
    }
}

#[test]
fn without_the_permission_nothing_goes_up_every_change_waits_and_the_owner_is_to_be_asked() {
    let asked = Cell::new(None);
    let refuse = |shared: bool| -> Result<GraphTokens, NetError> {
        asked.set(Some(shared));
        Err(NetError::ConsentNeeded("AADSTS65001".into()))
    };
    let got = contacts_part(&ask(&["sales@example.org"]), "access", &refuse, None);
    assert_eq!(asked.get(), Some(true), "the shared mailboxes' permission is asked for with it");
    assert!(got.consent_needed && got.downloads.is_empty() && got.tokens.is_none());
    // Nothing answered: not one may have reached the server (a new one isn't taken for sent).
    assert!(got.uploaded.is_none() && !got.token_refused && !got.sign_in_refused);
}

#[test]
fn the_contacts_refresh_token_is_never_dropped() {
    use mailcraft_model::sync::Tokens;
    let newer = || Some(Tokens { access: "c-access".into(), refresh: "re-fresh-9".into(), ..Default::default() });
    // A run that used the token it was handed has none of its own: the contacts' go back whole.
    let mut kept = None;
    keep_newest(&mut kept, newer());
    assert_eq!(kept.as_ref().map(|t| t.refresh.as_str()), Some("re-fresh-9"));
    // A run with its own keeps its access token, and takes the newer refresh token.
    let mut kept = Some(Tokens { access: "run-access".into(), refresh: "re-fresh-1".into(), ..Default::default() });
    keep_newest(&mut kept, newer());
    assert_eq!(kept.as_ref().map(|t| (t.access.as_str(), t.refresh.as_str())), Some(("run-access", "re-fresh-9")));
    keep_newest(&mut kept, None);
    assert_eq!(kept.map(|t| t.refresh), Some("re-fresh-9".into()));
}
