// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A conversation is one thread with one topic (#795).

use super::*;
use crate::sync::ServerMessage;
use crate::{Account, FolderKind, Mailbox};

fn mail(id: Id, subject: &str, message_id: &str) -> Message {
    Message { id, account: 1, subject: subject.into(), message_id: message_id.into(), ..Default::default() }
}

fn reply(id: Id, subject: &str, message_id: &str, parent: &str) -> Message {
    Message { in_reply_to: parent.into(), references: vec![parent.into()], ..mail(id, subject, message_id) }
}

/// A Microsoft account's message as its listing brings it: headers and a preview, no
/// `In-Reply-To` or `References`, and the server's conversation id.
fn listed(id: Id, subject: &str, message_id: &str, thread: &str) -> Message {
    Message { server: Some(ServerMessage { id: format!("srv-{id}"), thread: thread.into(), ..Default::default() }), ..mail(id, subject, message_id) }
}

#[test]
fn two_unrelated_messages_with_one_subject_are_two_conversations() {
    let a = mail(1, "Invoice for October", "a.1@one.example");
    let b = mail(2, "Invoice for October", "b.2@two.example");
    let threads = ThreadIndex::build([&a, &b]);
    assert!(!threads.same(1, 2));
    assert_eq!(threads.members(1), [1]);
    assert_eq!(threads.members(2), [2]);
}

#[test]
fn a_reply_chain_is_one_conversation_through_its_references() {
    let first = mail(1, "Lunch?", "first@example.org");
    let answer = reply(2, "RE: lunch?", "answer@example.org", "first@example.org");
    // Its references alone name the first; it answers the second.
    let again = Message {
        in_reply_to: "answer@example.org".into(),
        references: vec!["<first@example.org>".into(), "answer@example.org".into()],
        ..mail(3, "Re: RE: Lunch?", "again@example.org")
    };
    let other = mail(4, "Lunch?", "other@example.org");
    let threads = ThreadIndex::build([&first, &answer, &again, &other]);
    assert_eq!(threads.members(3), [1, 2, 3]);
    assert_eq!(threads.key(1), ThreadKey(1));
    assert_eq!(threads.members(4), [4]);

    // (The fork, #178: sent from here a moment ago, it is answered by the id its server gave it.)
    let filing = Some(Box::new(crate::sync::Filing { message_id: "filed@example.org".into(), ..Default::default() }));
    let sent = Message { server: Some(ServerMessage { filing, ..Default::default() }), ..mail(5, "Dinner?", "written@example.org") };
    let answers = [reply(6, "RE: Dinner?", "6@example.org", "filed@example.org"), reply(7, "RE: Dinner?", "7@example.org", "written@example.org")];
    assert_eq!(ThreadIndex::build([&sent, &answers[0], &answers[1]]).members(5), [5, 6, 7]);
}

#[test]
fn the_subject_must_still_match() {
    let a = mail(1, "Plan", "a@example.org");
    let b = reply(2, "Something else", "b@example.org", "a@example.org");
    let threads = ThreadIndex::build([&a, &b]);
    assert!(!threads.same(1, 2));
    // Nor are two accounts' messages ever one.
    let c = Message { account: 2, ..reply(3, "Re: Plan", "c@example.org", "a@example.org") };
    assert!(!ThreadIndex::build([&a, &c]).same(1, 3));
    // And a message without a subject is its own.
    let d = mail(4, "", "d@example.org");
    let e = reply(5, "", "e@example.org", "d@example.org");
    assert!(!ThreadIndex::build([&d, &e]).same(4, 5));
}

#[test]
fn a_servers_conversation_id_links_messages_listed_without_their_headers() {
    let a = listed(1, "Budget", "a@example.org", "AAQkADconv1");
    let b = listed(2, "RE: Budget", "b@example.org", "AAQkADconv1");
    let c = listed(3, "Budget", "c@example.org", "AAQkADconv2");
    // The same id, another topic: two.
    let d = listed(4, "Holidays", "d@example.org", "AAQkADconv1");
    let threads = ThreadIndex::build([&a, &b, &c, &d]);
    assert_eq!(threads.members(1), [1, 2]);
    assert_eq!(threads.members(3), [3]);
    assert_eq!(threads.members(4), [4]);
}

#[test]
fn hostile_headers_and_ids_are_capped_and_never_panic() {
    // Ten thousand references: only the last 32 link.
    let many: Vec<String> = (0..10_000).map(|n| format!("ref.{n}@example.org")).collect();
    let flood = Message { references: many, ..mail(1, "Flood", "flood@example.org") };
    let early = mail(2, "Flood", "ref.10@example.org");
    let late = mail(3, "Flood", "ref.9999@example.org");
    let threads = ThreadIndex::build([&flood, &early, &late]);
    assert!(!threads.same(1, 2), "a reference past the last 32 links nothing");
    assert!(threads.same(1, 3));
    assert!(threads.work() < 200, "{}", threads.work());
    // A megabyte of an id links nothing, however many share it.
    let huge = "x".repeat(1 << 20);
    let (a, b) = (mail(4, "Huge", &huge), reply(5, "Huge", "b@example.org", &huge));
    assert!(!ThreadIndex::build([&a, &b]).same(4, 5));
    // Nor does a conversation id that isn't printable ASCII of at most 256 bytes: it is none.
    let long = "c".repeat(257);
    for junk in ["conv\nid", "c\u{e9}", long.as_str()] {
        let a = Message { in_reply_to: "p6@example.org".into(), ..listed(6, "Odd", "a6@example.org", junk) };
        let b = Message { in_reply_to: "p7@example.org".into(), ..listed(7, "Odd", "a7@example.org", junk) };
        assert!(!ThreadIndex::build([&a, &b]).same(6, 7), "{junk:?}");
        assert!(unknown(&listed(6, "Odd", "a6@example.org", junk)), "{junk:?}");
    }
    // Messages that name each other, and one that names itself, are one conversation.
    let a = reply(8, "Loop", "loop.a@example.org", "loop.b@example.org");
    let b = reply(9, "Re: loop", "loop.b@example.org", "loop.a@example.org");
    let c = reply(10, "Re: loop", "loop.c@example.org", "loop.c@example.org");
    let threads = ThreadIndex::build([&a, &b, &c]);
    assert_eq!(threads.members(8), [8, 9]);
    assert_eq!(threads.members(10), [10]);
    // The same message twice (a copy in another folder) is one conversation.
    let (a, b) = (mail(11, "Copy", "copy@example.org"), mail(12, "Copy", "copy@example.org"));
    assert!(ThreadIndex::build([&a, &b]).same(11, 12));
}

#[test]
fn delete_conversation_leaves_an_unrelated_message_of_the_same_subject() {
    let mut mb = Mailbox::default();
    let account = mb.add_account(Account { name: "me@example.org".into(), email: "me@example.org".into(), ..Default::default() });
    let inbox = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let sent = mb.folder_of_kind(account, FolderKind::Sent).unwrap();
    let add = |mb: &mut Mailbox, folder, m: Message| mb.add_message(Message { account, folder, ..m }).unwrap();
    let ours = add(&mut mb, inbox, mail(0, "Invoice for October", "ours.1@one.example"));
    let answer = add(&mut mb, sent, reply(0, "RE: Invoice for October", "ours.2@example.org", "ours.1@one.example"));
    let theirs = add(&mut mb, inbox, mail(0, "Invoice for October", "theirs.1@two.example"));
    assert_eq!(mb.conversation(ours), [ours, answer]);
    assert_eq!(mb.conversation(theirs), [theirs]);
    for id in mb.conversation(ours) {
        mb.delete_message(id).unwrap();
    }
    let deleted = mb.folder_of_kind(account, FolderKind::Deleted).unwrap();
    assert_eq!(mb.message(theirs).unwrap().folder, inbox);
    assert!([ours, answer].iter().all(|id| mb.message(*id).unwrap().folder == deleted));
}
