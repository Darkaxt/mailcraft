// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The owner's organisation: what the server says the mailbox takes mail at
//! (`account.setServerAddresses`, the host's), the domains the owner adds
//! (`mail.setOrganisationDomains`), and what the sender and send warnings make of them.
//!
//! The people, domains and addresses are invented.

use mailcraft_model::{Address, FolderKind, Id, Message};
use serde_json::json;

use crate::Session;
use crate::agent::{Access, Class, access};

const OWN: &str = "avery@lumen.example";

fn session() -> (Session, Id) {
    let mut s = Session::empty();
    let id = s
        .run("account.add", &json!({"email": OWN, "displayName": "Avery Quinn", "incoming": {"host": "imap.lumen.example"}, "outgoing": {"host": "smtp.lumen.example"}}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    (s, id)
}

fn message(s: &mut Session, account: Id, from: &str) -> Message {
    let folder = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    Message { account, folder, from: Address::new("Jordan Lee", from), subject: "Plans".into(), uid: 3, ..Default::default() }
}

fn tagged_external(s: &mut Session, account: Id, from: &str) -> bool {
    let m = message(s, account, from);
    s.sender_warnings(&m, false).iter().any(|w| w.kind() == "external")
}

#[test]
fn a_domain_that_would_take_in_everybody_is_refused_and_nothing_changes() {
    let (mut s, _) = session();
    s.run("mail.setOrganisationDomains", &json!({"domains": ["corvid.example"]})).unwrap();
    for bad in
        [json!({"domains": ["gmail.com"]}), json!({"domains": ["co.uk"]}), json!({"domains": ["not a domain"]}), json!({"domains": [7]}), json!({})]
    {
        assert!(s.run("mail.setOrganisationDomains", &bad).is_err(), "{bad}");
    }
    let many: Vec<String> = (0..=mailcraft_model::organisation::MAX_ORGANISATION_DOMAINS).map(|i| format!("d{i}.example")).collect();
    assert!(s.run("mail.setOrganisationDomains", &json!({"domains": many})).is_err());
    assert_eq!(s.mailbox.organisation_domains, ["corvid.example"]);
}

#[test]
fn an_agent_never_says_what_the_server_said_and_asks_before_changing_the_organisation() {
    assert_eq!(access("account.setServerAddresses"), Some(Access::Never));
    assert_eq!(access("mail.setOrganisationDomains"), Some(Access::Owner(Class::Settings)));
    assert_eq!(access("mail.organisation"), Some(Access::Safe));
}

const EWS_URL: &str = "https://exchange.lumen.example/EWS/Exchange.asmx";

/// An Exchange server account whose server said it takes mail at `avery@corvid.example`.
fn exchange() -> (Session, Id) {
    let mut s = Session::empty();
    let id = s.run("account.add", &json!({"email": OWN, "kind": "exchange", "ews": {"url": EWS_URL}})).unwrap()["id"].as_u64().unwrap();
    s.run("account.setServerAddresses", &json!({"id": id, "addresses": ["avery@corvid.example"]})).unwrap();
    (s, id)
}

fn said(s: &Session, id: Id) -> Option<Vec<String>> {
    s.mailbox.account(id).and_then(|a| a.server_addresses.clone())
}

/// What the server said was said of one mailbox: another server, sign-in name or address for the
/// account forgets it (its server is asked again); a change that leaves the mailbox as it was
/// keeps it.
#[test]
fn another_mailbox_for_the_account_forgets_what_its_server_said() {
    let (mut s, id) = exchange();
    s.run("account.edit", &json!({"id": id, "displayName": "Avery Q"})).unwrap();
    assert_eq!(said(&s, id), Some(vec!["avery@corvid.example".to_string()]));
    s.run("account.edit", &json!({"id": id, "ews": {"url": "https://other.lumen.example/EWS/Exchange.asmx"}})).unwrap();
    assert_eq!(said(&s, id), None);
    assert!(tagged_external(&mut s, id, "jordan@corvid.example"));

    let (mut s, id) = exchange();
    s.run("account.edit", &json!({"id": id, "ews": {"url": EWS_URL, "username": "LUMEN\\other"}})).unwrap();
    assert_eq!(said(&s, id), None);

    let (mut s, id) = exchange();
    s.run("account.edit", &json!({"id": id, "email": "other@lumen.example"})).unwrap();
    assert_eq!(said(&s, id), None);
}
