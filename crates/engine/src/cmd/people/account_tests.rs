// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Each account's contacts apart (#631).

use mailcraft_model::contact_sync::ContactFolder;
use mailcraft_model::remote::{ContactsDownload, RemoteContact};
use mailcraft_model::{Account, AccountChoice, AccountKind, Id, Labeled};
use serde_json::{Value, json};

use super::{contact_accounts, shown_account, sorted};
use crate::Session;
use crate::cmd::remote::merge_contacts;

const NOW: i64 = 1_790_000_000;

fn add(s: &mut Session, email: &str) -> Id {
    s.run("account.add", &json!({"email": email, "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"})).unwrap()["id"].as_u64().unwrap()
}

fn imap(s: &mut Session) -> Id {
    run(s, "account.add", json!({"email": "bo@example.org", "incoming": {"host": "imap.example.org"}}))["id"].as_u64().unwrap()
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// What `account`'s server has: a contact named `name`, known to it as `id`.
fn from_server(s: &mut Session, account: Id, id: &str, name: &str) -> Id {
    let email = s.mailbox.account(account).unwrap().email.clone();
    let contact = RemoteContact {
        id: id.into(),
        display_name: name.into(),
        emails: vec![Labeled::new("work", format!("{id}@example.org"))],
        ..Default::default()
    };
    merge_contacts(&mut s.mailbox, &ContactsDownload { account, email, complete: true, contacts: vec![contact], ..Default::default() }).unwrap();
    s.mailbox.contacts.values().find(|c| c.display_name == name).unwrap().id
}

/// The sample, whose contacts are on this computer, with two Microsoft accounts of one contact each.
fn session() -> (Session, Id, Id, Id, Id) {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let (work, home) = (add(&mut s, "work@example.org"), add(&mut s, "home@example.org"));
    let (at_work, at_home) = (from_server(&mut s, work, "w1", "Wren Work"), from_server(&mut s, home, "h1", "Hollis Home"));
    (s, work, home, at_work, at_home)
}

fn here(s: &Session) -> usize {
    s.mailbox.contacts.values().filter(|c| c.origin.is_local()).count()
}

#[test]
fn the_list_shows_one_accounts_contacts_or_those_on_this_computer_or_all() {
    let (mut s, work, home, at_work, at_home) = session();
    let local = here(&s);
    assert_eq!(contact_accounts(&s.mailbox), [work, home]);
    assert_eq!((shown_account(&s), sorted(&s, "").len()), (AccountChoice::All, local + 2));

    run(&mut s, "view.peopleAccount", json!({"value": work}));
    assert_eq!(sorted(&s, ""), [at_work]);
    run(&mut s, "view.peopleAccount", json!({"value": home}));
    assert_eq!(sorted(&s, ""), [at_home]);
    assert_eq!(run(&mut s, "people.search", json!({"query": "Wren"}))["found"], 0, "the search looks in what the list shows");
    run(&mut s, "people.search", json!({"query": ""}));
    run(&mut s, "view.peopleAccount", json!({"value": "here"}));
    assert_eq!(sorted(&s, "").len(), local);
    assert!(!sorted(&s, "").contains(&at_work) && !sorted(&s, "").contains(&at_home));
    assert_eq!(run(&mut s, "view.peopleAccount", json!({"value": "all"}))["value"], "all");
    assert_eq!(sorted(&s, "").len(), local + 2);
}

#[test]
fn only_an_account_whose_server_has_its_contacts_is_a_choice() {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    // With nothing to choose from, the list shows everything, whatever was chosen before.
    assert!(contact_accounts(&s.mailbox).is_empty());
    let local = here(&s);
    run(&mut s, "view.peopleAccount", json!({"value": "here"}));
    assert_eq!((shown_account(&s), sorted(&s, "").len()), (AccountChoice::All, local));

    let bo = imap(&mut s);
    assert!(contact_accounts(&s.mailbox).is_empty());
    assert!(s.run("view.peopleAccount", &json!({"value": bo})).is_err());
    // A shared mailbox brings no contacts of its own: the account it is opened through does.
    let work = add(&mut s, "work@example.org");
    let shared = s.mailbox.add_account(Account {
        email: "desk@example.org".into(),
        kind: AccountKind::Microsoft,
        shared_of: Some(work),
        oauth: s.mailbox.account(work).unwrap().oauth.clone(),
        ..Default::default()
    });
    assert_eq!(contact_accounts(&s.mailbox), [work]);
    assert!(s.run("view.peopleAccount", &json!({"value": shared})).is_err());
    for junk in [json!({}), json!({"value": null}), json!({"value": "somebody"}), json!({"value": 12_345}), json!({"value": [1]})] {
        assert!(s.run("view.peopleAccount", &junk).is_err(), "{junk}");
    }
}

#[test]
fn an_account_that_goes_leaves_every_account_shown() {
    let (mut s, work, home, _, at_home) = session();
    run(&mut s, "view.peopleAccount", json!({"value": work}));
    run(&mut s, "account.remove", json!({"id": work}));
    assert_eq!(shown_account(&s), AccountChoice::All);
    assert!(sorted(&s, "").contains(&at_home));
    // The choice of an account this mailbox doesn't have, as a window's saved settings can hold.
    s.view.people_account = AccountChoice::Account(987_654);
    assert_eq!(shown_account(&s), AccountChoice::All);
    run(&mut s, "account.remove", json!({"id": home}));
    s.view.people_account = AccountChoice::Here;
    assert_eq!(shown_account(&s), AccountChoice::All, "nothing left to choose between");
}
