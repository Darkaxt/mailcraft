// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Contacts going up to their servers (#1917): the queue, the answers, the merge, undo.

use mailcraft_model::contact_sync::{
    ContactChangeKind, ContactField, ContactOp, ContactOutcome, ContactResult, ContactsUpload, ContactsUploaded, FolderOwner,
};
use mailcraft_model::remote::{ContactsDownload, RemoteContact};
use mailcraft_model::{Id, Labeled, PostalAddress};
use serde_json::{Value, json};

use crate::Session;

const NOW: i64 = 1_790_000_000;
const EMAIL: &str = "ada@example.org";

/// The sample mailbox with a Microsoft account whose server has Bo and Cy.
fn session() -> (Session, Id) {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let account =
        run(&mut s, "account.add", json!({"email": EMAIL, "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"}))["id"].as_u64().unwrap();
    run(&mut s, "sync.applyContacts", json!({"download": download(account, vec![person("c-bo", "Bo"), person("c-cy", "Cy")])}));
    (s, account)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn person(id: &str, first: &str) -> RemoteContact {
    RemoteContact {
        id: id.into(),
        change_key: format!("ck-{id}-1"),
        first: first.into(),
        emails: vec![Labeled::new("work", format!("{}@example.org", first.to_lowercase()))],
        ..Default::default()
    }
}

fn download(account: Id, contacts: Vec<RemoteContact>) -> ContactsDownload {
    ContactsDownload { account, email: EMAIL.into(), complete: true, contacts, ..Default::default() }
}

fn called(s: &Session, first: &str) -> Id {
    s.mailbox.contacts.values().find(|c| c.first == first).map(|c| c.id).unwrap_or_else(|| panic!("no {first}"))
}

fn upload(s: &mut Session, account: Id) -> ContactsUpload {
    serde_json::from_value(run(s, "sync.contactChanges", json!({"account": account}))).unwrap()
}

/// The server's answer to `op`.
fn answer(s: &mut Session, account: Id, op: &ContactOp, result: ContactResult, remote: &str) -> Value {
    let outcome = ContactOutcome { op: op.clone(), result, remote: remote.into(), change_key: "ck-new".into(), ..Default::default() };
    let uploaded = ContactsUploaded { account, email: EMAIL.into(), outcomes: vec![outcome], ..Default::default() };
    run(s, "sync.applyContactChanges", json!({"result": uploaded}))
}

/// The notes waiting, as (contact, kind, fields).
fn notes(s: &Session) -> Vec<(Id, ContactChangeKind, Vec<ContactField>)> {
    s.mailbox.contact_changes.iter().map(|c| (c.contact, c.kind, c.fields.iter().copied().collect())).collect()
}

#[test]
fn a_new_contact_in_an_accounts_folder_goes_up_whole_and_takes_the_servers_id() {
    let (mut s, account) = session();
    let made = run(&mut s, "people.new", json!({"first": "Dee", "email": "dee@example.org", "categories": ["Red category"]}))["id"].as_u64().unwrap();
    let main = s.mailbox.main_contact_folder(account).unwrap();
    assert_eq!(notes(&s), [(made, ContactChangeKind::Create, vec![])]);
    assert_eq!(run(&mut s, "people.get", json!({"id": made}))["notSent"], true);
    let sent = upload(&mut s, account);
    let [op] = sent.ops.as_slice() else { panic!("{sent:?}") };
    assert_eq!((op.kind, op.contact, op.folder.as_str(), &op.owner, op.fields.len()), (ContactChangeKind::Create, made, "", &FolderOwner::Own, 15));
    assert_eq!((op.values.first.as_str(), op.values.categories.as_deref()), ("Dee", Some(&["Red category".to_string()][..])));
    answer(&mut s, account, op, ContactResult::Done, "c-dee");
    let c = s.mailbox.contact(made).unwrap();
    assert_eq!((c.origin.id.as_str(), c.origin.change_key.as_str(), c.folder), ("c-dee", "ck-new", main));
    assert!(s.mailbox.contact_changes.is_empty());
    assert_eq!(run(&mut s, "people.get", json!({"id": made}))["notSent"], false);
}

#[test]
fn an_edit_sends_only_the_fields_the_owner_changed_and_a_favourite_stays_here() {
    let (mut s, account) = session();
    let bo = called(&s, "Bo");
    run(&mut s, "people.favorite", json!({"id": bo, "value": true}));
    assert!(s.mailbox.contact_changes.is_empty(), "a favourite is this computer's");
    run(&mut s, "people.edit", json!({"id": bo, "last": "Marsh", "company": "Example Ltd"}));
    run(&mut s, "people.categorize", json!({"id": bo, "category": "Red category"}));
    assert_eq!(notes(&s), [(bo, ContactChangeKind::Change, vec![ContactField::Last, ContactField::Company, ContactField::Categories])]);
    let op = upload(&mut s, account).ops.remove(0);
    assert_eq!((op.remote.as_str(), op.values.change_key.as_str(), op.values.last.as_str()), ("c-bo", "ck-c-bo-1", "Marsh"));
    // Changed again while on its way: the rest goes next.
    run(&mut s, "people.edit", json!({"id": bo, "notes": "Met in May"}));
    answer(&mut s, account, &op, ContactResult::Done, "");
    assert_eq!(notes(&s), [(bo, ContactChangeKind::Change, vec![ContactField::Notes])]);
    let c = s.mailbox.contact(bo).unwrap();
    assert_eq!((c.origin.change_key.as_str(), c.favorite), ("ck-new", true));
}

#[test]
fn a_delete_goes_up_and_the_deleted_contact_isnt_brought_back_meanwhile() {
    let (mut s, account) = session();
    let cy = called(&s, "Cy");
    run(&mut s, "people.delete", json!({"id": cy}));
    assert_eq!(notes(&s), [(cy, ContactChangeKind::Delete, vec![])]);
    // A download before the server heard: Cy stays deleted.
    run(&mut s, "sync.applyContacts", json!({"download": download(account, vec![person("c-bo", "Bo"), person("c-cy", "Cy")])}));
    assert!(s.mailbox.contacts.values().all(|c| c.first != "Cy"));
    let op = upload(&mut s, account).ops.remove(0);
    assert_eq!((op.kind, op.remote.as_str(), op.fields.is_empty()), (ContactChangeKind::Delete, "c-cy", true));
    answer(&mut s, account, &op, ContactResult::Done, "");
    assert!(s.mailbox.contact_changes.is_empty());
}

#[test]
fn every_op_meets_every_answer() {
    use ContactChangeKind::{Change, Create, Delete};
    use ContactResult::{Denied, Done, Failed, Gone, Refused};
    for kind in [Create, Change, Delete] {
        for result in [Done, Gone, Refused, Denied, Failed] {
            let (mut s, account) = session();
            let bo = called(&s, "Bo");
            let id = match kind {
                Create => run(&mut s, "people.new", json!({"first": "Dee"}))["id"].as_u64().unwrap(),
                Change => {
                    run(&mut s, "people.edit", json!({"id": bo, "last": "Marsh"}));
                    bo
                }
                Delete => {
                    run(&mut s, "people.delete", json!({"id": bo}));
                    bo
                }
            };
            let op = upload(&mut s, account).ops.remove(0);
            let said = answer(&mut s, account, &op, result, if kind == Create { "c-dee" } else { "" });
            let what = format!("{kind:?} {result:?}");
            let c = s.mailbox.contact(id).cloned();
            let waiting = notes(&s).into_iter().map(|(_, kind, _)| kind).collect::<Vec<_>>();
            match (kind, result) {
                (_, Done) | (Delete, Gone) => assert!(waiting.is_empty(), "{what}"),
                (Create, Gone | Refused) => {
                    // Kept on this computer, and said.
                    assert!(waiting.is_empty() && c.as_ref().is_some_and(|c| c.folder == 0 && c.origin.is_local()), "{what}");
                    assert_eq!(said["messages"].as_array().unwrap().len(), 1, "{what}");
                }
                (Change, Gone) => {
                    // Deleted there, changed here: made again.
                    assert_eq!(waiting, [Create], "{what}");
                    assert!(c.as_ref().is_some_and(|c| c.origin.id.is_empty() && c.last == "Marsh"), "{what}");
                }
                (Change, Refused) => {
                    assert!(waiting.is_empty() && c.as_ref().is_some_and(|c| c.last.is_empty() && c.origin.id == "c-bo"), "{what}");
                    assert_eq!(said["refused"], 1, "{what}");
                }
                (Delete, Refused) => {
                    assert!(waiting.is_empty() && s.mailbox.contacts.values().any(|c| c.first == "Bo" && c.origin.id == "c-bo"), "{what}");
                }
                (_, Failed | Denied) => {
                    let note = s.mailbox.contact_changes.first().unwrap();
                    assert_eq!((note.attempts, note.next_try, note.denied), (1, NOW + 30, result == Denied), "{what}");
                    assert_eq!((said["failed"].as_u64(), said["denied"].as_bool()), (Some(1), Some(result == Denied)), "{what}");
                    // Not due yet; and a second refusal of the permission gives up.
                    assert!(upload(&mut s, account).ops.is_empty(), "{what}");
                    if result == Denied {
                        answer(&mut s, account, &op, Denied, "");
                        assert!(s.mailbox.contact_changes.is_empty(), "{what}");
                    }
                }
            }
            assert!(s.mailbox.clone().repair().is_empty(), "{what}");
        }
    }
}

#[test]
fn failures_back_off_and_a_new_sign_in_tries_again_at_once() {
    let (mut s, account) = session();
    let who = called(&s, "Bo");
    run(&mut s, "people.edit", json!({"id": who, "last": "Marsh"}));
    let op = upload(&mut s, account).ops.remove(0);
    for (n, wait) in [(1, 30), (2, 60), (3, 120)] {
        answer(&mut s, account, &op, ContactResult::Failed, "");
        let note = &s.mailbox.contact_changes[0];
        assert_eq!((note.attempts, note.next_try), (n, NOW + wait));
    }
    super::retry_contact_changes(&mut s, account);
    assert_eq!(upload(&mut s, account).ops.len(), 1);
}
