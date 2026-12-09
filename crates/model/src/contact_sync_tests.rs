// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::BTreeSet;

use proptest::prelude::*;

use crate::contact_sync::{ContactChange, ContactChangeKind, ContactField, ContactFolder, FolderOwner, MAX_CONTACT_FOLDERS};
use crate::{Account, Contact, Labeled, Mailbox, Origin};

fn ada() -> Contact {
    Contact { first: "Ada".into(), last: "Lovelace".into(), emails: vec![Labeled::new("work", "ada@example.org")], ..Default::default() }
}

#[test]
fn a_queue_and_its_folders_go_through_a_file_and_back() {
    let mut mb = Mailbox::default();
    let account = mb.add_account(Account { email: "ada@example.org".into(), ..Default::default() });
    let main = mb.ensure_main_contact_folder(account).unwrap();
    let shared = mb
        .add_contact_folder(ContactFolder {
            account,
            remote: "f-1".into(),
            name: "Sales".into(),
            owner: FolderOwner::Mailbox("sales@example.org".into()),
            delta: "https://graph.example.org/delta?token=x".into(),
            ..Default::default()
        })
        .unwrap();
    let id = mb.add_contact(Contact { folder: main, origin: Origin { account, id: "c-1".into(), ..Default::default() }, ..ada() });
    mb.contact_changes.push(ContactChange {
        account,
        kind: ContactChangeKind::Change,
        contact: id,
        folder: main,
        remote: "c-1".into(),
        fields: BTreeSet::from([ContactField::Last, ContactField::Categories]),
        base: Some(Box::new(ada())),
        attempts: 2,
        next_try: 1_800_000_000,
        ..Default::default()
    });
    mb.contact_place = Some(shared);
    let back: Mailbox = serde_json::from_str(&serde_json::to_string(&mb).unwrap()).unwrap();
    assert_eq!((&back.contact_folders, &back.contact_changes, back.contact_place), (&mb.contact_folders, &mb.contact_changes, mb.contact_place));
    assert_eq!(back.contact(id).unwrap().folder, main);
    assert!(back.clone().repair().is_empty());
}

/// Review of #1937: only folders that can be kept count towards the cap; new keys never land on
/// an item still to be given one; a deletion waiting under a key out of range gets one in range.
#[test]
fn repair_counts_only_kept_folders_and_rehomes_without_losing_anything() {
    const MAX: crate::Id = 1 << 53;
    let mut mb = Mailbox::default();
    let account = mb.add_account(Account { email: "ada@example.org".into(), ..Default::default() });
    mb.contact_folders.push(ContactFolder { id: 0, account, remote: "bad".into(), ..Default::default() });
    mb.contact_folders.push(ContactFolder { id: MAX + 9, account, remote: "big".into(), ..Default::default() });
    for n in 0..MAX_CONTACT_FOLDERS {
        let id = mb.alloc_id();
        mb.contact_folders.push(ContactFolder { id, account, remote: format!("f-{n}"), ..Default::default() });
    }
    let main = mb.contact_folders.last().map(|f| f.id).unwrap();
    // A contact at the top of the range, two above it, and two events above it whose keys the
    // contacts' new ones would reach.
    mb.contacts.insert(MAX, std::sync::Arc::new(Contact { id: MAX, ..ada() }));
    for k in [MAX + 1, MAX + 2] {
        mb.contacts.insert(k, std::sync::Arc::new(Contact { id: k, first: format!("c{k}"), ..Default::default() }));
    }
    for k in [MAX + 1, MAX + 3] {
        mb.events.insert(k, std::sync::Arc::new(crate::Event { id: k, title: format!("e{k}"), ..Default::default() }));
    }
    let base = Some(Box::new(ada()));
    mb.contact_changes.push(ContactChange {
        account,
        kind: ContactChangeKind::Delete,
        contact: MAX + 50,
        folder: main,
        remote: "c-9".into(),
        base,
        ..Default::default()
    });
    mb.repair();
    assert_eq!(mb.contact_folders.len(), MAX_CONTACT_FOLDERS);
    assert_eq!((mb.contacts.len(), mb.events.len()), (3, 2));
    assert_eq!(mb.contact_changes.len(), 1);
    // The deletion's key is the next one after every key given out: no item has it, and the
    // next new item doesn't get it.
    let id = mb.contact_changes[0].contact;
    let top = mb.contacts.keys().chain(mb.events.keys()).copied().max().unwrap();
    assert_eq!(id, top + 1);
    assert!(mb.clone().alloc_id() > id);
}

/// Review of #1935/#1936: a contact of an account that is gone is this computer's, and a change
/// that couldn't be sent or put back doesn't wait for ever.
#[test]
fn repair_frees_contacts_of_gone_accounts_and_drops_changes_that_cant_be_sent() {
    let mut mb = Mailbox::default();
    let account = mb.add_account(Account { email: "ada@example.org".into(), ..Default::default() });
    let main = mb.ensure_main_contact_folder(account).unwrap();
    let stray = mb.add_contact(Contact { origin: Origin { account: 999, id: "x".into(), ..Default::default() }, ..ada() });
    let id = mb.add_contact(Contact { folder: main, origin: Origin { account, id: "c-1".into(), ..Default::default() }, ..ada() });
    let change = |kind, remote: &str, base: bool, fields: &[ContactField]| ContactChange {
        account,
        kind,
        contact: id,
        folder: main,
        remote: remote.into(),
        base: base.then(|| Box::new(ada())),
        fields: fields.iter().copied().collect(),
        ..Default::default()
    };
    mb.contact_changes = vec![
        change(ContactChangeKind::Delete, "c-1", false, &[]),
        change(ContactChangeKind::Delete, "", true, &[]),
        change(ContactChangeKind::Change, "c-1", true, &[]),
        change(ContactChangeKind::Change, "c-1", false, &[ContactField::Last]),
        ContactChange { folder: 4242, ..change(ContactChangeKind::Create, "", false, &[]) },
        ContactChange { account: 999, ..change(ContactChangeKind::Create, "", false, &[]) },
        change(ContactChangeKind::Change, "c-1", true, &[ContactField::Last]),
        ContactChange { contact: 4_243, ..change(ContactChangeKind::Delete, "c-1", true, &[]) },
        change(ContactChangeKind::Create, "", false, &[]),
    ];
    let said = mb.repair();
    assert!(said.iter().any(|l| l.contains("couldn't be sent")), "{said:?}");
    assert_eq!(
        mb.contact_changes.iter().map(|c| c.kind).collect::<Vec<_>>(),
        [ContactChangeKind::Change, ContactChangeKind::Delete, ContactChangeKind::Create]
    );
    assert!(mb.contact(stray).unwrap().origin.is_local());
    assert!(mb.repair().is_empty());
}

fn person() -> impl Strategy<Value = Contact> {
    let word = prop::sample::select(vec!["", "a", "b"]);
    (
        word.clone(),
        word.clone(),
        word.clone(),
        word.clone(),
        word.clone(),
        prop::option::of(Just(mailcraft_time::Date { year: 2000, month: 1, day: 1 })),
        word,
    )
        .prop_map(|(first, last, company, notes, email, birthday, category)| Contact {
            first: first.into(),
            last: last.into(),
            company: company.into(),
            notes: notes.into(),
            emails: if email.is_empty() { Vec::new() } else { vec![Labeled::new("work", email)] },
            birthday,
            categories: if category.is_empty() { Vec::new() } else { vec![category.to_string()] },
            ..Default::default()
        })
}

proptest! {
    /// Changed in both places: what the owner changed is theirs, every other field the server's.
    #[test]
    fn a_merge_keeps_the_owners_fields_and_the_servers_rest(base in person(), mine in person(), theirs in person()) {
        let changed = ContactField::changed(&base, &mine);
        let merged = ContactField::merged(&mine, &theirs, &changed);
        for field in ContactField::ALL {
            let from = if changed.contains(&field) { &mine } else { &theirs };
            prop_assert!(!field.differs(&merged, from), "{field:?}");
        }
        // Nothing changed here: the server's version, whole.
        prop_assert_eq!(ContactField::merged(&base, &theirs, &ContactField::changed(&base, &base)), theirs.clone());
    }
}

/// The places an Exchange server has (#962): each number whose label names a key of its own
/// takes it, the rest follow Graph's rule, and what doesn't fit stays on this computer.
#[test]
fn ews_places_fill_the_servers_fixed_keys() {
    use crate::contact_sync::{ews_places, keep_ews_overflow};
    let phones = vec![
        Labeled::new("mobile", "+1 1"),
        Labeled::new("home", "2"),
        Labeled::new("home", "3"),
        Labeled::new("home", "4"),
        Labeled::new("other", "5"),
        Labeled::new("work", "6"),
        Labeled::new("work", "7"),
        Labeled::new("work", "8"),
        Labeled::new("home fax", "9"),
        Labeled::new("pager", "10"),
    ];
    let places = ews_places(&[], &phones, &[], &[]);
    assert_eq!(
        places.phones,
        [
            (0, "MobilePhone"),
            (8, "HomeFax"),
            (9, "Pager"),
            (1, "HomePhone"),
            (2, "HomePhone2"),
            (4, "OtherTelephone"),
            (5, "BusinessPhone"),
            (6, "BusinessPhone2"),
        ]
    );
    assert!(!places.has_phone(3), "the third home number has no key left");
    assert!(!places.has_phone(7), "the third business number has no key left");
    // a merge keeps what the server has no key for: the third home number and the third
    // business number never left this computer, the server's copy comes back to compare with
    let old = Contact { phones: phones.clone(), ..ada() };
    let mut fresh = Contact {
        phones: vec![
            phones[0].clone(),
            phones[8].clone(),
            phones[9].clone(),
            phones[1].clone(),
            phones[2].clone(),
            phones[4].clone(),
            phones[5].clone(),
            phones[6].clone(),
        ],
        ..ada()
    };
    let base = keep_ews_overflow(&mut fresh, &old);
    assert_eq!(fresh.phones.len(), 10, "what the server can't hold stays on this computer");
    assert_eq!((fresh.phones[8].value.as_str(), fresh.phones[9].value.as_str()), ("4", "8"));
    // The server's copy holds those two as well: entries that still have no place there must
    // not read as a change, or every download would note the same one again.
    assert_eq!(base.phones.len(), 10, "the server's copy holds every kept entry, and none twice");
    assert_eq!((base.phones[8].value.as_str(), base.phones[9].value.as_str()), ("4", "8"));
    assert_eq!(&base.phones[..8], &fresh.phones[..8], "what the server sent is its own, unchanged");
}
