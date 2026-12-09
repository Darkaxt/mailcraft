// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #702: `account.move` puts an account in another place of the folder pane, as the drag does,
//! and every list of the accounts follows; the default account doesn't move with it.

use mailcraft_model::Id;
use serde_json::{Value, json};

use crate::Session;

/// Three accounts, A, B and C, in the order they were added; their ids.
fn three() -> (Session, [Id; 3]) {
    let mut s = Session::empty();
    let mut add = |email: &str| s.run("account.add", &json!({"email": email})).unwrap()["id"].as_u64().unwrap();
    let ids = [add("a@example.org"), add("b@example.org"), add("c@example.org")];
    (s, ids)
}

fn listed(answer: &Value, key: &str) -> Vec<Id> {
    answer[key].as_array().unwrap().iter().map(|a| a["id"].as_u64().unwrap()).collect()
}

fn moved(s: &mut Session, params: Value) -> Result<Value, String> {
    s.run("account.move", &params).map_err(|e| e.to_string())
}

/// C goes second: the command says the new order, and account.list, file.account, file.info,
/// folder.list and view.favorites list the accounts so; the default account (new mail is written
/// from it) stays A.
#[test]
fn an_account_is_moved_and_the_lists_follow() {
    let (mut s, [a, b, c]) = three();
    let answer = moved(&mut s, json!({"id": c, "before": b})).unwrap();
    assert_eq!(answer, json!({"moved": true, "order": [a, c, b]}));
    assert_eq!(listed(&s.run("account.list", &json!({})).unwrap(), "accounts"), [a, c, b]);
    assert_eq!(listed(&s.run("file.account", &json!({})).unwrap(), "accounts"), [a, c, b]);
    assert_eq!(listed(&s.run("file.info", &json!({})).unwrap(), "accounts"), [a, c, b]);
    assert_eq!(listed(&s.run("folder.list", &json!({})).unwrap(), "accounts"), [a, c, b]);
    let favorites = s.run("view.favorites", &json!({})).unwrap();
    let ids: Vec<Id> = favorites["accounts"].as_array().unwrap().iter().map(|x| x["account"].as_u64().unwrap()).collect();
    assert_eq!(ids, [a, c, b]);
    assert_eq!(s.mailbox.default_account().map(|x| x.id), Some(a));
    // Last, without `before` (or with null), and to the top.
    assert_eq!(moved(&mut s, json!({"id": a})).unwrap()["order"], json!([c, b, a]));
    assert_eq!(moved(&mut s, json!({"id": b, "before": null})).unwrap()["order"], json!([c, a, b]));
    assert_eq!(moved(&mut s, json!({"id": b, "before": c})).unwrap()["order"], json!([b, c, a]));
    // Where it already is: nothing to undo.
    let answer = moved(&mut s, json!({"id": c, "before": a})).unwrap();
    assert_eq!(answer, json!({"moved": false, "order": [b, c, a]}));
}

/// Undo puts the accounts back as they were, and Redo moves them again.
#[test]
fn undo_puts_the_order_back() {
    let (mut s, [a, b, c]) = three();
    moved(&mut s, json!({"id": c, "before": a})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(listed(&s.run("account.list", &json!({})).unwrap(), "accounts"), [a, b, c]);
    s.run("edit.redo", &json!({})).unwrap();
    assert_eq!(listed(&s.run("account.list", &json!({})).unwrap(), "accounts"), [c, a, b]);
}
