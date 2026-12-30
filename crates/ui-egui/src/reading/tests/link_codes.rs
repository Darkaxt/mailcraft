// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tracking codes come off a link from somebody else when it is opened or its address copied,
//! and nowhere else (#3492).
//!
//! The people and hosts are invented.

use egui_kittest::kittest::Queryable;
use mailcraft_engine::agent::Verdict;
use mailcraft_model::Body;

use super::*;

const WRITTEN: &str = "https://shop.example/offer?id=7&utm_source=letter&fbclid=abc";
const LIST: &str = "https://news.example/u/7f3a?utm_source=letter";

/// A window with one message that links to [`WRITTEN`] and to its list's [`LIST`].
fn app() -> (MailApp, u64) {
    let mut mailbox = Mailbox::with_local_account("Avery Quinn", "avery@lumen-works.example");
    served_by_example_org(&mut mailbox);
    let inbox = mailbox.inbox().unwrap();
    let id = mailbox
        .add_message(Message {
            folder: inbox,
            subject: "Offer".into(),
            date: NOW - 3_600,
            // As mail from a list that passed the server's checks, so that Unsubscribe is offered.
            from: Address::new("Lumen Shop", "offers@news.example"),
            uid: 1,
            hops_kept: true,
            headers: vec![
                ("Authentication-Results".into(), "mx.example.org; dkim=pass header.d=news.example; dmarc=pass header.from=news.example".into()),
                ("List-Unsubscribe".into(), format!("<{LIST}>")),
                ("Received".into(), "from mail.news.example by mx.example.org with ESMTPS id 1".into()),
            ],
            body: Body {
                html: Some(format!(
                    "<p><a href=\"{}\">See the offer</a></p><p><a href=\"{LIST}\">Leave the list</a></p>",
                    WRITTEN.replace('&', "&amp;")
                )),
                ..Body::default()
            },
            ..Message::default()
        })
        .unwrap();
    let mut app = MailApp::new(Session::at(mailbox, NOW, 0), Services::default());
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    (app, id)
}

fn urls(commands: &[egui::OutputCommand]) -> Vec<String> {
    commands.iter().filter_map(|c| if let egui::OutputCommand::OpenUrl(open) = c { Some(open.url.clone()) } else { None }).collect()
}

/// A press and its release where `at` is, and what that asked to be opened.
fn click(harness: &mut Window, at: egui::Pos2) -> Vec<String> {
    harness.event(egui::Event::PointerMoved(at));
    harness.run_steps(2);
    let mut asked = Vec::new();
    for pressed in [true, false] {
        harness.event(button(at, egui::PointerButton::Primary, pressed, egui::Modifiers::NONE));
        harness.step();
        asked.extend(urls(&harness.output().platform_output.commands));
    }
    harness.run_steps(2);
    asked
}

fn right_click(harness: &mut Window, at: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(at));
    harness.run_steps(2);
    for pressed in [true, false] {
        harness.event(button(at, egui::PointerButton::Secondary, pressed, egui::Modifiers::NONE));
        harness.step();
    }
    harness.run_steps(2);
}

fn on(harness: &Window, id: u64, words: &str) -> egui::Pos2 {
    gap(harness, id, words, 2) + egui::vec2(1.0, 0.0)
}

fn copy_address(harness: &mut Window, params: serde_json::Value) -> String {
    harness.state_mut().execute("ui.copyLinkAddress", params).unwrap();
    copied_within(harness, 3).unwrap()
}

#[test]
fn the_senders_unsubscribe_address_is_never_touched() {
    let (app, id) = app();
    let mut harness = window(app, (1280.0, 900.0));
    select(&mut harness, id);
    let at = on(&harness, id, "Leave the list");
    assert_eq!(click(&mut harness, at), [LIST]);
    assert_eq!(copy_address(&mut harness, json!({"url": LIST})), LIST);
    right_click(&mut harness, at);
    assert!(harness.query_by_label("Open Original Link").is_none());
    // Nor by Unsubscribe itself, which opens the sender's page as it is.
    harness.state_mut().execute("ui.unsubscribe", json!({"message": id})).unwrap();
    harness.step();
    assert_eq!(urls(&harness.output().platform_output.commands), [LIST]);
}

/// (The fork: as any plain setting; the owner is asked about what deletes or can't be undone.)
#[test]
fn an_agent_changes_the_setting_without_a_question() {
    let (app, _) = app();
    let verdict = mailcraft_engine::agent::check(&app.session, "ui.removeTrackingCodes", &json!({"value": false}), &[]);
    assert!(matches!(verdict, Verdict::Run));
}

/// What a reply, a forward and an exported file carry is the link as it was written.
#[test]
fn a_reply_a_forward_and_an_export_keep_the_link_to_the_byte() {
    let written = format!("href=\"{}\"", WRITTEN.replace('&', "&amp;"));
    let (mut app, id) = app();
    for command in ["mail.reply", "mail.forward"] {
        app.execute(command, json!({"id": id})).unwrap();
        app.execute("compose.set", json!({"to": "sam@lumen-works.example"})).unwrap();
        let sent = app.execute("compose.send", json!({})).unwrap()["id"].as_u64().unwrap();
        let html = app.session.mailbox.message(sent).unwrap().body.html.clone().unwrap();
        assert!(html.contains(&written), "{command}: {html}");
    }
    let before = app.session.mailbox.message(id).unwrap().body.html.clone();
    let inbox = app.session.mailbox.inbox().unwrap();
    let data = app.execute("file.exportFolder", json!({"id": inbox})).unwrap()["data"].as_str().unwrap().to_string();
    let mut other = MailApp::new(Session::at(Mailbox::with_local_account("Sam", "sam@lumen-works.example"), NOW, 0), Services::default());
    other.execute("file.import", json!({"name": "inbox.mbox", "data": data})).unwrap();
    let mailbox = &other.session.mailbox;
    assert!(mailbox.folders.iter().any(|folder| mailbox.messages_in(folder.id).any(|m| m.body.html == before)), "{before:?}");
}
