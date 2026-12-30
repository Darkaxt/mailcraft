// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Addresses an HTML message has as ordinary text are links where it is read (#3259); the check of
//! links that go somewhere other than their text says goes on looking at the sender's alone.
//!
//! The people, hosts and addresses are invented.

use mailcraft_engine::Session;
use mailcraft_model::{FolderKind, Mailbox, Message};
use serde_json::json;

use super::{NOW, Window, html_message, window};
use crate::reading::Place;
use crate::reading::layout::{ItemKind, TextLink};
use crate::reading::view;
use crate::reading::warnings::mismatched;
use crate::{MailApp, Services};

fn mail(html: &str) -> Message {
    html_message(0, ("Ada Lovelace", "ada.lovelace@example.org"), "Links", html)
}

/// A window with one message, of `html`, open in the reading pane.
fn open(html: &str) -> (Window, u64) {
    let mut mailbox = Mailbox::with_local_account("Avery Quinn", "avery@lumen.example");
    let account = mailbox.accounts[0].id;
    let folder = mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let id = mailbox.add_message(Message { account, folder, ..mail(html) }).unwrap();
    let mut session = Session::at(mailbox, NOW, 0);
    session.run("folder.select", &json!({"id": folder})).unwrap();
    let mut app = MailApp::new(session, Services::default());
    app.autosave = false;
    let mut harness = window(app, (1280.0, 900.0));
    harness.state_mut().execute("mail.select", json!({"id": id})).unwrap();
    harness.run_steps(4);
    (harness, id)
}

/// The links of the message `id` laid out in the pane.
fn laid_links(harness: &Window, id: u64) -> Vec<TextLink> {
    view::with_laid(&harness.ctx, Place::Pane, id, |laid| {
        laid.items.iter().filter_map(|i| if let ItemKind::Text(text) = &i.kind { Some(text.links.clone()) } else { None }).flatten().collect()
    })
    .unwrap()
}

#[test]
fn a_found_link_is_never_marked_and_the_senders_still_is() {
    // The sender's link says one place and goes to another; its real address stands in the text
    // too, where MailCraft's link says what it opens.
    let (mut harness, id) = open(
        "<p><a href=\"https://parcel.example/x\">bank.example/account</a> is not https://parcel.example/x</p><p>https://bank.example/account</p>",
    );
    let message = harness.state().session.mailbox.messages.get(&id).unwrap().clone();
    let flagged = mismatched(harness.state_mut(), &message);
    assert_eq!(flagged, ["https://parcel.example/x"]);
    let marked: Vec<_> = laid_links(&harness, id).iter().map(|link| (link.url.to_string(), view::is_flagged(link, &flagged))).collect();
    assert_eq!(
        marked,
        [
            ("https://parcel.example/x".to_string(), true),
            ("https://parcel.example/x".to_string(), false),
            ("https://bank.example/account".to_string(), false)
        ]
    );
}

#[test]
fn addresses_in_the_text_raise_no_warning_and_hide_none() {
    let (mut harness, id) = open("<p>www.example.org, https://lumen.example/a and ada.lovelace@example.org</p>");
    assert_eq!(laid_links(&harness, id).len(), 3);
    let message = harness.state().session.mailbox.messages.get(&id).unwrap().clone();
    assert!(mismatched(harness.state_mut(), &message).is_empty());
    // More addresses than the check looks at links, before the one link that deceives.
    let html = format!(
        "<p>{}</p><p><a href=\"https://parcel.example/x\">bank.example/account</a></p>",
        "https://example.org/a ".repeat(mailcraft_model::sender_warnings::MAX_LINKS + 10)
    );
    let (mut harness, id) = open(&html);
    let message = harness.state().session.mailbox.messages.get(&id).unwrap().clone();
    assert_eq!(mismatched(harness.state_mut(), &message), ["https://parcel.example/x"]);
}
