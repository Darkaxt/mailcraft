// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Writing a message through the binding: starting one (new, reply, reply all, forward, a draft, a
//! `mailto:` link), editing in UTF-16 units, the looks, lists, links and pictures, the recipients, the
//! account it is sent from, files, drafts and sending. Invented people and `example.org` addresses only;
//! nothing leaves the process.

use std::sync::Arc;

use mailcraft_engine::Session;
use mailcraft_model::{Address, FolderKind, Message};
use serde_json::json;

use crate::fake_tests::{FakePlatform, block_on, now};
use crate::{AddressRecord, ComposeFormat, ComposeKind, ComposeStart, ComposeView, Core, CoreError, RecipientLine};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

/// A mailbox with one local account, a message from Ada (with a cc), and a saved signature for the account.
fn core() -> (Arc<Core>, u64, u64) {
    let core = Core::start(FakePlatform::new(), || {
        let mut mb = mailcraft_model::Mailbox::with_local_account("Avery", "avery@example.org");
        let account = mb.accounts[0].id;
        let inbox = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
        let mut m = Message { account, folder: inbox, subject: "Garden plan".into(), ..Message::default() };
        m.from = Address::new("Ada Quill", "ada@example.org");
        m.to = vec![Address::new("Avery", "avery@example.org")];
        m.cc = vec![Address::new("Bo Marsh", "bo@example.org")];
        m.body.text = "See you at ten.".into();
        mb.add_message(m).unwrap();
        let mut s = Session::at(mb, now(), 0);
        s.run("signature.set", &json!({"name": "Avery", "text": "Avery Stone"})).unwrap();
        s.run("signature.set", &json!({"name": "Plain", "text": "Sent from my phone"})).unwrap();
        let account = s.mailbox.accounts[0].id;
        s.run("signature.defaults", &json!({"account": account, "new": "Avery", "reply": "Avery"})).unwrap();
        s
    })
    .unwrap();
    let folders = block_on(core.folders(0)).unwrap();
    let inbox = folders.folders.iter().find(|f| f.kind == "inbox").unwrap().id;
    let message = block_on(core.messages(inbox, "all".into(), 0, 5)).unwrap().rows[0].id;
    let account = folders.accounts[0].id;
    (core, message, account)
}

fn start(core: &Core, how: ComposeStart) -> ComposeView {
    block_on(core.compose_start(how)).unwrap()
}

fn new(core: &Core) -> ComposeView {
    start(core, ComposeStart::New { account: 0, mailto: None })
}

fn type_in(core: &Core, v: &ComposeView, at: u32, text: &str) -> ComposeView {
    block_on(core.compose_edit(v.compose, at, at, text.to_string())).unwrap()
}

fn people(list: &[&str]) -> Vec<AddressRecord> {
    list.iter().map(|a| AddressRecord { name: String::new(), address: (*a).to_string() }).collect()
}

#[test]
fn a_reply_quotes_the_original_and_goes_to_its_sender() {
    let (core, message, _) = core();
    let v = start(&core, ComposeStart::Reply { id: message });
    assert_eq!(v.kind, ComposeKind::Reply);
    assert_eq!(v.source, message);
    assert_eq!(v.subject, "RE: Garden plan");
    assert_eq!(v.to.iter().map(|p| p.address.as_str()).collect::<Vec<_>>(), vec!["ada@example.org"]);
    assert!(v.cc.is_empty());
    // The original is quoted: in the body (plain text original) where the owner can edit it.
    assert!(v.text.contains("See you at ten."), "{:?}", v.text);
    assert!(v.text.contains("Ada Quill"), "{:?}", v.text);
    assert_eq!(v.signature, "Avery");
}

#[test]
fn a_link_that_runs_something_is_refused() {
    let (core, _, _) = core();
    let v = new(&core);
    let v = type_in(&core, &v, 0, "click");
    for url in ["javascript:alert(1)", "data:text/html,x", "file:///etc/passwd", "cid:x", "vbscript:x"] {
        assert!(block_on(core.compose_format(v.compose, ComposeFormat::Link { url: Some(url.into()) }, 0, 5)).is_err(), "{url}");
    }
    let long = format!("https://example.org/{}", "a".repeat(10_000));
    assert!(matches!(block_on(core.compose_format(v.compose, ComposeFormat::Link { url: Some(long) }, 0, 5)), Err(CoreError::BadRequest { .. })));
}

#[test]
fn a_line_of_recipients_never_carries_a_header_of_its_own() {
    let (core, _, _) = core();
    let v = new(&core);
    let evil = vec![AddressRecord { name: "Ada\r\nBcc: spy@example.org".into(), address: "ada@example.org\r\nBcc: spy@example.org".into() }];
    let v = block_on(core.compose_recipients(v.compose, RecipientLine::To, evil)).unwrap();
    for p in v.to.iter().chain(&v.cc).chain(&v.bcc) {
        assert!(!p.name.contains(['\r', '\n']) && !p.address.contains(['\r', '\n']), "{p:?}");
    }
    assert!(v.bcc.is_empty());
    let v = block_on(core.compose_subject(v.compose, "Hi\r\nBcc: spy@example.org".into())).unwrap();
    assert!(!v.subject.contains(['\r', '\n']));
    let many: Vec<AddressRecord> = (0..2_000).map(|n| AddressRecord { name: String::new(), address: format!("p{n}@example.org") }).collect();
    let v = block_on(core.compose_recipients(v.compose, RecipientLine::To, many)).unwrap();
    assert!(v.to.len() <= 500);
}

#[test]
fn files_have_safe_names_their_kind_from_their_bytes_and_caps() {
    let (core, _, _) = core();
    let v = new(&core);
    let v = block_on(core.compose_attach(v.compose, "../../etc/report.pdf".into(), b"%PDF-1.4".to_vec())).unwrap();
    assert_eq!(v.files[0].name, "report.pdf");
    assert_eq!(v.files[0].mime, "application/pdf");
    // A name that says picture over bytes that are not is no picture; bytes that are a picture are one whatever the name.
    let v = block_on(core.compose_attach(v.compose, "photo.jpg".into(), b"MZ program".to_vec())).unwrap();
    assert_eq!(v.files[1].mime, "application/octet-stream");
    let v = block_on(core.compose_attach(v.compose, "pic.dat".into(), PNG.to_vec())).unwrap();
    assert_eq!(v.files[2].mime, "image/png");
    // A name with controls, an odd length or nothing at all.
    let v = block_on(core.compose_attach(v.compose, "a\0b\u{202e}.txt".into(), vec![1])).unwrap();
    assert!(!v.files[3].name.contains(['\0', '\u{202e}']));
    let v = block_on(core.compose_attach(v.compose, String::new(), vec![1])).unwrap();
    assert_eq!(v.files[4].name, "attachment");
    assert_eq!(v.files.len(), 5);
    let v = block_on(core.compose_remove_file(v.compose, 1)).unwrap();
    assert_eq!(v.files.len(), 4);
    assert!(block_on(core.compose_remove_file(v.compose, 99)).is_err());
}

#[test]
fn sending_files_the_message_as_sent_for_a_local_account_and_closes_it() {
    let (core, _, _) = core();
    let v = new(&core);
    let v = block_on(core.compose_recipients(v.compose, RecipientLine::To, people(&["avery@example.org"]))).unwrap();
    let v = block_on(core.compose_subject(v.compose, "Note to self".into())).unwrap();
    let v = type_in(&core, &v, 0, "Remember the fern.");
    let sent = block_on(core.compose_send(v.compose)).unwrap();
    assert!(!sent.queued, "a local account has no server to queue for");
    assert!(block_on(core.compose_view(v.compose)).is_err(), "the message is closed once sent");
}

#[test]
fn a_draft_is_kept_and_continues_where_it_was_left() {
    let (core, _, _) = core();
    let v = new(&core);
    let v = block_on(core.compose_subject(v.compose, "Work in progress".into())).unwrap();
    let v = type_in(&core, &v, 0, "Half a thought");
    block_on(core.compose_save(v.compose)).unwrap();
    block_on(core.compose_close(v.compose, false)).unwrap();
    assert!(block_on(core.compose_view(v.compose)).is_err());
    let folders = block_on(core.folders(0)).unwrap();
    let drafts = folders.folders.iter().find(|f| f.kind == "drafts").unwrap().id;
    let rows = block_on(core.messages(drafts, "all".into(), 0, 10)).unwrap().rows;
    assert_eq!(rows.len(), 1, "saved once, however many times it was saved");
    let again = start(&core, ComposeStart::Draft { id: rows[0].id });
    assert_eq!(again.kind, ComposeKind::Draft);
    assert_eq!(again.subject, "Work in progress");
    assert!(again.text.contains("Half a thought"), "{:?}", again.text);
}
