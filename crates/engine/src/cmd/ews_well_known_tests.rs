// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The server's own folders of an Exchange server account (Conversation History, Sync Issues and
//! the like, #779), as the engine takes them in: marked by the ids the run names, whether the delta
//! of the folder list brings them or not, the mark kept once set, and never renamed, moved or
//! deleted. (Against `mailcraft-ews`'s stand-in: `crates/ews/src/own_folders_tests.rs`.)

use mailcraft_model::sync::{EwsFolderDeltas, FolderChange, GraphFolder};
use serde_json::json;

use super::*;

const ME: &str = "ada@example.org";
const URL: &str = "https://exchange.example.org/EWS/Exchange.asmx";

fn session() -> (Session, Id) {
    let mut s = Session::empty();
    let added = s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": URL}})).unwrap();
    (s, added["id"].as_u64().unwrap())
}

fn folder(id: &str, parent: &str, name: &str, kind: FolderKind) -> GraphFolder {
    GraphFolder { id: id.into(), parent: parent.into(), name: name.into(), kind, ..Default::default() }
}

/// The server's folders: the special ones, Conversation History (the server's own), Projects and a
/// folder of the owner's in the Inbox that is also called "Conversation History".
fn folders() -> Vec<GraphFolder> {
    vec![
        folder("in", "", "Inbox", FolderKind::Inbox),
        folder("de", "", "Deleted Items", FolderKind::Deleted),
        folder("co", "", "Conversation History", FolderKind::Custom),
        folder("pr", "", "Projects", FolderKind::Custom),
        folder("mine", "in", "Conversation History", FolderKind::Custom),
    ]
}

fn piece(account: Id) -> EwsMailResult {
    EwsMailResult { account, email: ME.into(), url: URL.into(), partial: true, ..Default::default() }
}

/// The folder list as a run brings it, with the ids of the server's own it named.
fn take(s: &mut Session, account: Id, deltas: EwsFolderDeltas) {
    apply_ews_mail(s, EwsMailResult { folders: Some(deltas), hierarchy: "HIER".into(), ..piece(account) }).unwrap();
}

/// A first read, before the server's own folders were told apart (an earlier version).
fn first_read(s: &mut Session, account: Id) {
    take(s, account, EwsFolderDeltas { changed: folders(), afresh: true, ..Default::default() });
}

/// A later run whose delta brings nothing, naming the server's own.
fn empty_delta(own: &[&str]) -> EwsFolderDeltas {
    EwsFolderDeltas { well_known: own.iter().map(|id| (*id).to_owned()).collect(), ..Default::default() }
}

fn here(s: &Session, account: Id, id: &str) -> Id {
    s.mailbox.folder_by_server(account, id).unwrap()
}

fn marked(s: &Session, account: Id, id: &str) -> bool {
    s.mailbox.folder(here(s, account, id)).unwrap().server_owned()
}

#[test]
fn a_delta_that_brings_nothing_marks_the_servers_own_folders_of_a_mailbox_read_before() {
    let (mut s, account) = session();
    first_read(&mut s, account);
    assert!(!marked(&s, account, "co"), "an earlier version didn't tell it apart");
    take(&mut s, account, empty_delta(&["in", "de", "co"]));
    assert!(marked(&s, account, "co") && marked(&s, account, "in"));
    assert!(!marked(&s, account, "mine") && !marked(&s, account, "pr"), "matched by id, not by name");
}

#[test]
fn the_mark_is_kept_when_a_later_run_could_not_ask() {
    let (mut s, account) = session();
    first_read(&mut s, account);
    take(&mut s, account, empty_delta(&["co"]));
    // The lookup failed: nothing is named, and the folder is in the delta besides.
    take(&mut s, account, EwsFolderDeltas { changed: vec![folder("co", "", "Conversation History", FolderKind::Custom)], ..Default::default() });
    assert!(marked(&s, account, "co"));
    take(&mut s, account, EwsFolderDeltas::default());
    assert!(marked(&s, account, "co"));
}

#[test]
fn rename_move_and_delete_are_greyed_out_and_refused_for_the_servers_own() {
    let (mut s, account) = session();
    first_read(&mut s, account);
    take(&mut s, account, empty_delta(&["in", "de", "co"]));
    let (co, mine, pr) = (here(&s, account, "co"), here(&s, account, "mine"), here(&s, account, "pr"));
    s.view.folder = co;
    for id in ["folder.rename", "folder.move", "folder.delete"] {
        assert!(!s.enabled(id), "{id}");
    }
    assert!(s.run("folder.rename", &json!({"id": co, "name": "Chats"})).is_err());
    assert!(s.run("folder.move", &json!({"id": co, "parent": pr})).is_err());
    assert!(s.run("folder.delete", &json!({"id": co})).is_err());
    assert_eq!(s.mailbox.folder(co).map(|f| (f.name.as_str(), f.parent)), Some(("Conversation History", None)));
    // The owner's namesake is the owner's.
    s.view.folder = mine;
    for id in ["folder.rename", "folder.move", "folder.delete"] {
        assert!(s.enabled(id), "{id}");
    }
    s.run("folder.rename", &json!({"id": mine, "name": "Old chats"})).unwrap();
    assert!(graph_mail::folder_changes(&s.mailbox, account, 10).0.iter().any(|c| matches!(c, FolderChange::Rename { id, .. } if id == "mine")));
}
