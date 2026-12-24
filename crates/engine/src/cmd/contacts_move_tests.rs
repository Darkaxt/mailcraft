// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Move to contacts folder (#1144): every pair of places, a failure between the two steps, undo
//! at each stage, folders that may only be read.
//!
//! The invariant every test keeps: a contact is never in neither place. The copy a server's folder
//! has is deleted there only after the server has made the new one (an answer with its id, or a
//! download that shows it); a refusal puts it back where it was.

use mailcraft_model::contact_sync::{
    ContactChangeKind, ContactOp, ContactOutcome, ContactResult, ContactsUpload, ContactsUploaded, FolderOwner, RemoteContactFolder,
};
use mailcraft_model::remote::{ContactsDownload, RemoteContact};
use mailcraft_model::{Id, Labeled, PostalAddress};
use serde_json::{Value, json};

use crate::Session;

const NOW: i64 = 1_790_000_000;
const ADA: &str = "ada@example.org";
const EVE: &str = "eve@example.org";

/// The sample mailbox with two Microsoft accounts: Ada's server has Bo and Cy in its main folder
/// and Di in a "Team" folder (one more of Ada's that may be written), Eve's has Fay.
struct Rig {
    s: Session,
    ada: Id,
    eve: Id,
}

impl Rig {
    fn new() -> Self {
        let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
        let ada = add(&mut s, ADA);
        let eve = add(&mut s, EVE);
        run(&mut s, "sync.applyContacts", json!({"download": download(ada, ADA, vec![person("c-bo", "Bo"), person("c-cy", "Cy")])}));
        run(&mut s, "sync.applyContacts", json!({"download": team(ada, true, vec![person("c-di", "Di")])}));
        run(&mut s, "sync.applyContacts", json!({"download": download(eve, EVE, vec![person("e-fay", "Fay")])}));
        Self { s, ada, eve }
    }

    fn called(&self, first: &str) -> Id {
        self.s.mailbox.contacts.values().find(|c| c.first == first).map(|c| c.id).unwrap_or_else(|| panic!("no {first}"))
    }

    fn main(&self, account: Id) -> Id {
        self.s.mailbox.main_contact_folder(account).unwrap()
    }

    fn team(&self) -> Id {
        self.s.mailbox.contact_folder_named(self.ada, &FolderOwner::Mailbox("team@example.org".into()), "f-team").unwrap()
    }

    fn mv(&mut self, ids: &[Id], folder: Id) -> Value {
        run(&mut self.s, "people.moveToFolder", json!({"ids": ids, "folder": folder}))
    }

    fn upload(&mut self, account: Id) -> ContactsUpload {
        serde_json::from_value(run(&mut self.s, "sync.contactChanges", json!({"account": account}))).unwrap()
    }

    fn answer(&mut self, account: Id, op: &ContactOp, result: ContactResult, remote: &str) -> Value {
        let email = if account == self.ada { ADA } else { EVE };
        let outcome = ContactOutcome { op: op.clone(), result, remote: remote.into(), change_key: "ck-new".into(), ..Default::default() };
        let uploaded = ContactsUploaded { account, email: email.into(), outcomes: vec![outcome], ..Default::default() };
        run(&mut self.s, "sync.applyContactChanges", json!({"result": uploaded}))
    }

    /// The ops due for `account`, as (kind, remote id).
    fn due(&mut self, account: Id) -> Vec<(ContactChangeKind, String)> {
        self.upload(account).ops.into_iter().map(|op| (op.kind, op.remote)).collect()
    }

    /// How many contacts called `first` there are, and in which folders.
    fn places(&self, first: &str) -> Vec<Id> {
        let mut v: Vec<Id> = self.s.mailbox.contacts.values().filter(|c| c.first == first).map(|c| c.folder).collect();
        v.sort_unstable();
        v
    }
}

fn add(s: &mut Session, email: &str) -> Id {
    run(s, "account.add", json!({"email": email, "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"}))["id"].as_u64().unwrap()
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

fn download(account: Id, email: &str, contacts: Vec<RemoteContact>) -> ContactsDownload {
    ContactsDownload { account, email: email.into(), complete: true, contacts, ..Default::default() }
}

fn team(account: Id, writable: bool, contacts: Vec<RemoteContact>) -> ContactsDownload {
    let folder = RemoteContactFolder {
        id: "f-team".into(),
        name: "Team".into(),
        owner: FolderOwner::Mailbox("team@example.org".into()),
        writable,
        ..Default::default()
    };
    ContactsDownload { folder: Some(folder), ..download(account, ADA, contacts) }
}

#[test]
fn from_this_computer_into_an_accounts_folder_is_made_there_and_nothing_is_deleted() {
    let mut r = Rig::new();
    let gus = run(&mut r.s, "people.new", json!({"first": "Gus", "folder": 0}))["id"].as_u64().unwrap();
    let main = r.main(r.ada);
    let said = r.mv(&[gus], main);
    assert_eq!(said["moved"][0], json!({"from": gus, "id": gus}));
    assert_eq!((r.places("Gus"), r.s.mailbox.contact(gus).unwrap().origin.account), (vec![main], r.ada));
    assert_eq!(r.due(r.ada), [(ContactChangeKind::Create, String::new())]);
    let op = r.upload(r.ada).ops.remove(0);
    r.answer(r.ada, &op, ContactResult::Done, "c-gus");
    assert!(r.s.mailbox.contact_changes.is_empty());
    assert_eq!(r.s.mailbox.contact(gus).unwrap().origin.id, "c-gus");
}

#[test]
fn between_two_accounts_the_source_is_deleted_only_once_the_target_has_made_it() {
    let mut r = Rig::new();
    let bo = r.called("Bo");
    r.s.sel.contact = Some(bo);
    let eve_main = r.main(r.eve);
    let said = r.mv(&[bo], eve_main);
    let moved = said["moved"][0]["id"].as_u64().unwrap();
    assert_ne!(moved, bo);
    // Moved here at once, and the selection with it.
    assert_eq!((r.places("Bo"), r.s.sel.contact), (vec![eve_main], Some(moved)));
    assert_eq!(r.s.mailbox.contact(moved).unwrap().origin.account, r.eve);
    // Ada's server isn't told to delete Bo yet: Eve's hasn't made him.
    assert!(r.due(r.ada).is_empty());
    // A download of Ada's folder meanwhile doesn't bring Bo back.
    run(&mut r.s, "sync.applyContacts", json!({"download": download(r.ada, ADA, vec![person("c-bo", "Bo"), person("c-cy", "Cy")])}));
    assert_eq!(r.places("Bo"), vec![eve_main]);
    let op = r.upload(r.eve).ops.remove(0);
    assert_eq!((op.kind, op.values.first.as_str()), (ContactChangeKind::Create, "Bo"));
    r.answer(r.eve, &op, ContactResult::Done, "e-bo");
    // Made there: now Ada's copy goes.
    assert_eq!(r.due(r.ada), [(ContactChangeKind::Delete, "c-bo".to_string())]);
    let op = r.upload(r.ada).ops.remove(0);
    r.answer(r.ada, &op, ContactResult::Done, "");
    assert!(r.s.mailbox.contact_changes.is_empty());
    assert_eq!(r.s.mailbox.contact(moved).unwrap().origin.id, "e-bo");
}

#[test]
fn between_two_folders_of_one_account_the_delete_waits_for_the_create() {
    let mut r = Rig::new();
    let (cy, team) = (r.called("Cy"), r.team());
    run(&mut r.s, "people.edit", json!({"id": cy, "last": "Lee"}));
    let moved = r.mv(&[cy], team)["moved"][0]["id"].as_u64().unwrap();
    // The edit not sent yet travels with it.
    assert_eq!(r.s.mailbox.contact(moved).unwrap().last, "Lee");
    let ops = r.upload(r.ada).ops;
    let [op] = ops.as_slice() else { panic!("only the create is due: {ops:?}") };
    assert_eq!((op.kind, op.folder.as_str()), (ContactChangeKind::Create, "f-team"));
    r.answer(r.ada, op, ContactResult::Done, "c-cy-team");
    assert_eq!(r.due(r.ada), [(ContactChangeKind::Delete, "c-cy".to_string())]);
}

// Re-review of #1944 (CS5.1).
