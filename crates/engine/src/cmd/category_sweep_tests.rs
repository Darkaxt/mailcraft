// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A renamed category reaching the mail and the events that only the server has (#851): what the
//! runs are asked, what holds the old name's deletion in Outlook, every way a wait ends, undo, and
//! what an agent is asked.

use mailcraft_model::remote::{
    CategoriesDownload, CategoriesUploaded, CategoryChange, CategoryChangeKind, CategoryOutcome, CategoryRename, CategoryRenamed, CategoryResult,
    EventsUpload, EventsUploaded,
};
use mailcraft_model::sync::{GraphMailRequest, GraphMailResult};
use mailcraft_model::{Category, Id, Mailbox, Rgb};
use serde_json::json;

use crate::Session;

const NOW: i64 = 1_800_000_000;
const RED: Rgb = Rgb(0xD1, 0x3B, 0x3B);
const GREEN: Rgb = Rgb(0x2E, 0x8B, 0x57);

fn tag(name: &str, color: Rgb) -> Category {
    Category { name: name.into(), color }
}

/// A Microsoft account whose server lists "Red category" and "Holiday", and lets the list be changed.
fn rig() -> (Session, Id) {
    let mut s = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
    s.mailbox.categories.clear();
    let a = s.run("account.add", &json!({"email": "a@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    read(&mut s, a, vec![tag("Red category", RED), tag("Holiday", GREEN)]);
    s.run("sync.categoryWrites", &json!({"account": a, "allowed": true})).unwrap();
    (s, a)
}

fn read(s: &mut Session, account: Id, categories: Vec<Category>) {
    let download = CategoriesDownload { account, email: "a@example.org".into(), categories, complete: true };
    s.run("sync.applyCategories", &json!({"download": download})).unwrap();
}

/// What the categories' job would tell the server now.
fn changes(s: &mut Session, account: Id) -> Vec<CategoryChange> {
    let upload = s.run("sync.categoryChanges", &json!({"account": account})).unwrap();
    serde_json::from_value(upload["changes"].clone()).unwrap()
}

fn change(kind: CategoryChangeKind, name: &str) -> CategoryChange {
    CategoryChange { kind, name: name.into(), color: GREEN }
}

/// The categories' job ran, and the server took all of it.
fn job(s: &mut Session, account: Id) -> Vec<CategoryChange> {
    let sent = changes(s, account);
    let outcomes = sent
        .iter()
        .map(|c| CategoryOutcome {
            kind: c.kind,
            name: c.name.clone(),
            color: c.color,
            result: CategoryResult::Done,
            error: String::new(),
            found: false,
        })
        .collect();
    let result = CategoriesUploaded { account, email: "a@example.org".into(), outcomes, ..Default::default() };
    s.run("sync.applyCategoryChanges", &json!({"result": result})).unwrap();
    sent
}

/// What the next mail run is asked to rename.
fn mail_asked(s: &mut Session, account: Id) -> Option<CategoryRename> {
    let request = s.run("sync.graphRequest", &json!({"account": account})).unwrap();
    serde_json::from_value::<GraphMailRequest>(request).unwrap().rename
}

/// What the next calendar job is asked to rename.
fn events_asked(s: &mut Session, account: Id) -> Option<CategoryRename> {
    let upload = s.run("sync.eventChanges", &json!({"account": account})).unwrap();
    serde_json::from_value::<EventsUpload>(upload).unwrap().rename
}

fn renamed(from: &str, to: &str) -> CategoryRenamed {
    CategoryRenamed { from: from.into(), to: to.into(), ..Default::default() }
}

/// A mail run came back with `came`; what it said.
fn mail_came(s: &mut Session, account: Id, came: CategoryRenamed) -> serde_json::Value {
    let result = GraphMailResult { account, email: "a@example.org".into(), renamed: Some(came), ..Default::default() };
    s.run("sync.applyGraph", &json!({"result": result})).unwrap()
}

/// A calendar job came back with `came`; what it said.
fn events_came(s: &mut Session, account: Id, came: CategoryRenamed) -> serde_json::Value {
    let result = EventsUploaded { account, email: "a@example.org".into(), renamed: Some(came), ..Default::default() };
    s.run("sync.applyEventChanges", &json!({"result": result})).unwrap()
}

fn done(from: &str, to: &str) -> CategoryRenamed {
    CategoryRenamed { done: true, ..renamed(from, to) }
}

fn rename(s: &mut Session, account: Id, from: &str, to: &str) {
    s.run("category.rename", &json!({"account": account, "from": from, "to": to})).unwrap();
}

#[test]
fn the_old_name_goes_in_outlook_only_once_the_servers_mail_and_events_have_the_new_one() {
    let (mut s, a) = rig();
    rename(&mut s, a, "Holiday", "Holiday 2026");
    // Until the server has the new name nothing there is given it: it would show as unknown.
    assert_eq!((mail_asked(&mut s, a), events_asked(&mut s, a)), (None, None));
    assert_eq!(job(&mut s, a), [change(CategoryChangeKind::Create, "Holiday 2026")]);
    let asked = CategoryRename { from: "Holiday".into(), to: "Holiday 2026".into(), calendars: Vec::new() };
    assert_eq!(mail_asked(&mut s, a), Some(asked.clone()));
    assert_eq!(events_asked(&mut s, a), Some(asked.clone()));
    assert!(changes(&mut s, a).is_empty(), "deleted while mail and events there may have it");
    // A run that did a part of it: asked again, and the old name still waits.
    mail_came(&mut s, a, CategoryRenamed { changed: 2_000, ..renamed("Holiday", "Holiday 2026") });
    assert_eq!(mail_asked(&mut s, a), Some(asked.clone()));
    assert!(changes(&mut s, a).is_empty());
    // The mail is done: the events still hold it.
    mail_came(&mut s, a, done("Holiday", "Holiday 2026"));
    assert_eq!(mail_asked(&mut s, a), None);
    assert!(changes(&mut s, a).is_empty(), "deleted while events there may have it");
    events_came(&mut s, a, done("Holiday", "Holiday 2026"));
    assert_eq!(events_asked(&mut s, a), None);
    assert_eq!(changes(&mut s, a), [change(CategoryChangeKind::Delete, "Holiday")]);
    assert!(s.mailbox.category_sweeps.is_empty(), "{:?}", s.mailbox.category_sweeps);
}

#[test]
fn what_waits_is_kept_in_the_file() {
    let (mut s, a) = rig();
    rename(&mut s, a, "Holiday", "Holiday 2026");
    job(&mut s, a);
    mail_came(&mut s, a, done("Holiday", "Holiday 2026"));
    let back: Mailbox = serde_json::from_str(&serde_json::to_string(&s.mailbox).unwrap()).unwrap();
    assert_eq!(back.category_sweeps, s.mailbox.category_sweeps);
    assert!(back.category_sweeps[&a][0].mail_done && !back.category_sweeps[&a][0].events_done);
    assert!(back.sweep_holds(a, "Holiday"));
}

#[test]
fn a_files_rename_with_spaces_at_the_ends_of_its_names_still_takes_its_answer() {
    let (mut s, a) = rig();
    rename(&mut s, a, "Holiday", "Holiday 2026");
    job(&mut s, a);
    let mut file = serde_json::to_value(&s.mailbox).unwrap();
    let sweep = &mut file["categorySweeps"][a.to_string()][0];
    (sweep["from"], sweep["to"]) = (json!("  Holiday\t"), json!(" Holiday 2026 "));
    file["categorySweeps"][a.to_string()].as_array_mut().unwrap().push(json!({"from": " Red category ", "to": "red category"}));
    s.mailbox = serde_json::from_value(file).unwrap();
    assert_eq!(s.mailbox.category_sweeps[&a].len(), 1, "a rename to the same name is no rename");
    // The answer names it as it was asked for, and ends it: it isn't asked for ever.
    assert_eq!(mail_asked(&mut s, a), Some(CategoryRename { from: "Holiday".into(), to: "Holiday 2026".into(), calendars: Vec::new() }));
    mail_came(&mut s, a, done("Holiday", "Holiday 2026"));
    events_came(&mut s, a, done("Holiday", "Holiday 2026"));
    assert!(s.mailbox.category_sweeps.is_empty());
    assert_eq!(changes(&mut s, a), [change(CategoryChangeKind::Delete, "Holiday")]);
}
