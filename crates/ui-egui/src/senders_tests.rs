// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Folder › Clean Up › Senders (#1207, part 3): the list of a folder's senders, and what its
//! buttons hand on once it has closed.
//!
//! The people, lists and hosts are invented.

use egui_kittest::kittest::Queryable;
use mailcraft_engine::Session;
use mailcraft_model::{Address, FolderKind, Mailbox, Message};
use serde_json::json;

use crate::dialogs::Dialog;
use crate::{MailApp, Services};

fn window(app: MailApp) -> egui_kittest::Harness<'static, MailApp> {
    let mut harness =
        egui_kittest::Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(1280.0, 900.0)).build_ui_state(
            |ui, app: &mut MailApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
    harness.run_steps(2);
    harness
}

const NOW: i64 = 1_791_993_600;

/// The hop at which the account's server took the mail in: what it wrote of it lies above.
const INTAKE: &str = "from mail.sender.example (mail.sender.example [198.51.100.7]) by mx.example.org with ESMTPS id 1";

/// A window on Avery's mailbox whose Inbox has mail from three senders: two from the list (one
/// read), one from a shop, one unvouched from a "bank". The ids, in that order.
fn app() -> (MailApp, Vec<u64>) {
    let mut mailbox = Mailbox::with_local_account("Avery Quinn", "avery@lumen-works.example");
    for account in &mut mailbox.accounts {
        account.kind = mailcraft_model::AccountKind::Imap;
        account.incoming = Some(mailcraft_model::Server { host: "imap.example.org".into(), port: 993, security: mailcraft_model::Security::Tls });
    }
    let inbox = mailbox.inbox().unwrap();
    let mail = [
        ("letter@news.example", "<https://news.example/leave>", true, true, 7_200),
        ("letter@news.example", "<https://news.example/leave>", true, false, 3_600),
        ("deals@shop.example", "<mailto:leave@shop.example>", true, false, 5_000),
        ("alerts@bank.example", "<https://bank.example/u>", false, false, 100),
    ];
    let mut ids = Vec::new();
    for (n, (from, list, vouched, read, ago)) in mail.into_iter().enumerate() {
        let domain = from.rsplit_once('@').map_or("", |(_, d)| d);
        let mut headers = vec![("List-Unsubscribe".to_string(), list.to_string())];
        if vouched {
            headers.push(("Authentication-Results".into(), format!("mx.example.org; dmarc=pass header.from={domain}")));
        }
        // What the account's server wrote lies above the hop where it took the mail in.
        headers.push(("Received".into(), INTAKE.into()));
        let m = Message {
            folder: inbox,
            from: Address::new("", from),
            subject: format!("issue {n}"),
            uid: n as u32 + 1,
            date: NOW - ago,
            read,
            headers,
            // Split as a message read by this version is.
            hops_kept: true,
            ..Message::default()
        };
        ids.push(mailbox.add_message(m).unwrap());
    }
    let mut app = MailApp::new(Session::at(mailbox, NOW, 0), Services::default());
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    app.session.view.folder = inbox;
    (app, ids)
}

fn senders(app: &mut MailApp) -> &mut crate::senders::Senders {
    match &mut app.dialog {
        Some(Dialog::Senders(d)) => d,
        _ => panic!("Senders isn't open"),
    }
}

#[test]
fn delete_all_takes_every_message_of_the_ticked_senders_to_deleted_items() {
    let (mut app, ids) = app();
    app.run("mail.senders", json!({})).unwrap();
    senders(&mut app).ticked.insert("letter@news.example".to_string());
    let mut harness = window(app);
    harness.run_steps(2);
    harness.get_by_label("Delete All").click();
    harness.run_steps(3);
    let app = harness.state();
    let deleted = app.session.mailbox.folders.iter().find(|f| f.kind == FolderKind::Deleted).map(|f| f.id).unwrap();
    let folder_of = |id: u64| app.session.mailbox.message(id).map(|m| m.folder);
    assert_eq!((folder_of(ids[0]), folder_of(ids[1])), (Some(deleted), Some(deleted)));
    assert_ne!(folder_of(ids[2]), Some(deleted), "the other senders' mail stays");
    assert!(app.dialog.is_none());
}

#[test]
fn more_messages_than_one_command_takes_are_refused_whole_never_cut_short() {
    let max = mailcraft_engine::p::MAX_IDS;
    let all: Vec<u64> = (1..=max as u64).collect();
    assert_eq!(crate::senders::whole(all.clone()), Ok(all));
    let over: Vec<u64> = (1..=max as u64 + 1).collect();
    let why = crate::senders::whole(over).unwrap_err();
    assert!(why.contains("100001") && why.contains("100000"), "{why}");
}

#[test]
fn delete_all_and_move_all_over_the_limit_do_nothing_and_say_why_in_the_dialog() {
    let (mut app, ids) = app();
    let inbox = app.session.view.folder;
    for n in 0..mailcraft_engine::p::MAX_IDS {
        let m =
            Message { folder: inbox, from: Address::new("", "letter@news.example"), uid: 100 + n as u32, date: NOW - 10_000, ..Message::default() };
        app.session.mailbox.add_message(m).unwrap();
    }
    app.run("mail.senders", json!({})).unwrap();
    senders(&mut app).ticked.insert("letter@news.example".to_string());
    let mut harness = window(app);
    harness.run_steps(2);
    for button in ["Delete All", "Move All…"] {
        harness.get_by_label(button).click();
        harness.run_steps(3);
        assert!(harness.query_all_by_label_contains("Nothing was done").next().is_some(), "{button}");
        let app = harness.state();
        assert!(matches!(app.dialog, Some(Dialog::Senders(_))), "{button}: the dialog stays open");
        assert!(app.session.mailbox.message(ids[0]).is_some_and(|m| m.folder == inbox), "{button}: nothing moved");
        assert!(app.session.sel.messages.len() < 2, "{button}: nothing selected");
    }
}
