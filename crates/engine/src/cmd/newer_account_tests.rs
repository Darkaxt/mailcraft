// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An account a newer MailCraft added (`AccountKind::Unknown`): its file's account goes back into
//! the file as it came, and nothing here sends, receives or changes its settings. Its mail can be
//! read, and what is changed in it is kept in the mailbox; no server is told.

use mailcraft_model::sync::{FolderDelta, SyncResult};
use mailcraft_model::{Account, AccountKind, Address, FolderKind, Id, Mailbox, Message, Security, Server};
use serde_json::{Value, json};

use crate::Session;

/// What a newer MailCraft would write: a local account, an account of a kind this version doesn't
/// know (`fromANewerVersion`, which no version has) with settings of its own, one of them in a shape this version would refuse for an
/// account it knows, and an IMAP account; the newer account's Inbox has a message. The file, and
/// the ids of the local, the newer and the IMAP account.
fn written_by_a_newer_version() -> (Vec<u8>, Id, Id, Id) {
    let mut mb = Mailbox::with_local_account("Ada Lovelace", "ada@example.org");
    let local = mb.accounts[0].id;
    let newer = mb.add_account(Account { email: "ada@jmap.example".into(), ..Default::default() });
    let servers = Some(Server { host: "imap.example.org".into(), port: 993, security: Security::Tls });
    let imap = mb.add_account(Account { email: "ada@imap.example".into(), kind: AccountKind::Imap, incoming: servers, ..Default::default() });
    let inbox = mb.folder_of_kind(newer, FolderKind::Inbox).unwrap();
    let from = Address::new("Bo Marsh", "bo@example.org");
    mb.add_message(Message { folder: inbox, subject: "Written in the newer version".into(), from, date: 10, ..Default::default() }).unwrap();
    let mut file = serde_json::to_value(&mb).unwrap();
    let account = file["accounts"].as_array_mut().unwrap().iter_mut().find(|a| a["id"] == newer).unwrap();
    *account = json!({
        "id": newer,
        "name": "Ada at home",
        "email": "ada@jmap.example",
        "displayName": "Ada",
        "kind": "fromANewerVersion",
        "settings": {"session": "https://jmap.example/.well-known/jmap", "auth": "bearer"},
        "incoming": "a newer version's own way of naming a server",
        "oauth": {"provider": "microsoft", "tenant": "organizations"},
        "username": "ada",
        "signature": "Home",
        "comesLater": [1, 2.5, {"deep": null, "flag": true}],
    });
    (serde_json::to_vec(&file).unwrap(), local, newer, imap)
}

/// That file opened as a mailbox file is (`io::read_mailbox`, which repairs what it reads).
fn opened() -> (Session, Id, Id, Id) {
    let (file, local, newer, imap) = written_by_a_newer_version();
    (Session::new(crate::io::read_mailbox(&file).unwrap()), local, newer, imap)
}

/// The account `id` as the mailbox file would have it now.
fn as_saved(s: &Session, id: Id) -> Value {
    let file: Value = serde_json::from_slice(&crate::io::write_mailbox(&s.mailbox).unwrap()).unwrap();
    file["accounts"].as_array().unwrap().iter().find(|a| a["id"] == id).cloned().unwrap_or(Value::Null)
}

fn refusal(s: &mut Session, id: &str, params: Value) -> String {
    match s.run(id, &params) {
        Err(e) => e.to_string(),
        Ok(answer) => panic!("{id} {params} wasn't refused: {answer}"),
    }
}

#[test]
fn it_is_read_and_goes_back_into_the_file_as_it_came() {
    let (file, _, newer, _) = written_by_a_newer_version();
    let (s, ..) = opened();
    let a = s.mailbox.account(newer).unwrap();
    assert_eq!((a.kind, a.email.as_str(), a.incoming.is_none(), a.oauth.is_none()), (AccountKind::Unknown, "ada@jmap.example", true, true));
    let written: Value = serde_json::from_slice(&file).unwrap();
    let came = written["accounts"].as_array().unwrap().iter().find(|a| a["id"] == newer).cloned().unwrap();
    assert_eq!(as_saved(&s, newer), came);
    // Its mail is there to read, as anybody's.
    let inbox = s.mailbox.folder_of_kind(newer, FolderKind::Inbox).unwrap();
    assert_eq!(s.mailbox.messages_in(inbox).map(|m| m.subject.as_str()).collect::<Vec<_>>(), ["Written in the newer version"]);
}

#[test]
fn it_takes_no_part_in_a_send_receive() {
    let (mut s, _, newer, imap) = opened();
    // Send/Receive with no account named is the IMAP account's, never the newer one's.
    assert_eq!(s.run("sync.request", &json!({})).unwrap()["account"]["id"].as_u64(), Some(imap));
    let why = refusal(&mut s, "sync.request", json!({"account": newer}));
    assert!(why.contains("was added by a newer version of MailCraft, which sends and receives its mail"), "{why}");
    assert!(crate::cmd::account::sync_request(&s, newer).is_err());
    // An answer for it is refused: no run here asks its server anything.
    let before = s.mailbox.clone();
    let inbox = s.mailbox.folder_of_kind(newer, FolderKind::Inbox).unwrap();
    let new = vec![Message { uid: 1, subject: "From nowhere".into(), ..Default::default() }];
    let delta =
        FolderDelta { id: Some(inbox), remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 1, uid_seen: 1, new, ..Default::default() };
    refusal(&mut s, "sync.apply", json!({"result": SyncResult { account: newer, folders: vec![delta], ..Default::default() }}));
    assert!(s.mailbox == before);
    // As agents and scripts see it: of a kind this version doesn't know, with no settings to use.
    let listed = s.run("account.list", &json!({})).unwrap();
    let it = listed["accounts"].as_array().unwrap().iter().find(|a| a["id"] == newer).cloned().unwrap();
    assert_eq!(
        (it["kind"].as_str(), &it["incoming"], &it["oauth"], it["username"].as_str()),
        (Some("unknown"), &Value::Null, &Value::Null, Some(""))
    );
    // A mailbox with no other account on a server has no Send/Receive to offer.
    let mut alone = Session::new(s.mailbox.clone());
    alone.run("account.remove", &json!({"id": imap})).unwrap();
    assert!(alone.run("sync.request", &json!({})).is_err());
}
