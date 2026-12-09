// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1200: a standard folder is named by its kind (`inbox`, `sent`…) in `mail.list` and
//! `folder.select`, whatever the mailbox's language calls it; a path still works, and digits
//! that name no folder are an id.

use mailcraft_model::{FolderKind, Id};
use serde_json::{Value, json};

use crate::{Session, sample};

const NOW: i64 = 1_791_993_600;

/// The sample mailbox with its standard folders named as a German Microsoft 365 mailbox names
/// them, and the account's Inbox and Sent Items.
fn german() -> (Session, Id, Id) {
    let mut s = Session::at(sample::mailbox(NOW, 0), NOW, 0);
    let account = s.mailbox.default_account().unwrap().id;
    let names = [(FolderKind::Inbox, "Posteingang"), (FolderKind::Sent, "Gesendete Elemente"), (FolderKind::Deleted, "Gelöschte Elemente")];
    for (kind, name) in names {
        let id = s.mailbox.folder_of_kind(account, kind).unwrap();
        s.mailbox.folder_mut(id).unwrap().name = name.into();
    }
    let (inbox, sent) = (s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap(), s.mailbox.folder_of_kind(account, FolderKind::Sent).unwrap());
    (s, inbox, sent)
}

/// The folder `mail.list` read for these params: its messages' folder.
fn listed_folder(s: &mut Session, params: Value) -> Id {
    let listed = s.run("mail.list", &params).unwrap_or_else(|e| panic!("{params}: {e}"));
    let ids: Vec<Id> = listed["messages"].as_array().unwrap().iter().map(|m| m["id"].as_u64().unwrap()).collect();
    let folders: std::collections::BTreeSet<Id> = ids.iter().map(|id| s.mailbox.message(*id).unwrap().folder).collect();
    assert_eq!(folders.len(), 1, "{params}: one folder's list, {folders:?}");
    folders.into_iter().next().unwrap()
}

/// The issue's case: English names on a German mailbox reach its folders by their kind, in any
/// case, and the window's folder stays where it was.
#[test]
fn a_kind_reaches_the_folder_whatever_it_is_called() {
    let (mut s, inbox, sent) = german();
    let in_view = s.view.folder;
    assert_eq!(listed_folder(&mut s, json!({"folder": "Inbox"})), inbox);
    assert_eq!(listed_folder(&mut s, json!({"folder": "sent"})), sent);
    assert_eq!(listed_folder(&mut s, json!({"folder": " SENT "})), sent);
    assert_eq!(s.view.folder, in_view, "mail.list doesn't move the window");
    // The names it has still work, as paths.
    assert_eq!(listed_folder(&mut s, json!({"folder": "Gesendete Elemente"})), sent);
    // And folder.select takes the same.
    s.run("folder.select", &json!({"folder": "sent"})).unwrap();
    assert_eq!(s.view.folder, sent);
    s.run("folder.select", &json!({"folder": inbox})).unwrap();
    assert_eq!(s.view.folder, inbox);
}

/// A folder called 2024 is that folder, not the folder whose id is 2024; digits that name no
/// folder are an id, so `--folder 13` from a command line reaches folder 13.
#[test]
fn a_path_comes_before_digits_and_digits_are_an_id() {
    let (mut s, _, sent) = german();
    let account = s.mailbox.default_account().unwrap().id;
    let year = s.mailbox.add_folder(account, None, "2024").unwrap();
    s.mailbox.add_message(mailcraft_model::Message { folder: year, account, subject: "Old".into(), ..Default::default() }).unwrap();
    assert_eq!(listed_folder(&mut s, json!({"folder": "2024"})), year);
    assert_eq!(listed_folder(&mut s, json!({"folder": sent.to_string()})), sent);
    assert_eq!(listed_folder(&mut s, json!({"folder": sent})), sent);
    // A folder whose name is another folder's id is that folder by its name; a number is the id.
    let named = s.mailbox.add_folder(account, None, &sent.to_string()).unwrap();
    s.mailbox.add_message(mailcraft_model::Message { folder: named, account, subject: "Named".into(), ..Default::default() }).unwrap();
    assert_eq!(listed_folder(&mut s, json!({"folder": sent.to_string()})), named);
    assert_eq!(listed_folder(&mut s, json!({"folder": sent})), sent);
}

/// A kind is of the account `account` names, else of the account in view.
#[test]
fn a_kind_is_of_the_account_named_or_in_view() {
    let (mut s, inbox, _) = german();
    let other = s.run("account.add", &json!({"email": "noor@example.org"})).unwrap()["id"].as_u64().unwrap();
    let other_inbox = s.mailbox.folder_of_kind(other, FolderKind::Inbox).unwrap();
    s.mailbox.add_message(mailcraft_model::Message { folder: other_inbox, account: other, subject: "Hi".into(), ..Default::default() }).unwrap();
    assert_eq!(listed_folder(&mut s, json!({"folder": "inbox"})), inbox, "the account in view");
    assert_eq!(listed_folder(&mut s, json!({"folder": "inbox", "account": other})), other_inbox);
    s.run("folder.select", &json!({"folder": "inbox", "account": other})).unwrap();
    assert_eq!(s.view.folder, other_inbox);
    assert_eq!(listed_folder(&mut s, json!({"folder": "inbox"})), other_inbox, "now the account in view");
}
