// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Folder Properties (#314): how many messages a folder, its subfolders and an account hold, how
//! many unread, and how much space they take, with the totals adding up, the sizes not known here
//! counted apart, and a tangled or huge folder tree walked with a bound.

use mailcraft_model::{FolderKind, Id, Mailbox, ServerFolder};
use serde_json::{Value, json};

use super::folder::known_size;
use crate::Session;

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;

#[test]
fn folder_inventory_preserves_exact_provider_paths_and_recorded_names_without_exposing_sync_state() {
    let mut s = Session::at(Mailbox::with_local_account("", "owner@example.org"), NOW, 0);
    let account = s.mailbox.accounts[0].id;
    let id = s.mailbox.add_folder(account, None, "Miles & More ").unwrap();
    let folder = s.mailbox.folder_mut(id).unwrap();
    folder.remote = "INBOX/Online Services/Travels/Miles & More ".into();
    folder.server = Some(ServerFolder {
        id: "provider-id".into(),
        name: "Miles & More ".into(),
        provider_name: "Miles & More ".into(),
        parent: "provider-parent".into(),
        delta: "private-sync-cursor".into(),
        sync_state: "private-other-cursor".into(),
        ..Default::default()
    });
    let reply = s.run("folder.list", &json!({})).unwrap();
    let row = reply["accounts"][0]["folders"].as_array().unwrap().iter().find(|row| row["id"] == id).unwrap();
    assert_eq!(row["name"], "Miles & More");
    assert_eq!(row["providerIdentity"]["imapPath"], "INBOX/Online Services/Travels/Miles & More ");
    assert_eq!(row["providerIdentity"]["recordedName"], "Miles & More ");
    assert_eq!(row["providerIdentity"]["name"], "Miles & More ");
    assert_eq!(row["providerIdentity"]["id"], "provider-id");
    assert!(!reply.to_string().contains("private-sync-cursor"));
    assert!(!reply.to_string().contains("private-other-cursor"));
}

fn run(s: &mut Session, params: Value) -> Value {
    s.run("folder.properties", &params).unwrap_or_else(|e| panic!("folder.properties {params}: {e}"))
}

fn rows(answer: &Value) -> &Vec<Value> {
    answer["rows"].as_array().unwrap()
}

fn n(v: &Value, key: &str) -> u64 {
    v[key].as_u64().unwrap_or_else(|| panic!("{key} in {v}"))
}

/// Each row's total is what it holds itself and its subfolders' totals; the answer's total is
/// its top rows' totals.
fn assert_adds_up(answer: &Value) {
    let rows = rows(answer);
    for key in ["messages", "unread", "size", "unknownSize"] {
        for row in rows {
            let under: u64 = rows.iter().filter(|r| r["parent"] == row["id"]).map(|r| n(&r["total"], key)).sum();
            assert_eq!(n(&row["total"], key), n(row, key) + under, "{key} of {}", row["path"]);
        }
        let top: u64 = rows.iter().filter(|r| r["depth"] == 0).map(|r| n(&r["total"], key)).sum();
        assert_eq!(n(&answer["total"], key), top, "{key}");
    }
}

#[test]
fn the_sample_mailbox_adds_up_folder_by_folder_and_account_by_account() {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let mut everything = 0;
    for account in s.mailbox.accounts.iter().map(|a| a.id).collect::<Vec<Id>>() {
        let answer = run(&mut s, json!({"account": account}));
        assert_eq!(answer["account"], account);
        assert_eq!(answer["folder"], Value::Null);
        assert_eq!(answer["more"], 0);
        assert_adds_up(&answer);
        // Every folder of the account, once, each with what it holds.
        let rows = rows(&answer);
        assert_eq!(rows.len(), s.mailbox.folders.iter().filter(|f| f.account == account).count());
        for row in rows {
            let id = row["id"].as_u64().unwrap();
            assert_eq!(n(row, "messages"), s.mailbox.count(id) as u64, "{}", row["path"]);
            assert_eq!(n(row, "unread"), s.mailbox.unread_count(id) as u64, "{}", row["path"]);
            let size: u64 = s.mailbox.messages_in(id).filter_map(|m| known_size(m)).sum();
            assert_eq!(n(row, "size"), size, "{}", row["path"]);
            assert_eq!(row["path"], s.mailbox.folder_path(id));
        }
        // In the pane's order: the Inbox leads, and a folder comes right before what is under it.
        if let Some(inbox) = s.mailbox.folder_of_kind(account, FolderKind::Inbox) {
            assert_eq!(rows[0]["id"], inbox);
        }
        for (i, row) in rows.iter().enumerate().skip(1) {
            if let Some(parent) = row["parent"].as_u64() {
                let at = rows.iter().position(|r| r["id"] == parent).unwrap();
                assert!(at < i && rows[at + 1..i].iter().all(|r| n(r, "depth") > n(&rows[at], "depth")), "{}", row["path"]);
            }
        }
        everything += n(&answer["total"], "messages");
    }
    assert_eq!(everything, s.mailbox.messages.len() as u64);
    assert!(everything > 0);
}

#[test]
fn a_folder_answers_for_itself_and_what_is_under_it() {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let inbox = s.mailbox.folder_of_kind(s.mailbox.accounts[0].id, FolderKind::Inbox).unwrap();
    let projects = run_cmd(&mut s, "folder.new", json!({"name": "Quarterly", "parent": inbox}));
    let apollo = run_cmd(&mut s, "folder.new", json!({"name": "Budgets", "parent": projects}));
    let first = s.mailbox.messages_in(inbox).map(|m| m.id).next().unwrap();
    s.run("mail.move", &json!({"ids": [first], "folder": apollo})).unwrap();
    s.run("folder.select", &json!({"id": projects})).unwrap();
    // Without an id, the folder in view.
    let answer = run(&mut s, json!({}));
    assert_eq!(answer["folder"], projects);
    assert_eq!(answer["name"], "Quarterly");
    let rows = rows(&answer);
    assert_eq!(rows.iter().map(|r| r["id"].as_u64().unwrap()).collect::<Vec<_>>(), [projects, apollo]);
    assert_eq!((rows[0]["depth"].clone(), rows[1]["depth"].clone()), (json!(0), json!(1)));
    assert_eq!((n(&rows[0], "messages"), n(&rows[0]["total"], "messages")), (0, 1));
    assert_eq!(n(&answer["total"], "messages"), 1);
    assert_adds_up(&answer);
    // The Inbox counts what is in its subfolders in its total, not in its own.
    let answer = run(&mut s, json!({"id": inbox}));
    assert_eq!(n(&rows_of(&answer, inbox), "messages"), s.mailbox.count(inbox) as u64);
    let under: usize = s.mailbox.subtree(inbox).iter().map(|f| s.mailbox.count(*f)).sum();
    assert!(under > s.mailbox.count(inbox));
    assert_eq!(n(&answer["total"], "messages"), under as u64);
    assert_adds_up(&answer);
}

fn run_cmd(s: &mut Session, id: &str, params: Value) -> Id {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))["id"].as_u64().unwrap()
}

fn rows_of(answer: &Value, id: Id) -> Value {
    rows(answer).iter().find(|r| r["id"] == id).cloned().unwrap_or_else(|| panic!("no row {id} in {answer}"))
}
