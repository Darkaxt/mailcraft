// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sender warnings in a session (#508): what `mail.get` says of a message, and how what they are
//! measured against (contacts, Sent Items, the accounts) keeps up with the mailbox.
//!
//! The people, hosts and addresses are invented.

use mailcraft_model::sync::{FolderDelta, SyncResult};
use mailcraft_model::{Address, Body, FolderKind, Id, Message};
use serde_json::json;

use crate::Session;

/// A session with Avery's IMAP account at Lumen, whose Inbox has `messages` from its server; the
/// account's id.
fn imap(messages: Vec<Message>) -> (Session, Id) {
    let mut s = Session::empty();
    let a = s
        .run("account.add", &json!({"email": "avery@lumen.example", "displayName": "Avery Quinn", "incoming": {"host": "imap.lumen.example"}}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let new = messages.into_iter().enumerate().map(|(i, m)| Message { uid: i as u32 + 1, ..m }).collect();
    let result = SyncResult {
        account: a,
        folders: vec![FolderDelta {
            id: None,
            remote: "INBOX".into(),
            kind: FolderKind::Inbox,
            uid_validity: 7,
            uid_seen: 50,
            new,
            ..Default::default()
        }],
        ..Default::default()
    };
    s.run("sync.apply", &json!({"result": result})).unwrap();
    (s, a)
}

fn mail(name: &str, email: &str, subject: &str) -> Message {
    Message {
        from: Address::new(name, email),
        subject: subject.into(),
        message_id: format!("{subject}@example.org"),
        date: 100,
        ..Default::default()
    }
}

fn id_of(s: &Session, subject: &str) -> Id {
    s.mailbox.messages.values().find(|m| m.subject == subject).map(|m| m.id).unwrap()
}

fn kinds(s: &mut Session, subject: &str) -> Vec<String> {
    let got = s.run("mail.get", &json!({"id": id_of(s, subject)})).unwrap();
    got["warnings"].as_array().unwrap().iter().map(|w| w["kind"].as_str().unwrap().to_string()).collect()
}

#[test]
fn mail_get_gives_the_warnings_as_data() {
    let mut failed = mail("Lin Zhao", "lin.zhao@harborworks.example", "Invoice");
    failed.headers = vec![("Authentication-Results".into(), "mx.lumen.example; dmarc=fail header.from=harborworks.example".into())];
    failed.body = Body {
        text: "Pay".into(),
        html: Some("<p>Pay at <a href=\"https://pay.evil.example/x\"><b>https://</b>harborworks.example/pay</a></p>".into()),
    };
    let (mut s, _) = imap(vec![failed, mail("Maya Okafor", "maya@lumen.example", "Lunch")]);
    let got = s.run("mail.get", &json!({"id": id_of(&s, "Invoice")})).unwrap();
    let warnings = got["warnings"].as_array().unwrap();
    assert_eq!(warnings[0], json!({"kind": "failedCheck", "level": "warning", "method": "dmarc"}));
    assert_eq!(warnings[1]["kind"], "linkMismatch");
    assert_eq!(warnings[1]["textHost"], "harborworks.example");
    assert_eq!(warnings[1]["host"], "pay.evil.example");
    assert_eq!(warnings[2], json!({"kind": "external", "level": "tag", "domain": "harborworks.example"}));
    // A colleague's ordinary mail: nothing.
    assert_eq!(kinds(&mut s, "Lunch"), Vec::<String>::new());
}

#[test]
fn a_lifted_authentication_result_updates_the_sender_warning() {
    let (mut s, _) = imap(vec![mail("Lin Zhao", "lin.zhao@harborworks.example", "Invoice")]);
    let id = id_of(&s, "Invoice");
    let m = s.mailbox.message_mut(id).unwrap();
    m.read = true;
    m.header_block = mailcraft_model::HeaderBlock::of(&[mailcraft_model::HeaderLine {
        at: 0,
        name: "Authentication-Results".into(),
        value: "mx.lumen.example; dmarc=fail header.from=harborworks.example".into(),
    }]);
    assert!(!kinds(&mut s, "Invoice").iter().any(|kind| kind == "failedCheck"));
    s.run("mail.select", &json!({"id": id})).unwrap();
    assert!(kinds(&mut s, "Invoice").iter().any(|kind| kind == "failedCheck"));
}

#[test]
fn a_contact_or_a_new_recipient_makes_a_lookalike_known() {
    let (mut s, _) = imap(vec![
        mail("Lin Zhao", "lin.zhao@harborworks.example", "Old thread"),
        mail("Lin", "lin@harborwork.example", "Lookalike"),
        mail("Robin Hale", "robin@cloudlines.example", "Second"),
    ]);
    // Nobody at harborworks.example is known yet: nothing to look like.
    assert_eq!(kinds(&mut s, "Lookalike"), ["external"]);
    s.run("people.new", &json!({"displayName": "Lin Zhao", "email": "lin.zhao@harborworks.example"})).unwrap();
    assert_eq!(kinds(&mut s, "Lookalike"), ["lookalikeSender", "external"]);
    // Then the lookalike itself becomes a contact: it is known.
    s.run("people.new", &json!({"displayName": "Lin at the depot", "email": "lin@harborwork.example"})).unwrap();
    assert_eq!(kinds(&mut s, "Lookalike"), ["external"]);

    // Written to: cloudline.example, from the Outbox on, makes cloudlines.example a lookalike;
    // and writing to cloudlines.example makes it known again.
    assert_eq!(kinds(&mut s, "Second"), ["external"]);
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"to": "Billing <billing@cloudline.example>", "subject": "Card"})).unwrap();
    s.run("compose.send", &json!({})).unwrap();
    assert_eq!(kinds(&mut s, "Second"), ["lookalikeSender", "external"]);
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"to": "robin@cloudlines.example", "subject": "Hello"})).unwrap();
    // A lookalike recipient now too (#509): sent anyway.
    assert!(s.run("compose.send", &json!({})).unwrap_err().to_string().contains("lookalikeRecipient robin@cloudlines.example"));
    s.run("compose.send", &json!({"confirmed": true})).unwrap();
    assert_eq!(kinds(&mut s, "Second"), ["external"]);
}

#[test]
fn a_known_name_on_a_stranger_address() {
    let (mut s, _) = imap(vec![mail("Maya Okafor", "maya.okafor@freemail.example", "Urgent"), mail("Avery Quinn", "ceo@freemail.example", "Mine")]);
    assert_eq!(kinds(&mut s, "Urgent"), ["external"]);
    s.run("people.new", &json!({"first": "Maya", "last": "Okafor", "email": "maya@lumen.example"})).unwrap();
    assert_eq!(kinds(&mut s, "Urgent"), ["nameHidesAddress", "external"]);
    let got = s.run("mail.get", &json!({"id": id_of(&s, "Mine")})).unwrap();
    assert_eq!(got["warnings"][0], json!({"kind": "nameHidesAddress", "level": "warning", "name": "Avery Quinn", "reason": "ownName"}));
}

#[test]
fn mail_from_the_owners_own_alias_is_not_taken_for_a_stranger_in_their_name() {
    let (mut s, a) =
        imap(vec![mail("Avery Quinn", "avery.quinn@studio.example", "From my alias"), mail("Avery Quinn", "ceo@freemail.example", "Not mine")]);
    assert_eq!(kinds(&mut s, "From my alias"), ["nameHidesAddress", "external"]);
    // Avery sends from that address too (#797): it is Avery's own, as the account's address is.
    s.run("account.setSenderAddresses", &json!({"id": a, "addresses": [{"email": "Avery.Quinn@studio.example"}]})).unwrap();
    assert!(kinds(&mut s, "From my alias").is_empty());
    assert_eq!(kinds(&mut s, "Not mine")[0], "nameHidesAddress");
    // Taken off the list, it is a stranger's again.
    s.run("account.setSenderAddresses", &json!({"id": a, "addresses": []})).unwrap();
    assert_eq!(kinds(&mut s, "From my alias"), ["nameHidesAddress", "external"]);
}

#[test]
fn a_name_written_in_sent_items_is_not_compared() {
    let (mut s, _) = imap(vec![mail("Robin Hale", "robin.hale@freemail.example", "Hello")]);
    // The owner wrote to Robin by that name: the address is known, the name is not.
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"to": "Robin Hale <robin@cloudline.example>", "subject": "Hi"})).unwrap();
    s.run("compose.send", &json!({})).unwrap();
    assert_eq!(kinds(&mut s, "Hello"), ["external"]);
    // A contact's name is.
    s.run("people.new", &json!({"displayName": "Robin Hale", "email": "robin@cloudline.example"})).unwrap();
    assert_eq!(kinds(&mut s, "Hello"), ["nameHidesAddress", "external"]);
}

#[test]
fn warnings_are_kept_until_what_they_rest_on_changes() {
    let (mut s, _) = imap(vec![mail("Lin", "lin@harborwork.example", "Lookalike")]);
    let m = s.mailbox.messages.get(&id_of(&s, "Lookalike")).cloned().unwrap();
    let first = s.sender_warnings(&m, false);
    let again = s.sender_warnings(&m, false);
    assert!(std::sync::Arc::ptr_eq(&first, &again));
    // Marking it read changes the mailbox, not what the warnings rest on.
    s.run("mail.markRead", &json!({"ids": [m.id]})).unwrap();
    let m = s.mailbox.messages.get(&m.id).cloned().unwrap();
    assert!(std::sync::Arc::ptr_eq(&first, &s.sender_warnings(&m, false)));
    // A contact does.
    s.run("people.new", &json!({"displayName": "Lin Zhao", "email": "lin.zhao@harborworks.example"})).unwrap();
    assert!(!std::sync::Arc::ptr_eq(&first, &s.sender_warnings(&m, false)));
    // So does the owner's organisation.
    let before = s.sender_warnings(&m, false);
    s.run("account.add", &json!({"email": "avery@harborwork.example", "incoming": {"host": "imap.harborwork.example"}})).unwrap();
    let after = s.sender_warnings(&m, false);
    assert!(!std::sync::Arc::ptr_eq(&before, &after));
    // Now from the owner's own domain, so not External; and that domain is known, so no lookalike.
    assert!(after.is_empty(), "{after:?}");
}

#[test]
fn an_agent_can_reversibly_dismiss_a_warning_without_a_settings_prompt() {
    use crate::agent::{Access, Verdict, access, check};
    assert_eq!(access("mail.dismissWarnings"), Some(Access::Safe));
    let (s, _) = imap(vec![mail("Lin", "lin@harborwork.example", "Odd")]);
    let params = json!({"ids": [id_of(&s, "Odd")]});
    assert_eq!(check(&s, "mail.dismissWarnings", &params, &[]), Verdict::Run);
}
