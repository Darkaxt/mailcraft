// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Zimbra accounts, the skeleton (Z1): what the commands refuse with the switch off and on, and a
//! mailbox that holds one opening.

use mailcraft_model::AccountKind;
use serde_json::{Value, json};

use crate::Session;
use crate::cmd::zimbra_mail::{NOT_BUILT, SWITCHED_OFF};

const URL: &str = "https://zimbra.example.org";

fn zimbra(email: &str) -> Value {
    json!({"email": email, "kind": "zimbra", "zimbra": {"url": URL, "username": "ada"}})
}

fn said(result: Result<Value, crate::CmdError>) -> String {
    let said = result.expect_err("should have been refused").to_string();
    // (A command that is out of reach says so first.)
    said.strip_prefix("not available: ").map_or(said.clone(), str::to_string)
}

fn switched_on() -> Session {
    let mut s = Session::empty();
    s.zimbra = true;
    s
}

#[test]
fn with_the_switch_off_nothing_of_zimbra_is_made_or_run() {
    let mut s = Session::empty();
    assert!(said(s.run("account.add", &zimbra("ada@example.org"))).contains(SWITCHED_OFF));
    assert!(s.mailbox.accounts.iter().all(|a| a.kind != AccountKind::Zimbra));
    for command in ["sync.zimbraRequest", "sync.applyZimbra", "sync.zimbraFetchRequest"] {
        assert!(said(s.run(command, &json!({}))).contains(SWITCHED_OFF), "{command}");
    }
}

#[test]
fn a_zimbra_account_is_added_and_its_commands_answer() {
    let mut s = switched_on();
    let id = s.run("account.add", &zimbra("ada@example.org")).unwrap()["id"].as_u64().unwrap();
    let a = s.mailbox.account(id).unwrap().clone();
    assert_eq!((a.kind, a.incoming.is_none(), a.outgoing.is_none(), a.oauth.is_none()), (AccountKind::Zimbra, true, true, true));
    let server = a.zimbra.clone().unwrap();
    assert_eq!((server.url.as_str(), server.username.as_str(), server.token.as_str()), (URL, "ada", ""));
    // What account.list says names the server, never where its changes go on from.
    let listed = s.run("account.list", &json!({})).unwrap();
    let row = listed["accounts"].as_array().unwrap().iter().find(|a| a["id"] == id).unwrap();
    assert_eq!((row["kind"].as_str(), row["zimbra"]["server"].as_str()), (Some("zimbra"), Some(URL)));
    assert_eq!(crate::cmd::account::servers_text(&a), format!("zimbra {URL}"));
    // The IMAP request is not for it, and its own isn't built.
    assert!(said(s.run("sync.request", &json!({"account": id}))).contains(NOT_BUILT));
    assert!(crate::cmd::account::sync_request(&s, id).is_err());
    assert!(said(s.run("sync.zimbraRequest", &json!({"account": id}))).contains(NOT_BUILT));
    assert!(said(s.run("sync.zimbraFetchRequest", &json!({"account": id}))).contains(NOT_BUILT));
    let result = json!({"result": {"account": id, "email": "ada@example.org", "url": URL}});
    assert!(said(s.run("sync.applyZimbra", &result)).contains(NOT_BUILT));
    // A result that isn't one, or for another account, is refused before anything else.
    assert!(!said(s.run("sync.applyZimbra", &json!({"result": {"account": id, "email": "eve@example.org"}}))).contains(NOT_BUILT));
    assert!(!said(s.run("sync.applyZimbra", &json!({"result": {"account": id, "token": "no spaces"}}))).contains(NOT_BUILT));
}
