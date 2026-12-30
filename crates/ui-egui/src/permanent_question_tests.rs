// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A question whose yes deletes for good has a red button to go ahead, to stress that it can't be
//! undone (#3342); and Empty Folder on Deleted Items says which folders stay.

use mailcraft_model::{Account, AccountKind, FolderKind, Id, Message};
use serde_json::json;

use crate::MailApp;
use crate::dialogs::{Question, confirmation};
use crate::people_view::testing;

fn window() -> testing::Window {
    let mut w = testing::window("view.mail");
    w.state_mut().execute("ui.dismissReminder", json!({"all": true})).unwrap();
    w
}

fn account(app: &mut MailApp, kind: AccountKind) -> (Id, Id) {
    let mb = &mut app.session.mailbox;
    let id = mb.add_account(Account { email: "noor@example.org".into(), kind, ..Default::default() });
    (mb.folder_of_kind(id, FolderKind::Inbox).unwrap(), mb.folder_of_kind(id, FolderKind::Deleted).unwrap())
}

fn folder(app: &mut MailApp, parent: Id, name: &str) -> Id {
    let account = app.session.mailbox.folder(parent).unwrap().account;
    app.session.mailbox.add_folder(account, Some(parent), name).unwrap()
}

fn mail(app: &mut MailApp, folder: Id) -> Id {
    app.session.mailbox.add_message(Message { folder, subject: "Mail".into(), ..Default::default() }).unwrap()
}

fn ask(app: &MailApp, command: &str, params: serde_json::Value) -> Option<Question> {
    confirmation(app, command, &params)
}

#[test]
fn only_a_question_that_deletes_for_good_has_the_red_button() {
    let mut w = window();
    let app = w.state_mut();
    let (inbox, bin) = account(app, AccountKind::Local);
    let clients = folder(app, inbox, "Clients");
    let m = mail(app, clients);
    mail(app, bin);
    let contact = app.session.mailbox.contacts.keys().next().copied().unwrap();
    // Red: for good.
    assert!(ask(app, "mail.deletePermanently", json!({"id": m})).unwrap().permanent, "Delete Permanently");
    assert!(ask(app, "folder.empty", json!({"id": bin})).unwrap().permanent, "Empty Folder, Deleted Items");
    assert!(ask(app, "people.delete", json!({"id": contact})).unwrap().permanent, "Delete Contact");
    let kept = mail(app, bin);
    assert!(ask(app, "mail.delete", json!({"id": kept})).unwrap().permanent, "Delete in Deleted Items");
    for in_browser in [false, true] {
        assert!(crate::data_removal::question(in_browser).permanent, "Remove MailCraft's Data, in the browser {in_browser}");
    }
    // Not red: to Deleted Items, or not a deletion.
    let to_bin = ask(app, "folder.empty", json!({"id": clients})).unwrap();
    assert!(!to_bin.permanent, "Empty Folder to Deleted Items");
    assert!(!ask(app, "folder.delete", json!({"id": clients})).unwrap().permanent, "Delete Folder to Deleted Items");
    app.execute("folder.delete", json!({"id": clients})).unwrap();
    assert!(ask(app, "folder.delete", json!({"id": clients})).unwrap().permanent, "Delete Folder for good");
    let account = app.session.mailbox.folder(bin).unwrap().account;
    assert!(!ask(app, "account.remove", json!({"id": account})).unwrap().permanent, "Remove Account");
}

fn kept_archive(app: &mut MailApp, bin: Id, mails: usize) -> Id {
    let mb = &mut app.session.mailbox;
    let archive = mb.folder_of_kind(mb.folder(bin).unwrap().account, FolderKind::Archive).unwrap();
    mb.folder_mut(archive).unwrap().set_parent(Some(bin));
    for _ in 0..mails {
        mail(app, archive);
    }
    archive
}

#[test]
fn emptying_deleted_items_says_which_standard_folders_with_mail_stay() {
    let mut w = window();
    let app = w.state_mut();
    let (_, bin) = account(app, AccountKind::Local);
    let clients = folder(app, bin, "Clients");
    mail(app, clients);
    // An Archive without mail: nothing to say.
    let archive = kept_archive(app, bin, 0);
    let text = ask(app, "folder.empty", json!({"id": bin})).unwrap().text;
    assert_eq!(text, "Everything in \"Deleted Items\" will be permanently deleted: 1 message, 1 folder.");
    // With mail, after what is deleted.
    mail(app, archive);
    let text = ask(app, "folder.empty", json!({"id": bin})).unwrap().text;
    assert_eq!(text, "Everything in \"Deleted Items\" will be permanently deleted: 1 message, 1 folder. \"Archive\" and the mail in it stay.");
    // Another one that stays: one sentence each.
    let theirs = folder(app, bin, "Theirs");
    app.session.mailbox.folder_mut(theirs).unwrap().server = Some(mailcraft_model::ServerFolder { well_known: true, ..Default::default() });
    mail(app, theirs);
    let text = ask(app, "folder.empty", json!({"id": bin})).unwrap().text;
    assert!(text.ends_with("1 folder. \"Archive\" and the mail in it stay. \"Theirs\" and the mail in it stay."), "{text}");
    // Not on a question that goes to Deleted Items, nor on Delete Folder.
    let inbox = app.session.mailbox.folder_of_kind(app.session.mailbox.folder(bin).unwrap().account, FolderKind::Inbox).unwrap();
    mail(app, inbox);
    assert!(!ask(app, "folder.empty", json!({"id": inbox})).unwrap().text.contains("stay"));
    assert!(!ask(app, "folder.delete", json!({"id": clients})).unwrap().text.contains("stay"));
}
