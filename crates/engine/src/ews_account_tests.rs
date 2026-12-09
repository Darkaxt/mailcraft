// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exchange server accounts, the skeleton (#252, E1): what the commands refuse, and a mailbox that
//! holds one opening.

use std::path::PathBuf;

use mailcraft_model::{AccountKind, EwsServer, FolderKind, Id};
use serde_json::{Value, json};

use crate::Session;

const URL: &str = "https://exchange.example.org/EWS/Exchange.asmx";

/// A folder of its own under the system's temporary one, removed when the test is over.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("mailcraft-ews-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn exchange(email: &str) -> Value {
    json!({"email": email, "kind": "exchange", "ews": {"url": URL, "username": "CORP\\ada"}})
}

fn said(result: Result<Value, crate::CmdError>) -> String {
    let said = result.expect_err("should have been refused").to_string();
    // (A command that is out of reach says so first.)
    said.strip_prefix("not available: ").map_or(said.clone(), str::to_string)
}

#[test]
fn an_exchange_account_is_added_and_its_commands_answer() {
    let mut s = Session::empty();
    let id = s.run("account.add", &exchange("ada@example.org")).unwrap()["id"].as_u64().unwrap();
    let a = s.mailbox.account(id).unwrap();
    assert_eq!(a.kind, AccountKind::Exchange);
    assert!(a.incoming.is_none() && a.outgoing.is_none() && a.oauth.is_none() && a.jmap.is_none());
    assert_eq!(
        a.ews,
        Some(EwsServer {
            url: URL.into(),
            username: "CORP\\ada".into(),
            trusted: String::new(),
            hierarchy: String::new(),
            parents: false,
            ..Default::default()
        })
    );
    // It has the standard folders a server account has.
    assert!(s.mailbox.folder_of_kind(id, FolderKind::Inbox).is_some());
    // The list says where it connects, never the whole address.
    let listed = s.run("account.list", &json!({})).unwrap();
    let text = listed.to_string();
    assert!(text.contains("https://exchange.example.org") && !text.contains("Exchange.asmx"), "{text}");
    assert_eq!(mailcraft_engine_text(&s, id), "exchange https://exchange.example.org");
    // Its commands answer, and say where the server is without the password.
    let ask = s.run("sync.ewsRequest", &json!({})).unwrap();
    assert_eq!((ask["url"].as_str(), ask["username"].as_str(), ask["listFolders"].as_bool()), (Some(URL), Some("CORP\\ada"), Some(true)));
    assert!(!ask.to_string().contains("password"));
    assert!(s.run("sync.ewsRequest", &json!({"account": id, "light": true})).is_ok());
    assert_eq!(s.run("sync.ewsFetchRequest", &json!({"account": id})).unwrap()["ids"], json!([]));
    let result = json!({"result": {"account": id, "email": "ada@example.org", "whole": true}});
    assert!(s.run("sync.applyEws", &result).is_ok());
    // The ordinary request for a server account says it is not an IMAP account's, not that it isn't connected.
    assert!(said(s.run("sync.request", &json!({"account": id}))).contains("Exchange Web Services"));
}

fn mailcraft_engine_text(s: &Session, id: Id) -> String {
    crate::cmd::account::servers_text(s.mailbox.account(id).unwrap())
}

#[test]
fn the_commands_refuse_what_is_not_theirs_and_change_nothing() {
    let mut s = Session::empty();
    let local = s.run("account.add", &json!({"email": "local@example.org"})).unwrap()["id"].as_u64().unwrap();
    let id = s.run("account.add", &exchange("ada@example.org")).unwrap()["id"].as_u64().unwrap();
    let before = s.mailbox.clone();
    // Not an Exchange server account; one that isn't there.
    assert!(said(s.run("sync.ewsRequest", &json!({"account": local}))).contains("isn't an Exchange server account"));
    assert!(said(s.run("sync.ewsRequest", &json!({"account": 9999}))).contains("no account"));
    // Results that are not results, and results for another account.
    for result in [
        json!(5),
        json!(null),
        json!({"account": "x"}),
        json!({"account": local, "email": "local@example.org"}),
        json!({"account": id, "email": "other@example.org"}),
    ] {
        let _ = said(s.run("sync.applyEws", &json!({"result": result})));
    }
    assert_eq!(said(s.run("sync.applyEws", &json!({}))), "bad parameters: `result` is required");
    assert!(s.mailbox == before);
}

#[test]
fn settings_that_cannot_be_used_are_refused_when_the_account_is_added_or_edited() {
    let mut s = Session::empty();
    for ews in [
        json!({"url": "http://exchange.example.org/EWS/Exchange.asmx"}),
        json!({"url": "https://user:pw@exchange.example.org/EWS/Exchange.asmx"}),
        json!({"url": "https://exchange.example.org/EWS/Exchange.asmx", "trusted": "nope"}),
        json!({"url": URL, "username": "a\nb"}),
        json!({"url": 5}),
        json!({}),
        json!("https://exchange.example.org"),
    ] {
        let params = json!({"email": "ada@example.org", "kind": "exchange", "ews": ews});
        assert!(s.run("account.add", &params).is_err(), "{ews}");
    }
    assert!(s.run("account.add", &json!({"email": "ada@example.org", "kind": "exchange"})).is_err(), "no settings at all");
    assert!(s.mailbox.accounts.iter().all(|a| a.kind != AccountKind::Exchange));
    let id = s.run("account.add", &exchange("ada@example.org")).unwrap()["id"].as_u64().unwrap();
    assert!(s.run("account.edit", &json!({"id": id, "ews": {"url": "ftp://x.example.org"}})).is_err());
    assert!(s.run("account.edit", &json!({"id": id, "ews": {"trusted": "ab".repeat(32)}})).is_ok());
    assert_eq!(s.mailbox.account(id).unwrap().ews.as_ref().map(|e| (e.url.as_str(), e.trusted.len())), Some((URL, 64)));
    // An account is an Exchange server account from the start or never.
    let local = s.run("account.add", &json!({"email": "local@example.org"})).unwrap()["id"].as_u64().unwrap();
    assert!(s.run("account.edit", &json!({"id": local, "kind": "exchange", "ews": {"url": URL}})).is_err());
    assert!(s.run("account.edit", &json!({"id": id, "kind": "imap"})).is_err());
}
