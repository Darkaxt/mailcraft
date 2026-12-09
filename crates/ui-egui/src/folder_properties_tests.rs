// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Folder Properties (#314) in the window: General for a folder and for an account, AutoArchive
//! and Synchronization, and Folder Size over them: sorted by its columns, a folder's name going to that folder,
//! Escape and Enter closing it before the tabs.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use mailcraft_engine::Session;
use mailcraft_model::{AccountKind, FolderKind, Id, ServerFolder};
use serde_json::json;

use super::{Archiving, FolderProperties, Tab};
use crate::dialogs::Dialog;
use crate::{MailApp, Services};

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;

/// The sample mailbox, with a folder of the owner's own under the first account's Inbox; the
/// account, its Inbox and that folder.
fn app() -> (MailApp, Id, Id, Id) {
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    app.autosave = false;
    let account = app.session.mailbox.accounts[0].id;
    let inbox = app.session.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let reports = app.session.run("folder.new", &json!({"name": "Quarterly reports", "parent": inbox})).unwrap()["id"].as_u64().unwrap();
    (app, account, inbox, reports)
}

fn open(app: &MailApp) -> &FolderProperties {
    match app.dialog.as_ref() {
        Some(Dialog::FolderProperties(d)) => d,
        _ => panic!("Folder Properties isn't open"),
    }
}

fn window(app: MailApp) -> Harness<'static, MailApp> {
    window_of(app, egui::vec2(1280.0, 900.0))
}

fn window_of(app: MailApp, size: egui::Vec2) -> Harness<'static, MailApp> {
    let mut harness = Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(size).build_ui_state(
        |ui, app: &mut MailApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    harness.run_steps(4);
    harness
}

fn click(h: &mut Harness<'static, MailApp>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

fn heading(app: &MailApp, account: Id) -> String {
    crate::nav::heading_name(app, app.session.mailbox.account(account).unwrap())
}

/// Properties opens on General: the folder's name, what kind of folder it is, where it is, and
/// what it holds itself. Folder Size's table is ready for its button.
#[test]
fn the_owner_gets_general_for_a_folder_and_a_script_gets_the_answer() {
    let (mut a, account, inbox, reports) = app();
    assert_eq!(a.run("folder.properties", json!({"id": inbox})).unwrap()["pending"], "folderProperties");
    let account_name = heading(&a, account);
    let unread = a.session.mailbox.messages.values().filter(|m| m.folder == inbox && !m.read).count() as u64;
    let d = open(&a);
    assert_eq!((d.title.as_str(), d.tab, d.size_open), ("Inbox Properties", Tab::General, false));
    let g = &d.general;
    assert_eq!((g.name.as_str(), g.kind.as_str(), g.location.as_deref()), ("Inbox", "Mail folder: the account's Inbox", Some(account_name.as_str())));
    assert_eq!((g.messages, g.unread), (a.session.mailbox.count(inbox) as u64, unread));
    assert_eq!(d.size.rows.first().map(|r| r.id), Some(inbox));
    let row = d.size.rows.iter().find(|r| r.id == reports).unwrap();
    assert_eq!((row.depth, row.name.as_str(), row.path.as_str()), (1, "Quarterly reports", "Inbox › Quarterly reports"));
    let held: u64 = d.size.rows.iter().map(|r| r.own.messages).sum();
    assert_eq!(d.size.total.messages, held);
    // Without an id, the folder in view: one of the owner's own, under the Inbox.
    a.dialog = None;
    a.run("folder.select", json!({"id": reports})).unwrap();
    a.run("folder.properties", json!({})).unwrap();
    let d = open(&a);
    assert_eq!(d.title, "Quarterly reports Properties");
    assert_eq!((d.general.kind.as_str(), d.general.location.clone()), ("Mail folder", Some(format!("{account_name} › Inbox"))));
    // A script or an agent gets the answer, and no dialog.
    a.dialog = None;
    let answer = a.execute("folder.properties", json!({"id": inbox})).unwrap();
    assert_eq!(answer["folder"], inbox);
    assert!(a.dialog.is_none());
    // Nothing to open for what isn't there.
    assert!(a.execute("ui.dialog", json!({"name": "folderProperties", "id": 999_999})).is_err());
    assert!(a.execute("ui.dialog", json!({"name": "folderProperties", "account": 999_999})).is_err());
    assert!(a.dialog.is_none());
    // Run by the owner for what isn't there, the engine's refusal is said in the status bar and,
    // as for any command the owner ran by hand, in a message box.
    a.by_hand = true;
    let refused = a.run("folder.properties", json!({"id": 999_999})).unwrap_err();
    assert!(a.dialog.is_none());
    assert_eq!(a.status_msg.as_ref().map(|(m, _)| m.as_str()), Some(refused.as_str()));
    assert_eq!(a.refused.as_deref(), Some(refused.as_str()));
}

/// An account's Properties: General says what kind of account it is (its servers with it) and
/// what all of its folders hold, with no Location (nothing is above an account), and Folder Size
/// lists them all.
#[test]
fn an_account_has_general_and_all_its_folders() {
    let (mut a, account, inbox, _) = app();
    a.run("folder.properties", json!({"account": account})).unwrap();
    let name = heading(&a, account);
    let acc = a.session.mailbox.account(account).unwrap();
    let kind = crate::backstage::account_detail(&a, acc);
    let mine = a.session.mailbox.messages.values().filter(|m| m.account == account).count() as u64;
    let folders = a.session.mailbox.folders.iter().filter(|f| f.account == account).count();
    let d = open(&a);
    assert_eq!(d.title, format!("{name} Properties"));
    assert_eq!((d.general.name.as_str(), d.general.kind.as_str(), d.general.location.as_deref()), (name.as_str(), kind.as_str(), None));
    assert_eq!((d.general.messages, d.size.total.messages), (mine, mine));
    assert_eq!(d.size.rows.len(), folders);
    assert_eq!(d.size.rows[0].id, inbox);
    let h = window(a);
    assert!(h.query_by_label("Type").is_some() && h.query_by_label("Location").is_none());
}

/// General, AutoArchive and Synchronization in the window, for a folder only on this computer;
/// Outlook's Policy and Permissions aren't there.
#[test]
fn general_autoarchive_and_synchronization() {
    let (mut a, _, inbox, _) = app();
    a.run("folder.properties", json!({"id": inbox})).unwrap();
    let mut h = window(a);
    for label in ["Name", "Type", "Location", "Messages", "Unread", "Mail folder: the account's Inbox", "Folder Size…"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    assert!(h.query_by_label("Policy").is_none() && h.query_by_label("Permissions").is_none());
    let says = [(Tab::AutoArchive, "This is only on this computer."), (Tab::Synchronization, "Only on this computer")];
    for (tab, said) in says {
        click(&mut h, tab.label());
        assert_eq!(open(h.state()).tab, tab);
        assert!(h.query_by_label(said).is_some(), "{tab:?}");
        assert!(h.query_by_label("Folder Size…").is_none(), "{tab:?}");
    }
    assert!(h.query_by_label("On the server").is_none(), "no server: no server's count");
    click(&mut h, "General");
    assert!(h.query_by_label("Folder Size…").is_some());
}

/// A Microsoft account's folder: AutoArchive has the account's choice of years (off until the
/// owner turns backups on), Deleted Items says its mail stays in the cloud, and Synchronization
/// has the server's count.
#[test]
fn a_microsoft_folder_has_the_old_mail_choice_and_the_servers_count() {
    let (mut a, account, inbox, _) = app();
    {
        let mb = &mut a.session.mailbox;
        mb.account_mut(account).unwrap().kind = AccountKind::Microsoft;
        for kind in [FolderKind::Inbox, FolderKind::Deleted] {
            let f = mb.folder_of_kind(account, kind).unwrap();
            mb.folder_mut(f).unwrap().server = Some(ServerFolder { id: format!("F-{kind:?}"), ..Default::default() });
        }
    }
    let deleted = a.session.mailbox.folder_of_kind(account, FolderKind::Deleted).unwrap();
    a.run("folder.properties", json!({"id": deleted})).unwrap();
    assert_eq!(open(&a).archiving, Archiving::Stays);
    a.dialog = None;
    a.run("folder.properties", json!({"account": account})).unwrap();
    assert_eq!(open(&a).archiving, Archiving::Account);
    a.dialog = None;
    a.run("folder.properties", json!({"id": inbox})).unwrap();
    assert_eq!(open(&a).archiving, Archiving::Account);
    assert!(open(&a).sync.on_server && open(&a).sync.offline.is_some());
    a.ui.backups = false;
    let mut h = window(a);
    click(&mut h, Tab::AutoArchive.label());
    // (The line's name is painted, as File › Options' rows are: the choice is found by its place.)
    assert!(h.query_by_label("This works for Microsoft accounts only.").is_none());
    assert!(h.state().hit.rect("propertiesArchive", account).is_some(), "the choice of years");
    assert!(h.query_by_label("Turn on backups first.").is_some());
    click(&mut h, Tab::Synchronization.label());
    for label in ["On the server and on this computer", "On the server", "Not counted yet", "Mail to keep offline"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
}

fn right_click(h: &mut Harness<'static, MailApp>, pos: egui::Pos2) {
    h.event(egui::Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
}

/// Properties… in the right-click menu of a folder and of an account's heading opens Properties
/// for it.
#[test]
fn properties_opens_from_a_folders_and_an_accounts_right_click_menu() {
    for heading_menu in [false, true] {
        let (a, account, _, reports) = app();
        let mut h = window(a);
        let rect = if heading_menu { h.state().hit.rect("folderHeading", account) } else { h.state().hit.rect("folder", reports) };
        right_click(&mut h, rect.unwrap_or_else(|| panic!("no row on screen (heading: {heading_menu})")).center());
        click(&mut h, "Properties…");
        let d = open(h.state());
        assert_eq!(d.tab, Tab::General);
        if heading_menu {
            assert_eq!(d.general.name, heading(h.state(), account));
            assert_eq!(d.size.rows.len(), h.state().session.mailbox.folders.iter().filter(|f| f.account == account).count());
        } else {
            assert_eq!(d.title, "Quarterly reports Properties");
            assert_eq!(d.size.rows.iter().map(|r| r.id).collect::<Vec<_>>(), [reports]);
        }
    }
}
