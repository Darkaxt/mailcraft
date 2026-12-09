// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Forward and Forward as Attachment with several messages (#360): one new message with each
//! attached whole as an `.eml`, in the message list's order, from the account of the one in focus;
//! refused, naming the message, when one of them can't go whole; at most 200 messages and 64 MB
//! together, judged before any is read in; and each original marked forwarded once it has gone.

use mailcraft_model::{Body, Id, Message};
use mailcraft_time::{Date, DateTime};
use serde_json::json;

use crate::{ComposeMode, Session, sample};

const MOCKUPS: &str = "Homepage mockups, round three";
const ROADMAP: &str = "Q4 roadmap review moved to Thursday";
const INVOICE: &str = "Your October invoice is ready";

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn by_subject(s: &Session, subject: &str) -> Id {
    s.mailbox.messages.values().find(|m| m.subject == subject).unwrap().id
}

/// The three Inbox messages, in the order the list shows them (newest first).
fn three(s: &mut Session) -> [Id; 3] {
    let ids = [MOCKUPS, ROADMAP, INVOICE].map(|subject| by_subject(s, subject));
    let rows = s.rows();
    let at = |id: Id| crate::list::position(&rows, id).unwrap();
    assert!(at(ids[0]) < at(ids[1]) && at(ids[1]) < at(ids[2]), "the sample lists them in this order");
    ids
}

/// The message being written's attachments: their names and types, and each parsed back.
fn attached(s: &Session) -> Vec<(String, String, Message)> {
    s.compose.as_ref().unwrap().attachments.iter().map(|a| (a.name.clone(), a.mime.clone(), mailcraft_mime_model::parse(&a.data))).collect()
}

/// The selection as clicks make it: the last one is the one in focus.
fn select(s: &mut Session, ids: &[Id]) {
    s.run("mail.select", &json!({"ids": ids})).unwrap();
    assert_eq!(s.sel.focus(), ids.last().copied());
}

#[test]
fn several_go_each_whole_as_an_eml_in_the_lists_order() {
    for command in ["mail.forwardAsAttachment", "mail.forward"] {
        let mut s = session();
        let [a, b, c] = three(&mut s);
        // Clicked in another order than the list's, the focus on the middle one.
        select(&mut s, &[c, a, b]);
        let r = s.run(command, &json!({})).unwrap();
        assert_eq!(r, json!({"composing": true, "mode": "forward", "compose": 1}), "{command}");
        let compose = s.compose.as_ref().unwrap();
        assert_eq!((compose.mode, compose.source, compose.also.as_slice()), (ComposeMode::Forward, Some(b), &[a, c][..]), "{command}");
        assert!(compose.as_attachment, "{command}");
        assert_eq!(compose.account, s.mailbox.message(b).unwrap().account);
        assert!(compose.to.is_empty() && compose.cc.is_empty() && compose.bcc.is_empty());
        assert!(compose.quote.is_none() && compose.in_reply_to.is_empty() && compose.references.is_empty(), "{command}: nothing quoted");
        // No subject is chosen for them: the owner writes it.
        assert_eq!(compose.subject, "", "{command}");
        // A line to write on, then the signature for replies and forwards, and nothing of them.
        let signature = s.mailbox.accounts[0].reply_signature().to_string();
        assert_eq!(compose.signature.as_ref().map(|sig| sig.name.as_str()), Some(signature.as_str()));
        assert!(compose.body.plain().starts_with('\n') && !compose.body.plain().contains("Round three is attached"));
        // Each whole, as it came, in the list's order.
        let files = attached(&s);
        assert_eq!(files.len(), 3, "{command}");
        for ((name, mime, back), id) in files.iter().zip([a, b, c]) {
            let original = s.loaded_message(id).unwrap();
            assert_eq!(mime, "message/rfc822");
            assert_eq!(name, &crate::cmd::file::eml_name(&original));
            assert_eq!((&back.subject, &back.message_id, back.date), (&original.subject, &original.message_id, original.date));
            assert_eq!((&back.from, &back.to), (&original.from, &original.to));
            assert_eq!(back.body.text.trim_end(), original.body.text.trim_end());
            let parts = |m: &Message| m.attachments.iter().map(|a| (a.name.clone(), a.data.to_vec())).collect::<Vec<_>>();
            assert_eq!(parts(back), parts(&original));
        }
        // Nothing is marked yet: nothing has gone.
        assert!([a, b, c].iter().all(|id| !s.mailbox.message(*id).unwrap().forwarded));
    }
}

#[test]
fn one_message_is_forwarded_as_before() {
    let mut s = session();
    let id = by_subject(&s, MOCKUPS);
    select(&mut s, &[id]);
    s.run("mail.forward", &json!({})).unwrap();
    let c = s.compose.as_ref().unwrap();
    assert!(!c.as_attachment && c.also.is_empty());
    assert!(c.body.plain().contains("Round three is attached"), "quoted");
    assert_eq!(c.subject, format!("FW: {MOCKUPS}"));
    let files = |m: &Message| m.attachments.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
    assert_eq!(
        files(&Message { attachments: c.attachments.clone(), ..Default::default() }),
        files(s.mailbox.message(id).unwrap()),
        "its files carried"
    );
    // Named by `id`, it is that one whatever is selected; by `ids`, one is one too.
    let [a, b, _] = three(&mut s);
    select(&mut s, &[a, b]);
    for params in [json!({"id": a}), json!({"ids": [a]}), json!({"ids": [a, a]})] {
        s.run("mail.forward", &params).unwrap();
        let c = s.compose.as_ref().unwrap();
        assert_eq!((c.source, c.as_attachment), (Some(a), false), "{params}");
        s.run("mail.forwardAsAttachment", &params).unwrap();
        assert_eq!(attached(&s).len(), 1, "{params}");
    }
}

#[test]
fn named_messages_go_in_the_lists_order_from_the_last_ones_account() {
    let mut s = session();
    let [a, b, c] = three(&mut s);
    // Another account's message, which the list in view doesn't show, and the focus.
    let other = s.run("account.add", &json!({"email": "kit@example.org", "kind": "local"})).unwrap()["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(other, mailcraft_model::FolderKind::Inbox).unwrap();
    let elsewhere = s
        .mailbox
        .add_message(Message {
            account: other,
            folder: inbox,
            subject: "Elsewhere".into(),
            message_id: "elsewhere@example.org".into(),
            body: Body { text: "Kept apart.".into(), html: None },
            ..Default::default()
        })
        .unwrap();
    s.run("mail.forwardAsAttachment", &json!({"ids": [elsewhere, c, a, b, c]})).unwrap();
    let compose = s.compose.as_ref().unwrap();
    // Each once; `c` named last of them all, but `b` is the last of the list's after it.
    assert_eq!(compose.source, Some(c));
    let subjects: Vec<String> = attached(&s).into_iter().map(|(_, _, m)| m.subject).collect();
    assert_eq!(subjects, [MOCKUPS, ROADMAP, INVOICE, "Elsewhere"], "the list's order, then what it doesn't show");
    assert_eq!(compose.also, [a, b, elsewhere]);
    // Written from the account of the one named last.
    s.run("mail.forward", &json!({"ids": [a, elsewhere]})).unwrap();
    let compose = s.compose.as_ref().unwrap();
    assert_eq!((compose.source, compose.account), (Some(elsewhere), other));
}
