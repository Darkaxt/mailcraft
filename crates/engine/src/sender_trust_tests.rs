// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a sender (or a file's giver, or MailCraft itself) writes of a message is never its
//! server's word (R7). One set of messages, each one whose verdict was written by somebody other
//! than the account's server, run through every use of the server's word: `vouched` (which the
//! reading pane's pictures, its offer to remember a sender and sender images all go by, and of
//! which Exchange's `internal` is part), `failed_check`, and Safe Senders. A meeting's organizer
//! checks are `cmd/calendar/invitation_tests.rs`; the link warnings, `sender_warnings_tests.rs`.
//!
//! The people, hosts and addresses are invented.

use mailcraft_model::auth_results::{failed_check, vouched};
use mailcraft_model::sync::{FolderDelta, FolderListing, GraphFolder, GraphMailResult, SyncResult};
use mailcraft_model::{Address, FolderKind, Id, JunkList, Message};
use mailcraft_pst::test_writer as w;
use serde_json::json;

use crate::Session;
use crate::cmd::account::apply_sync;
use crate::cmd::graph_mail::apply_graph_mail;

const BANK: &str = "alerts@bank.example";
const OWN_PASS: &str = "mx.lumen.example; spf=pass smtp.mailfrom=bank.example; dmarc=pass header.from=bank.example";
const OWN_FAIL: &str = "mx.lumen.example; spf=fail smtp.mailfrom=attacker.example; dmarc=fail header.from=bank.example";
const FOREIGN_PASS: &str = "mx.bank.example; dmarc=pass header.from=bank.example";
const ARC_PASS: &str = "i=1; mx.lumen.example; dmarc=pass header.from=bank.example";

struct World {
    s: Session,
    imap: Id,
    microsoft: Id,
    kept: Id,
}

/// A local account, Avery's IMAP account at Lumen (its Inbox and Junk E-mail on the server,
/// `delivered` in the Inbox and `junk` in Junk E-mail, new since that folder was read whole) with
/// the bank's address among its Safe Senders, and Ada's Microsoft account at Lumen.
fn world(delivered: Vec<Message>, junk: Vec<Message>) -> World {
    let mut s = Session::empty();
    let local = s.run("account.add", &json!({"email": "local@example.org"})).unwrap()["id"].as_u64().unwrap();
    let servers = json!({"email": "avery@lumen.example", "incoming": {"host": "imap.lumen.example"}, "outgoing": {"host": "smtp.lumen.example"}});
    let imap = s.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    let folder = |remote: &str, kind, uid_validity, new: Vec<Message>| FolderDelta {
        remote: remote.into(),
        kind,
        uid_validity,
        uid_seen: new.iter().map(|m| m.uid).max().unwrap_or(0),
        new,
        ..Default::default()
    };
    let first = SyncResult {
        account: imap,
        folders: vec![folder("INBOX", FolderKind::Inbox, 9, delivered), folder("Junk", FolderKind::Junk, 10, Vec::new())],
        ..Default::default()
    };
    apply_sync(&mut s, first).unwrap();
    s.mailbox.junk_lists_mut(imap).add(JunkList::Safe, BANK);
    if !junk.is_empty() {
        let again = SyncResult { account: imap, folders: vec![folder("Junk", FolderKind::Junk, 10, junk)], ..Default::default() };
        apply_sync(&mut s, again).unwrap();
    }
    let microsoft = s.run("account.add", &json!({"email": "ada@lumen.example", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let listing = GraphMailResult {
        account: microsoft,
        email: "ada@lumen.example".into(),
        listing: Some(FolderListing {
            folders: vec![GraphFolder { id: "in".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }],
            complete: true,
        }),
        ..Default::default()
    };
    apply_graph_mail(&mut s, listing).unwrap();
    let kept = s.mailbox.folder_of_kind(local, FolderKind::Inbox).unwrap();
    World { s, imap, microsoft, kept }
}

/// A message from the bank's address as its server hands it over, with `headers`.
fn delivered(uid: u32, subject: &str, headers: &[(&str, &str)]) -> Message {
    Message {
        uid,
        subject: subject.into(),
        message_id: format!("{uid}-{}@bank.example", subject.replace(' ', "-")),
        from: Address::new("Bank", BANK),
        headers: headers.iter().map(|(name, value)| (name.to_string(), value.to_string())).chain([("Received".into(), INTAKE.into())]).collect(),
        // Split as a message read by this version is.
        hops_kept: true,
        ..Default::default()
    }
}

/// The hop at which the account's server took the mail in, below what it wrote of it.
const INTAKE: &str = "from mail.bank.example (mail.bank.example [198.51.100.7]) by mx.lumen.example with ESMTPS id 1; Tue, 3 Nov 2026 10:00:00 +0000";

fn trusted(s: &Session, id: Id) -> bool {
    let m = s.mailbox.message(id).unwrap();
    vouched(s.mailbox.account(m.account), m)
}

fn titled(s: &Session, subject: &str) -> Id {
    s.mailbox.messages.values().find(|m| m.subject == subject).map(|m| m.id).unwrap()
}

/// The forged cases, and the control: what the account's own server passed.
fn forged(first_uid: u32) -> Vec<Message> {
    vec![
        delivered(first_uid, "control", &[("Authentication-Results", OWN_PASS)]),
        delivered(first_uid + 1, "forged from", &[("Authentication-Results", OWN_FAIL)]),
        delivered(first_uid + 2, "forged results", &[("Authentication-Results", OWN_FAIL), ("Authentication-Results", OWN_PASS)]),
        delivered(first_uid + 3, "results of another server", &[("Authentication-Results", FOREIGN_PASS)]),
        delivered(
            first_uid + 4,
            "forged arc",
            &[("ARC-Authentication-Results", ARC_PASS), ("ARC-Seal", "i=1; a=rsa-sha256; d=bank.example; s=s; b=AA")],
        ),
    ]
}

#[test]
fn a_verdict_the_sender_wrote_vouches_for_nothing_and_hides_no_failure() {
    let w = world(forged(1), Vec::new());
    let s = &w.s;
    assert!(trusted(s, titled(s, "control")));
    for subject in ["forged from", "forged results", "results of another server", "forged arc"] {
        assert!(!trusted(s, titled(s, subject)), "{subject}");
    }
    let failed = |subject: &str| {
        let m = s.mailbox.message(titled(s, subject)).unwrap();
        failed_check(s.mailbox.account(m.account), m).is_some()
    };
    assert!(failed("forged from") && failed("forged results"));
    assert!(!failed("control") && !failed("results of another server") && !failed("forged arc"));
}

#[test]
fn a_safe_senders_address_brings_out_of_junk_only_what_its_server_found_no_fault_with() {
    let mut w = world(Vec::new(), forged(11));
    // As each arrives in Junk E-mail of a folder read whole before.
    let arrived: Vec<Id> = w.s.mailbox.messages.values().filter(|m| m.uid > 10).map(|m| m.id).collect();
    for id in arrived {
        w.s.mailbox.sort_junk(id);
    }
    let s = &w.s;
    let kind = |subject: &str| s.mailbox.folder(s.mailbox.message(titled(s, subject)).unwrap().folder).unwrap().kind;
    // The server said the From failed: no list of the owner's overrules that.
    assert_eq!(kind("forged from"), FolderKind::Junk);
    assert_eq!(kind("forged results"), FolderKind::Junk);
    // Where it found no fault, the owner's list decides, as it always did.
    for subject in ["control", "results of another server", "forged arc"] {
        assert_eq!(kind(subject), FolderKind::Inbox, "{subject}");
    }
}
