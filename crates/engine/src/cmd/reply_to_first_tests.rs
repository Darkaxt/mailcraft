// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Whom a reply goes to (#736): the message's `Reply-To` first, whoever its `From` is; "a reply
//! to a message I sent goes to the people I sent it to" only when `Reply-To` names nobody but the
//! owner; Reply All adds the `To` and `Cc` that aren't the addresses the reply is from, each once,
//! and keeps the owner's other accounts (#1874). One exception to the owner's addresses being left
//! out of Reply-To: a message sent from the account's side to nobody but the sign-in's own
//! mailboxes (a form writing to its own mailbox) goes to a Reply-To that is another of the
//! owner's addresses (#2769).

use mailcraft_model::{Address, FolderKind, Id, Message};
use serde_json::json;

use crate::Session;

const OWNER: &str = "owner@example.org";
const SHARED: &str = "support@example.org";
const OFFICE: &str = "office@example.org";

/// A session with a Microsoft account and a shared mailbox opened under it; the account's id.
fn session() -> (Session, Id) {
    let mut s = Session::empty();
    let owner = s.run("account.add", &json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    s.run("account.addSharedMailbox", &json!({"address": SHARED})).unwrap();
    (s, owner)
}

fn a(email: &str) -> Address {
    Address::new("", email)
}

fn list(emails: &[&str]) -> Vec<Address> {
    emails.iter().map(|e| a(e)).collect()
}

/// A message in the owner's Inbox.
fn message(s: &mut Session, account: Id, from: &str, to: &[&str], cc: &[&str], reply_to: &[&str]) -> Id {
    let folder = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let m = Message {
        account,
        folder,
        message_id: "736.1@example.org".into(),
        from: a(from),
        to: list(to),
        cc: list(cc),
        reply_to: list(reply_to),
        subject: "Contact form".into(),
        date: 1_791_000_000,
        body: mailcraft_model::Body { text: "Please call me back.".into(), html: None },
        ..Default::default()
    };
    s.mailbox.add_message(m).unwrap()
}

/// The To and Cc lines of the reply `command` opens to `id`.
fn reply(s: &mut Session, command: &str, id: Id) -> (String, String) {
    s.run(command, &json!({"id": id})).unwrap();
    let c = s.compose.take().unwrap();
    (c.to, c.cc)
}

#[test]
fn a_contact_form_sent_from_the_owners_address_replies_to_its_reply_to() {
    let (mut s, owner) = session();
    // The report: the website sends as the owner, with the customer in Reply-To.
    let id = message(&mut s, owner, OWNER, &[OWNER], &[], &["customer@example.net"]);
    let (to, cc) = reply(&mut s, "mail.reply", id);
    assert_eq!((to.as_str(), cc.as_str()), ("customer@example.net", ""));
    let (to, cc) = reply(&mut s, "mail.replyAll", id);
    assert_eq!((to.as_str(), cc.as_str()), ("customer@example.net", ""), "the owner never in it");
}

#[test]
fn reply_all_adds_the_to_and_cc_that_arent_the_owners_once_each() {
    let (mut s, owner) = session();
    let id = message(
        &mut s,
        owner,
        OWNER,
        &[OWNER, "colleague@example.org", "Customer@Example.net"],
        &["boss@example.org", SHARED, "colleague@example.org"],
        &["customer@example.net"],
    );
    let (to, cc) = reply(&mut s, "mail.reply", id);
    assert_eq!(to, "customer@example.net");
    assert_eq!(cc, "");
    let (to, cc) = reply(&mut s, "mail.replyAll", id);
    assert_eq!(to, "customer@example.net; colleague@example.org");
    assert_eq!(cc, "boss@example.org");
}

#[test]
fn several_reply_to_addresses_are_all_answered_without_the_owners_own() {
    let (mut s, owner) = session();
    let id = message(&mut s, owner, "form@example.net", &[OWNER], &[], &["one@example.net", OWNER, "two@example.net", "ONE@example.net"]);
    let (to, _) = reply(&mut s, "mail.reply", id);
    assert_eq!(to, "one@example.net; two@example.net");
}

#[test]
fn a_message_the_owner_sent_with_his_own_reply_to_replies_to_its_recipients() {
    let (mut s, owner) = session();
    // Direct Replies To another of his own addresses (the shared mailbox).
    let id = message(&mut s, owner, OWNER, &["alex@example.net"], &["sam@example.net"], &[SHARED]);
    let (to, cc) = reply(&mut s, "mail.reply", id);
    assert_eq!((to.as_str(), cc.as_str()), ("alex@example.net", ""));
    let (to, cc) = reply(&mut s, "mail.replyAll", id);
    assert_eq!((to.as_str(), cc.as_str()), ("alex@example.net", "sam@example.net"));
}

#[test]
fn reply_all_to_own_sent_mail_keeps_the_owners_other_accounts() {
    // The fork: the owner's other accounts are people like any others, on mail he sent too.
    let mut s = Session::empty();
    let imap = |email: &str| json!({"email": email, "incoming": {"host": "imap.example.org"}, "outgoing": {"host": "smtp.example.org"}});
    let org = s.run("account.add", &imap("ada@example.org")).unwrap()["id"].as_u64().unwrap();
    s.run("account.add", &imap("ada@example.net")).unwrap();
    let id = message(&mut s, org, "ada@example.org", &["alex@example.net"], &["ada@example.net", "sam@example.net"], &[]);
    let (to, cc) = reply(&mut s, "mail.replyAll", id);
    assert_eq!((to.as_str(), cc.as_str()), ("alex@example.net", "ada@example.net; sam@example.net"));
}

#[test]
fn mail_from_the_owners_other_accounts_is_answered_as_anyones() {
    // Three accounts of their own, each its own sign-in: as in Outlook, only the account the
    // reply is written from is "me" (the owner's report: Reply All went to himself alone).
    let (mut s, owner) = session();
    let gmail = s.run("account.add", &json!({"email": "me@gmail.example", "kind": "local"})).unwrap()["id"].as_u64().unwrap();
    s.run("account.add", &json!({"email": "other@gmail.example", "kind": "local"})).unwrap();
    let id = message(&mut s, owner, "me@gmail.example", &[OWNER], &["other@gmail.example", SHARED], &[]);
    let (to, cc) = reply(&mut s, "mail.reply", id);
    assert_eq!((to.as_str(), cc.as_str()), ("me@gmail.example", ""));
    let (to, cc) = reply(&mut s, "mail.replyAll", id);
    assert_eq!((to.as_str(), cc.as_str()), ("me@gmail.example", "other@gmail.example"), "the shared mailbox is the same sign-in's");
    // From the other side: a message the owner sent from that account replies to its recipients.
    let sent = message(&mut s, gmail, "me@gmail.example", &[OWNER], &["other@gmail.example"], &[]);
    let (to, cc) = reply(&mut s, "mail.replyAll", sent);
    assert_eq!((to.as_str(), cc.as_str()), (OWNER, "other@gmail.example"));
}

#[test]
fn a_form_sent_to_the_shared_mailbox_itself_replies_to_a_reply_to_that_is_another_of_the_owners_accounts() {
    // #2769: the visitor testing their own form is one of the owner's accounts.
    let (mut s, owner) = session();
    s.run("account.add", &json!({"email": OFFICE, "kind": "microsoft"})).unwrap();
    let shared = s.mailbox.accounts.iter().find(|a| a.email == SHARED).unwrap().id;
    for account in [shared, owner] {
        let id = message(&mut s, account, SHARED, &[SHARED], &[], &[OFFICE]);
        let (to, cc) = reply(&mut s, "mail.reply", id);
        assert_eq!((to.as_str(), cc.as_str()), (OFFICE, ""));
        let (to, cc) = reply(&mut s, "mail.replyAll", id);
        assert_eq!((to.as_str(), cc.as_str()), (OFFICE, ""));
    }
    let id = message(&mut s, owner, OWNER, &[OWNER], &[], &[OFFICE, "customer@example.net"]);
    let (to, _) = reply(&mut s, "mail.reply", id);
    assert_eq!(to, "customer@example.net", "a Reply-To that names somebody else is answered as before");
}

#[test]
fn a_reply_to_that_is_the_replying_mailbox_itself_still_falls_back_to_the_sender() {
    let (mut s, owner) = session();
    let id = message(&mut s, owner, SHARED, &[SHARED], &[], &[OWNER]);
    let (to, _) = reply(&mut s, "mail.reply", id);
    assert_eq!(to, SHARED);
    // The same message in the shared mailbox: the sign-in is not the address the reply is from.
    let shared = s.mailbox.accounts.iter().find(|a| a.email == SHARED).unwrap().id;
    let id = message(&mut s, shared, SHARED, &[SHARED], &[], &[OWNER]);
    let (to, _) = reply(&mut s, "mail.reply", id);
    assert_eq!(to, OWNER);
}

#[test]
fn a_message_with_nobody_in_to_or_cc_is_not_one_sent_to_itself() {
    let (mut s, owner) = session();
    s.run("account.add", &json!({"email": OFFICE, "kind": "microsoft"})).unwrap();
    let id = message(&mut s, owner, OWNER, &[], &[], &[OFFICE]);
    let (to, _) = reply(&mut s, "mail.reply", id);
    assert_eq!(to, OWNER);
}

#[test]
fn a_message_copied_to_somebody_else_is_not_one_sent_to_itself() {
    let (mut s, owner) = session();
    s.run("account.add", &json!({"email": OFFICE, "kind": "microsoft"})).unwrap();
    let id = message(&mut s, owner, OWNER, &[OWNER], &["sam@example.net"], &[OFFICE]);
    let (to, cc) = reply(&mut s, "mail.reply", id);
    assert_eq!((to.as_str(), cc.as_str()), (OWNER, ""), "a copy to somebody else: not a form to itself");
    let (to, cc) = reply(&mut s, "mail.replyAll", id);
    assert_eq!((to.as_str(), cc.as_str()), (OWNER, "sam@example.net"));
}

#[test]
fn a_sent_copy_with_somebody_else_in_bcc_is_not_one_sent_to_itself() {
    let (mut s, owner) = session();
    s.run("account.add", &json!({"email": OFFICE, "kind": "microsoft"})).unwrap();
    let id = message(&mut s, owner, OWNER, &[OWNER], &[], &[OFFICE]);
    s.mailbox.message_mut(id).unwrap().bcc = list(&["customer@example.net"]);
    let (to, cc) = reply(&mut s, "mail.reply", id);
    assert_eq!((to.as_str(), cc.as_str()), (OWNER, ""), "the reply goes to the sender, and Bcc is never answered");
}

#[test]
fn a_sent_copy_from_a_send_as_address_is_not_a_form_to_itself() {
    // #1313: sent as a list, to the owner's own mailbox, with another of the owner's accounts in Reply-To.
    const TEAM: &str = "team@example.org";
    let mut s = Session::empty();
    let imap = |email: &str| json!({"email": email, "incoming": {"host": "imap.example.org"}, "outgoing": {"host": "smtp.example.org"}});
    let ada = s.run("account.add", &imap("ada@example.org")).unwrap()["id"].as_u64().unwrap();
    s.run("account.setSenderAddresses", &json!({"id": ada, "addresses": [{"email": TEAM, "kind": "sendAs"}]})).unwrap();
    s.run("account.add", &json!({"email": OFFICE, "kind": "microsoft"})).unwrap();
    let id = message(&mut s, ada, TEAM, &["ada@example.org"], &[], &[OFFICE, TEAM]);
    let sent = s.mailbox.folder_of_kind(ada, FolderKind::Sent).unwrap();
    s.mailbox.message_mut(id).unwrap().folder = sent;
    let (to, cc) = reply(&mut s, "mail.reply", id);
    assert_eq!((to.as_str(), cc.as_str()), ("ada@example.org", ""), "the people it was sent to");
}
