// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Mail to keep offline for IMAP accounts (#653): which of their messages are within, how the
//! server knows one, and IMAP accounts from before the window keeping all their mail.

use super::*;
use crate::sync::ImapFetchKey;
use crate::{Account, Pending};

const NOW: Timestamp = 1_792_000_000; // 2026-10-15
const OLD: Timestamp = NOW - 400 * 86_400;

/// An IMAP account keeping `keep`, its Inbox following the server's `INBOX` (UIDVALIDITY 7).
fn mailbox(keep: KeepOffline) -> (Mailbox, Id, Id) {
    let mut mb = Mailbox::with_local_account("avery@mail.example", "Avery");
    let account = mb.add_account(Account { email: "noor@example.org".into(), kind: AccountKind::Imap, keep_offline: keep, ..Default::default() });
    let inbox = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let f = mb.folder_mut(inbox).unwrap();
    (f.remote, f.uid_validity) = ("INBOX".into(), 7);
    (mb, account, inbox)
}

fn message(account: Id, folder: Id, uid: u32, received: Timestamp) -> Message {
    Message { account, folder, uid, received, ..Default::default() }
}

#[test]
fn imap_mail_outside_by_received_date() {
    let (mb, account, inbox) = mailbox(KeepOffline::Months12);
    let w = OfflineWindow::of(&mb, NOW);
    assert!(!w.keeps_all());
    assert!(w.within(&message(account, inbox, 5, NOW - 86_400)));
    assert!(!w.within(&message(account, inbox, 5, OLD)), "older than twelve months");
    assert!(w.within(&message(account, inbox, 5, 0)), "no date");
    let since = KeepOffline::Months12.since(NOW).unwrap();
    assert!(w.within(&message(account, inbox, 5, since)));
    assert!(!w.within(&message(account, inbox, 5, since - 1)), "the window begins twelve months ago");
    // All keeps every message, as before.
    let (mb, account, inbox) = mailbox(KeepOffline::All);
    assert!(OfflineWindow::of(&mb, NOW).keeps_all());
    assert!(OfflineWindow::of(&mb, NOW).within(&message(account, inbox, 5, OLD)));
}

#[test]
fn an_imap_message_moving_out_of_its_account_is_within() {
    let (mut mb, account, inbox) = mailbox(KeepOffline::Days3);
    let local = mb.accounts[0].id;
    let local_inbox = mb.folder_of_kind(local, FolderKind::Inbox).unwrap();
    // Moved into a local folder: its original goes from the server only once it is safe here.
    let id = mb.add_message(message(account, inbox, 5, OLD)).unwrap();
    let moved = mb.add_message(Message { account: local, folder: local_inbox, ..message(local, local_inbox, 0, OLD) }).unwrap();
    mb.pending.push(Pending::Move { account, message: moved, from: "INBOX".into(), uid: 9, synced: None, to: local_inbox });
    let w = OfflineWindow::of(&mb, NOW);
    assert!(!w.within(mb.message(id).unwrap()));
    assert!(w.within(mb.message(moved).unwrap()));
}

#[test]
fn the_server_knows_an_imap_message_by_mailbox_validity_and_uid() {
    let (mut mb, account, inbox) = mailbox(KeepOffline::Months3);
    let m = message(account, inbox, 42, OLD);
    let key = mb.imap_key(&m).unwrap();
    assert_eq!(key, ImapFetchKey { remote: "INBOX".into(), uid_validity: 7, uid: 42 });
    assert_eq!(ImapFetchKey::read(&key.write()), Some(key));
    // A path with the hierarchy's delimiter in it reads back whole.
    let nested = ImapFetchKey { remote: "[Gmail]/All Mail".into(), uid_validity: 1, uid: 3 };
    assert_eq!(ImapFetchKey::read(&nested.write()), Some(nested));
    for junk in ["", "7", "7/42", "7/0/INBOX", "x/1/INBOX", "7/42/"] {
        assert_eq!(ImapFetchKey::read(junk), None, "{junk:?}");
    }
    assert_eq!(mb.imap_key(&Message { uid: 0, ..m.clone() }), None);
    // Fetchable only while it isn't whole.
    assert!(!mb.fetchable(&m));
    assert!(mb.fetchable(&Message { unfetched: true, ..m.clone() }));
    // A local account's message has no key.
    let local = mb.accounts[0].id;
    let local_inbox = mb.folder_of_kind(local, FolderKind::Inbox).unwrap();
    mb.folder_mut(local_inbox).unwrap().remote = "INBOX".into();
    assert_eq!(mb.imap_key(&message(local, local_inbox, 42, OLD)), None);
}
