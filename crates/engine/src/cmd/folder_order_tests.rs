// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1514: `folder.reorder` puts a folder in another place among its siblings and
//! `folder.reorderFavorite` a favourite kept in MailCraft among the others, as the drags do; the
//! order is kept here, never sent to a server, and Outlook's own Favorites stay in its order.

use mailcraft_model::{FolderKind, Id};
use serde_json::{Value, json};

use crate::Session;

/// One account with Projects, Clients and Notes at its top level; their ids and the account's.
fn session() -> (Session, Id, [Id; 3]) {
    let mut s = Session::empty();
    let account = s.run("account.add", &json!({"email": "a@example.org"})).unwrap()["id"].as_u64().unwrap();
    let mut new = |name: &str| s.run("folder.new", &json!({"name": name, "account": account, "parent": null})).unwrap()["id"].as_u64().unwrap();
    let ids = [new("Projects"), new("Clients"), new("Notes")];
    (s, account, ids)
}

fn run(s: &mut Session, cmd: &str, params: Value) -> Result<Value, String> {
    s.run(cmd, &params).map_err(|e| e.to_string())
}

/// The ids of an account's top-level folders as folder.list gives them, custom ones only.
fn top_custom(s: &mut Session, account: Id) -> Vec<Id> {
    let list = s.run("folder.list", &json!({})).unwrap();
    let entry = list["accounts"].as_array().unwrap().iter().find(|a| a["id"] == json!(account)).unwrap().clone();
    entry["folders"].as_array().unwrap().iter().filter(|f| f["kind"] == json!("custom")).map(|f| f["id"].as_u64().unwrap()).collect()
}

/// Notes goes first among the custom folders: the answer says the siblings' new order, and
/// folder.list follows; Undo puts it back in one step and Redo moves it again.
#[test]
fn a_folder_is_moved_and_undo_puts_it_back() {
    let (mut s, account, [projects, clients, notes]) = session();
    assert_eq!(top_custom(&mut s, account), [clients, notes, projects]);
    let answer = run(&mut s, "folder.reorder", json!({"id": notes, "before": clients})).unwrap();
    assert_eq!(answer["moved"], json!(true));
    let order: Vec<Id> = answer["order"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    let archive = s.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
    // (Inbox, Drafts, Sent Items and Deleted Items lead, then the rest.)
    assert_eq!(order.first(), s.mailbox.folder_of_kind(account, FolderKind::Inbox).as_ref());
    assert_eq!(order.get(4), Some(&archive), "{order:?}");
    assert!(order.windows(2).any(|w| w == [notes, clients]));
    assert_eq!(top_custom(&mut s, account), [notes, clients, projects]);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(top_custom(&mut s, account), [clients, notes, projects]);
    s.run("edit.redo", &json!({})).unwrap();
    assert_eq!(top_custom(&mut s, account), [notes, clients, projects]);
    // Last, without `before` or with null; where it already is, nothing moves.
    assert_eq!(run(&mut s, "folder.reorder", json!({"id": notes})).unwrap()["moved"], json!(true));
    assert_eq!(run(&mut s, "folder.reorder", json!({"id": notes, "before": null})).unwrap()["moved"], json!(false));
    assert_eq!(top_custom(&mut s, account), [clients, projects, notes]);
}

/// What can't be moved is refused, and a refusal changes nothing.
#[test]
fn what_cant_be_moved_is_refused() {
    let (mut s, account, [projects, clients, _]) = session();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let sub = run(&mut s, "folder.new", json!({"name": "Sub", "parent": projects})).unwrap()["id"].as_u64().unwrap();
    let was = s.mailbox.folders.clone();
    for params in [
        json!({"id": inbox}),
        json!({"id": projects, "before": inbox}),
        json!({"id": projects, "before": projects}),
        json!({"id": sub, "before": clients}),
        json!({"id": 999_999}),
        json!({"id": projects, "before": "first"}),
        json!({"id": "one"}),
        json!({}),
    ] {
        assert!(run(&mut s, "folder.reorder", params.clone()).is_err(), "{params}");
    }
    assert_eq!(s.mailbox.folders, was);
}
