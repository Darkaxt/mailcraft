// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! React (#1544): a message answered with one emoji, as a short mail (RFC 9078) through the
//! account's normal sending.

use mailcraft_model::sync::{FolderDelta, SyncResult};
use mailcraft_model::{Address, Body, FolderKind, Id, Message};
use serde_json::{Value, json};

use crate::cmd::account::sync_request;
use crate::{CmdError, Session};

const THUMBS_UP: &str = "\u{1F44D}";

/// An IMAP account with one received message in its Inbox: the session, the account, the message.
fn imap() -> (Session, Id, Id) {
    let mut s = Session::empty();
    let a = s.run("account.add", &json!({"email": "ada@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    let received = Message {
        uid: 5,
        message_id: "plans@example.org".into(),
        subject: "Plans".into(),
        from: Address::new("Bo", "bo@example.org"),
        to: vec![Address::new("Ada", "ada@mail.example")],
        date: 100,
        body: Body { text: "Lunch?".into(), html: None },
        ..Default::default()
    };
    let delta = FolderDelta {
        id: None,
        remote: "INBOX".into(),
        kind: FolderKind::Inbox,
        uid_validity: 7,
        uid_seen: 5,
        new: vec![received],
        ..Default::default()
    };
    s.run("sync.apply", &json!({"result": SyncResult { account: a, folders: vec![delta], ..Default::default() }})).unwrap();
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    let id = s.mailbox.messages_in(inbox).next().unwrap().id;
    (s, a, id)
}

fn react(s: &mut Session, id: Id, emoji: &str) -> Result<Value, CmdError> {
    s.run("mail.react", &json!({"id": id, "emoji": emoji}))
}

/// The bytes that go out for message `id`.
fn written(s: &Session, id: Id) -> String {
    let m = s.mailbox.message(id).unwrap();
    String::from_utf8(mailcraft_mime_model::write(m, &mailcraft_mime_model::WriteOptions::default())).unwrap()
}

#[test]
fn a_reaction_is_queued_as_a_small_reply_with_a_reaction_part() {
    let (mut s, a, original) = imap();
    let r = react(&mut s, original, THUMBS_UP).unwrap();
    assert_eq!(r["queued"], true);
    let id = r["id"].as_u64().unwrap();
    let outbox = s.mailbox.folder_of_kind(a, FolderKind::Outbox).unwrap();
    let m = s.mailbox.message(id).unwrap();
    assert_eq!(m.folder, outbox);
    assert!(m.reaction);
    assert_eq!(m.to, vec![Address::new("Bo", "bo@example.org")]);
    assert_eq!(m.subject, "RE: Plans");
    assert_eq!(m.in_reply_to, "plans@example.org");
    assert_eq!(m.references, vec!["plans@example.org".to_string()]);
    assert!(sync_request(&s, a).unwrap().outbox.iter().any(|m| m.id == id), "the next Send/Receive sends it");
    let bytes = written(&s, id);
    assert!(bytes.contains("In-Reply-To: <plans@example.org>\r\n"), "{bytes}");
    assert!(bytes.contains("References: <plans@example.org>\r\n"), "{bytes}");
    assert!(bytes.contains("Content-Type: multipart/alternative"), "{bytes}");
    assert!(bytes.contains("Content-Disposition: reaction\r\n"), "{bytes}");
    assert_eq!(bytes.matches("Content-Disposition: reaction").count(), 1);
    // The emoji is in the reaction part and again as plain text after it, as UTF-8.
    assert!(bytes.contains("Content-Type: text/plain; charset=utf-8"), "{bytes}");
    assert_eq!(bytes.matches("=F0=9F=91=8D").count(), 2, "{bytes}");
    // Nothing of the original is quoted, and the original is not marked answered by it.
    assert!(!bytes.contains("Lunch?"));
    assert!(!s.mailbox.message(original).unwrap().answered);
}

#[test]
fn only_the_six_emoji_are_sent_and_the_heart_in_one_form() {
    let (mut s, _, original) = imap();
    let before = s.mailbox.messages.len();
    for bad in [
        "",
        " ",
        "x",
        "\u{1F44E}",
        "\u{1F44D}\u{1F44D}",
        "\u{1F44D} \u{2764}",
        "\u{1F44D}<script>",
        "\u{1F600}",
        "thumbs up",
        "\u{1F44D}\r\nBcc: x@example.org",
    ] {
        let r = react(&mut s, original, bad);
        assert!(matches!(r, Err(CmdError::Params(_))), "{bad:?}: {r:?}");
    }
    for bad in [
        json!({"id": original}),
        json!({"id": original, "emoji": 7}),
        json!({"id": original, "emoji": null}),
        json!({"id": original, "emoji": THUMBS_UP, "to": "x@example.org"}),
    ] {
        assert!(matches!(s.run("mail.react", &bad), Err(CmdError::Params(_))), "{bad}");
    }
    assert_eq!(s.mailbox.messages.len(), before, "nothing was made");
    // A heart with or without its variation selector is the one heart.
    let heart = react(&mut s, original, "\u{2764}").unwrap()["id"].as_u64().unwrap();
    assert_eq!(s.mailbox.message(heart).unwrap().body.text, "\u{2764}\u{FE0F}");
    for (emoji, _) in crate::cmd::react::REACTIONS.iter().skip(2) {
        react(&mut s, original, emoji).unwrap();
    }
}
