// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A Microsoft account's list of categories kept in step with its server both ways (#661): what
//! is sent, what the server's answers and lists do here, read-only lists, undo.

use mailcraft_model::remote::{CategoriesDownload, CategoriesUploaded, CategoryChange, CategoryChangeKind, CategoryOutcome, CategoryResult};
use mailcraft_model::{Action, Category, Condition, FolderKind, GREY_CATEGORY, Id, Mailbox, Message, Rgb, Rule};
use serde_json::json;

use crate::Session;
use crate::agent::{Class, Verdict, check};
use crate::cmd::remote;

const NOW: i64 = 1_800_000_000;
/// Outlook's red, green and blue (`preset0`, `preset4`, `preset7`).
const RED: Rgb = Rgb(0xD1, 0x3B, 0x3B);
const GREEN: Rgb = Rgb(0x2E, 0x8B, 0x57);
const BLUE: Rgb = Rgb(0x2F, 0x6F, 0xD0);

fn tag(name: &str, color: Rgb) -> Category {
    Category { name: name.into(), color }
}

/// A Microsoft account whose server lists `on_server`, read once; the shared list is empty.
fn rig(on_server: Vec<Category>, writes: bool) -> (Session, Id) {
    let mut s = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
    s.mailbox.categories.clear();
    let a = s.run("account.add", &json!({"email": "a@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    read(&mut s, a, on_server);
    if writes {
        s.run("sync.categoryWrites", &json!({"account": a, "allowed": true})).unwrap();
    }
    (s, a)
}

fn read(s: &mut Session, account: Id, categories: Vec<Category>) {
    let download = CategoriesDownload { account, email: "a@example.org".into(), categories, complete: true };
    s.run("sync.applyCategories", &json!({"download": download})).unwrap();
}

fn changes(s: &mut Session, account: Id) -> Vec<CategoryChange> {
    let upload = s.run("sync.categoryChanges", &json!({"account": account})).unwrap();
    serde_json::from_value(upload["changes"].clone()).unwrap()
}

fn change(kind: CategoryChangeKind, name: &str, color: Rgb) -> CategoryChange {
    CategoryChange { kind, name: name.into(), color }
}

/// The server took every change of `sent`.
fn took(s: &mut Session, account: Id, sent: &[CategoryChange]) {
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
    // (And nothing that only the server has carries a renamed category's old name, #851: what
    // holds a deletion in these tests is what is kept here. `category_sweep_tests` has the rest.)
    swept(s, account);
}

/// The server has given what isn't kept here the new name of every rename it has the new name
/// of (#851): its mail and its events, both answered as done.
fn swept(s: &mut Session, account: Id) {
    for mail in [true, false] {
        while let Some(next) = if mail { s.mailbox.mail_rename(account) } else { s.mailbox.events_rename(account) } {
            let came = mailcraft_model::remote::CategoryRenamed { from: next.from, to: next.to, done: true, ..Default::default() };
            s.mailbox.take_renamed(account, mail, &came);
        }
    }
}

fn answer(s: &mut Session, account: Id, kind: CategoryChangeKind, name: &str, color: Rgb, result: CategoryResult) -> serde_json::Value {
    refused_with(s, account, kind, name, color, result, "")
}

/// [`answer`], with the server's reason.
fn refused_with(
    s: &mut Session,
    account: Id,
    kind: CategoryChangeKind,
    name: &str,
    color: Rgb,
    result: CategoryResult,
    why: &str,
) -> serde_json::Value {
    let outcome = CategoryOutcome { kind, name: name.into(), color, result, error: why.into(), found: false };
    let result = CategoriesUploaded { account, email: "a@example.org".into(), outcomes: vec![outcome], ..Default::default() };
    s.run("sync.applyCategoryChanges", &json!({"result": result})).unwrap()
}

fn names(s: &Session, account: Id) -> Vec<String> {
    s.mailbox.categories_of(account).iter().map(|c| c.name.clone()).collect()
}

fn message_of(s: &mut Session, account: Id, categories: &[&str]) -> Id {
    let folder = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let categories = categories.iter().map(|c| c.to_string()).collect();
    s.mailbox.add_message(Message { folder, categories, ..Default::default() }).unwrap()
}

#[test]
fn a_list_whose_server_may_not_be_changed_is_read_only_whichever_way_it_is_asked() {
    let (mut s, a) = rig(vec![tag("Red category", RED)], false);
    let m = message_of(&mut s, a, &[]);
    let before = s.mailbox.categories_of(a).to_vec();
    for (command, params) in [
        ("category.set", json!({"account": a, "name": "New", "color": "#2E8B57"})),
        ("category.set", json!({"account": a, "name": "Red category", "color": "#2E8B57"})),
        ("category.rename", json!({"account": a, "from": "Red category", "to": "Urgent"})),
        ("category.remove", json!({"account": a, "name": "Red category"})),
        // A name nobody defined can't join the list either.
        ("mail.categorize", json!({"id": m, "category": "Brand new"})),
    ] {
        let refused = s.run(command, &params).unwrap_err().to_string();
        assert!(refused.contains("a@example.org") && refused.contains("read-only here"), "{command}: {refused}");
    }
    assert_eq!(s.mailbox.categories_of(a), before);
    // A category of the list goes on an item as ever.
    s.run("mail.categorize", &json!({"id": m, "category": "red category"})).unwrap();
    assert_eq!(s.mailbox.message(m).unwrap().categories, ["Red category"]);
    // Nothing waits to go, and the list says so.
    assert!(changes(&mut s, a).is_empty());
    assert_eq!(s.run("category.list", &json!({"account": a})).unwrap()["readOnly"], json!(true));
}

#[test]
fn what_is_changed_here_is_the_difference_from_the_servers_list_and_a_deletion_waits_on_what_is_made() {
    let (mut s, a) = rig(vec![tag("Red category", RED), tag("Old", RED), tag("client", GREEN)], true);
    assert!(changes(&mut s, a).is_empty(), "a read leaves nothing to send");
    s.run("category.set", &json!({"account": a, "name": "Travel", "color": "#2E8B57"})).unwrap();
    s.run("category.set", &json!({"account": a, "name": "red category", "color": "#2F6FD0"})).unwrap();
    s.run("category.remove", &json!({"account": a, "name": "Old"})).unwrap();
    // A name in other letters only is deleted and made again side by side; a deletion waits
    // while anything is to be made.
    s.run("category.rename", &json!({"account": a, "from": "client", "to": "Client"})).unwrap();
    assert_eq!(
        changes(&mut s, a),
        [
            change(CategoryChangeKind::Delete, "client", GREEN),
            change(CategoryChangeKind::Create, "Client", GREEN),
            change(CategoryChangeKind::Create, "Travel", GREEN),
            change(CategoryChangeKind::Color, "Red category", BLUE),
        ]
    );
    let sent = changes(&mut s, a);
    took(&mut s, a, &sent);
    assert_eq!(changes(&mut s, a), [change(CategoryChangeKind::Delete, "Old", RED)]);
    // Taken: nothing is left to send, and a read of the same list changes nothing.
    let sent = changes(&mut s, a);
    took(&mut s, a, &sent);
    assert!(changes(&mut s, a).is_empty());
    let server = vec![tag("Red category", BLUE), tag("Client", GREEN), tag("Travel", GREEN)];
    read(&mut s, a, server);
    assert_eq!(names(&s, a), ["Red category", "Client", "Travel"]);
    assert!(changes(&mut s, a).is_empty());
}

#[test]
fn a_read_follows_the_server_for_what_wasnt_changed_here_and_keeps_what_waits() {
    let (mut s, a) = rig(vec![tag("Red category", RED), tag("Gone there", RED), tag("Mine", RED), tag("Kept", RED)], true);
    let m = message_of(&mut s, a, &["Gone there", "Kept"]);
    s.run("category.set", &json!({"account": a, "name": "Mine", "color": "#2E8B57"})).unwrap();
    s.run("category.remove", &json!({"account": a, "name": "Kept"})).unwrap();
    // Outlook meanwhile: Red recoloured, Gone there deleted, Mine and Kept as they were, one new,
    // Red category written otherwise.
    read(&mut s, a, vec![tag("RED CATEGORY", BLUE), tag("Mine", RED), tag("Kept", RED), tag("From Outlook", GREEN)]);
    assert_eq!(names(&s, a), ["RED CATEGORY", "Mine", "From Outlook"]);
    assert_eq!(s.mailbox.category_color_of(a, "red category"), BLUE);
    assert_eq!(s.mailbox.category_color_of(a, "Mine"), GREEN, "changed here, not sent: stays");
    // A deletion there wins; what carries the name keeps it, in grey.
    assert_eq!(s.mailbox.message(m).unwrap().categories, ["Gone there"]);
    assert_eq!(s.mailbox.category_color_of(a, "Gone there"), GREY_CATEGORY);
    assert_eq!(changes(&mut s, a), [change(CategoryChangeKind::Delete, "Kept", RED), change(CategoryChangeKind::Color, "Mine", GREEN)]);
}

#[test]
fn what_the_server_refused_is_put_back_and_said() {
    let (mut s, a) = rig(vec![tag("Red category", RED), tag("Old", RED)], true);
    s.run("category.set", &json!({"account": a, "name": "Travel", "color": "#2E8B57"})).unwrap();
    s.run("category.set", &json!({"account": a, "name": "Red category", "color": "#2E8B57"})).unwrap();
    s.run("category.remove", &json!({"account": a, "name": "Old"})).unwrap();
    // The deletion waits on what is made; when the server won't make it, the deletion, which is
    // no rename's, goes all the same (#661).
    let said = answer(&mut s, a, CategoryChangeKind::Create, "Travel", GREEN, CategoryResult::Refused);
    assert!(said["messages"][0].as_str().unwrap().contains("Travel"));
    assert!(!said["messages"].to_string().contains("wasn't deleted"), "{said}");
    answer(&mut s, a, CategoryChangeKind::Color, "Red category", GREEN, CategoryResult::Refused);
    assert_eq!(s.mailbox.category_color_of(a, "Red category"), RED);
    assert!(s.mailbox.category_is_local(a, "Travel"), "kept on this computer only");
    assert_eq!(changes(&mut s, a), [change(CategoryChangeKind::Delete, "Old", RED)]);
    // (Refused there, as below: it is put back.)
    answer(&mut s, a, CategoryChangeKind::Delete, "Old", RED, CategoryResult::Refused);
    assert!(s.mailbox.category_of(a, "Old").is_some());
    // A deletion refused: back on the list.
    s.run("category.remove", &json!({"account": a, "name": "Old"})).unwrap();
    assert_eq!(changes(&mut s, a), [change(CategoryChangeKind::Delete, "Old", RED)]);
    let said = answer(&mut s, a, CategoryChangeKind::Delete, "Old", RED, CategoryResult::Refused);
    assert!(said["messages"][0].as_str().unwrap().contains("back on the list"), "{said}");
    assert!(s.mailbox.category_of(a, "Old").is_some());
    assert!(changes(&mut s, a).is_empty());
    // Not now: it goes again.
    s.run("category.set", &json!({"account": a, "name": "Red category", "color": "#2F6FD0"})).unwrap();
    answer(&mut s, a, CategoryChangeKind::Color, "Red category", BLUE, CategoryResult::Failed);
    assert_eq!(changes(&mut s, a), [change(CategoryChangeKind::Color, "Red category", BLUE)]);
    // The server says the sign-in doesn't cover it: read-only from now on.
    answer(&mut s, a, CategoryChangeKind::Color, "Red category", BLUE, CategoryResult::Denied);
    assert!(s.mailbox.categories_read_only(a).is_some());
}

#[test]
fn an_undo_of_a_change_the_server_took_sends_the_reverse() {
    let (mut s, a) = rig(vec![tag("Red category", RED), tag("Old", GREEN)], true);
    let m = message_of(&mut s, a, &["Old"]);
    s.run("category.remove", &json!({"account": a, "name": "Old"})).unwrap();
    let sent = changes(&mut s, a);
    took(&mut s, a, &sent);
    // Outlook adds one meanwhile.
    read(&mut s, a, vec![tag("Red category", RED), tag("From Outlook", BLUE)]);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(names(&s, a), ["Red category", "Old", "From Outlook"]);
    assert_eq!(s.mailbox.message(m).unwrap().categories, ["Old"]);
    assert_eq!(changes(&mut s, a), [change(CategoryChangeKind::Create, "Old", GREEN)], "and nothing of what Outlook added");
    // Redo: deleted again, and the server is told so once it has it.
    s.run("edit.redo", &json!({})).unwrap();
    assert!(changes(&mut s, a).is_empty(), "the server doesn't have it: nothing to do");
    // An undo of a change not sent yet leaves nothing to send.
    s.run("category.set", &json!({"account": a, "name": "Travel", "color": "#2E8B57"})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert!(changes(&mut s, a).is_empty());
}

/// Fill `a`'s list to the limit with categories kept on this computer alone.
fn full(s: &mut Session, a: Id) {
    let mut long = s.mailbox.categories_of(a).to_vec();
    let mut local = s.mailbox.local_categories.get(&a).cloned().unwrap_or_default();
    let mut i = 0;
    while long.len() < mailcraft_model::MAX_CATEGORIES {
        long.push(tag(&format!("Here {i}"), GREEN));
        local.push(format!("Here {i}"));
        i += 1;
    }
    s.mailbox.account_categories.insert(a, long);
    s.mailbox.local_categories.insert(a, local);
}

fn deletes(s: &mut Session, a: Id) -> Vec<String> {
    changes(s, a).into_iter().filter(|c| c.kind == CategoryChangeKind::Delete).map(|c| c.name).collect()
}

// A delete on the server can't be undone: it goes only for a name the owner took off the list
// here, never for one the list had no room for, whichever way it came to be left out. One test
// per way.

#[test]
fn one_made_in_outlook_while_the_list_is_full_is_not_deleted_there() {
    let (mut s, a) = rig(vec![tag("Red category", RED)], true);
    full(&mut s, a);
    let there = vec![tag("Red category", RED), tag("Made in Outlook", GREEN)];
    read(&mut s, a, there.clone());
    assert!(s.mailbox.category_of(a, "Made in Outlook").is_none());
    assert!(changes(&mut s, a).is_empty(), "{:?}", changes(&mut s, a));
    read(&mut s, a, there.clone());
    assert!(changes(&mut s, a).is_empty());
    // Room made: it comes.
    s.run("category.remove", &json!({"account": a, "name": "Here 0"})).unwrap();
    read(&mut s, a, there);
    assert!(s.mailbox.category_of(a, "Made in Outlook").is_some());
    assert!(changes(&mut s, a).is_empty());
}

/// A download of `account`'s server for `email`.
fn read_as(s: &mut Session, account: Id, email: &str, categories: Vec<Category>) {
    let download = CategoriesDownload { account, email: email.into(), categories, complete: true };
    s.run("sync.applyCategories", &json!({"download": download})).unwrap();
}

#[test]
fn a_rename_deletes_the_old_name_only_once_the_server_has_the_new_one() {
    let (mut s, a) = rig(vec![tag("Red category", RED), tag("Old", GREEN)], true);
    s.run("category.rename", &json!({"account": a, "from": "Old", "to": "New"})).unwrap();
    assert_eq!(changes(&mut s, a), [change(CategoryChangeKind::Create, "New", GREEN)]);
    // Not made for now: the old name still waits.
    answer(&mut s, a, CategoryChangeKind::Create, "New", GREEN, CategoryResult::Failed);
    assert_eq!(changes(&mut s, a), [change(CategoryChangeKind::Create, "New", GREEN)]);
    // An answer lost: the next read shows the server made it, and only then the old one goes.
    read(&mut s, a, vec![tag("Red category", RED), tag("Old", GREEN), tag("New", GREEN)]);
    // (Once what only the server has of it is done, #851.)
    swept(&mut s, a);
    assert_eq!(changes(&mut s, a), [change(CategoryChangeKind::Delete, "Old", GREEN)]);

    // The server won't make it: the old name stays there, and comes back here.
    let (mut s, a) = rig(vec![tag("Red category", RED), tag("Old", GREEN)], true);
    s.run("category.rename", &json!({"account": a, "from": "Old", "to": "New"})).unwrap();
    let said = answer(&mut s, a, CategoryChangeKind::Create, "New", GREEN, CategoryResult::Refused);
    assert!(said["messages"].to_string().contains("\"Old\\\" wasn't deleted in Outlook"), "{said}");
    assert!(changes(&mut s, a).is_empty(), "{:?}", changes(&mut s, a));
    read(&mut s, a, vec![tag("Red category", RED), tag("Old", GREEN)]);
    assert_eq!(names(&s, a), ["Red category", "New", "Old"]);
    assert!(s.mailbox.category_is_local(a, "New"));
    assert!(changes(&mut s, a).is_empty());
}

fn outcome(kind: CategoryChangeKind, name: &str, color: Rgb, result: CategoryResult) -> CategoryOutcome {
    CategoryOutcome { kind, name: name.into(), color, result, error: String::new(), found: false }
}

/// A Microsoft account whose list came across with "Old local", kept on this computer only.
fn rig_with_local() -> (Session, Id) {
    let mut s = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
    s.mailbox.categories = vec![tag("Old local", GREEN)];
    let a = s.run("account.add", &json!({"email": "a@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    s.run("sync.categoryWrites", &json!({"account": a, "allowed": true})).unwrap();
    read(&mut s, a, vec![tag("Red category", RED)]);
    assert!(s.mailbox.category_is_local(a, "Old local"));
    (s, a)
}

#[test]
fn an_undo_never_deletes_in_outlook_one_of_outlooks_own_that_shares_a_name_kept_here() {
    // A removal undone after Outlook made one of that name.
    let (mut s, a) = rig_with_local();
    s.run("category.remove", &json!({"account": a, "name": "Old local"})).unwrap();
    read(&mut s, a, vec![tag("Red category", RED), tag("Old local", BLUE)]);
    s.run("edit.undo", &json!({})).unwrap();
    assert!(deletes(&mut s, a).is_empty(), "{:?}", deletes(&mut s, a));
    assert!(!s.mailbox.category_is_local(a, "Old local"), "Outlook's now");
    // A rename undone after the same.
    let (mut s, a) = rig_with_local();
    s.run("category.rename", &json!({"account": a, "from": "Old local", "to": "Still local"})).unwrap();
    read(&mut s, a, vec![tag("Red category", RED), tag("Old local", BLUE)]);
    s.run("edit.undo", &json!({})).unwrap();
    assert!(deletes(&mut s, a).is_empty(), "{:?}", deletes(&mut s, a));
    // But an undo of Add to Outlook takes it off Outlook again, once Outlook has it.
    let (mut s, a) = rig_with_local();
    s.run("category.addToOutlook", &json!({"account": a, "name": "Old local"})).unwrap();
    let sent = changes(&mut s, a);
    took(&mut s, a, &sent);
    s.run("edit.undo", &json!({})).unwrap();
    assert!(s.mailbox.category_is_local(a, "Old local"));
    assert_eq!(deletes(&mut s, a), ["Old local"]);
}

// ---- review6: extra paths ----

#[test]
fn an_agent_without_delete_cannot_undo_what_deletes_a_category_in_outlook() {
    let (mut s, a) = rig_with_local();
    s.run("category.addToOutlook", &json!({"account": a, "name": "Old local"})).unwrap();
    let sent = changes(&mut s, a);
    took(&mut s, a, &sent);
    let before = s.mailbox.clone();
    s.agent = Some(vec![Class::Accounts, Class::Send, Class::Settings]);
    let refused = s.run("edit.undo", &json!({})).unwrap_err().to_string();
    assert!(refused.contains("delete categories in Outlook"), "{refused}");
    s.agent = None;
    assert!(s.mailbox == before);
    assert!(deletes(&mut s, a).is_empty());
}

/// Every name the jobs delete in Outlook, each job taken whole, until nothing is left to send; a
/// deletion that the same job makes again in other letters is left out.
fn deleted_by_the_jobs(s: &mut Session, a: Id) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..20 {
        let sent = changes(s, a);
        if sent.is_empty() {
            break;
        }
        let made: Vec<&str> = sent.iter().filter(|c| c.kind == CategoryChangeKind::Create).map(|c| c.name.as_str()).collect();
        for c in sent.iter().filter(|c| c.kind == CategoryChangeKind::Delete) {
            if !made.iter().any(|n| mailcraft_model::sync::same_category(n, &c.name)) {
                out.push(c.name.clone());
            }
        }
        took(s, a, &sent);
    }
    out
}

/// What the agent gate says an undo (`redo`: redo) deletes in Outlook, and what the jobs after it
/// newly delete there.
fn said_and_deleted(s: &mut Session, a: Id, redo: bool) -> (Vec<String>, Vec<String>) {
    let mut said = s.undo_deletes_categories(redo);
    let mut without = Session::at(s.mailbox.clone(), NOW, 0);
    let anyway = deleted_by_the_jobs(&mut without, a);
    s.run(if redo { "edit.redo" } else { "edit.undo" }, &json!({})).unwrap();
    let mut deleted: Vec<String> =
        deleted_by_the_jobs(s, a).into_iter().filter(|n| !anyway.iter().any(|w| mailcraft_model::sync::same_category(w, n))).collect();
    said.sort();
    deleted.sort();
    (said, deleted)
}

#[test]
fn the_gate_names_what_the_jobs_then_delete_in_outlook() {
    // An undo of Add to Outlook while another step's job is done.
    let (mut s, a) = rig_with_local();
    s.run("category.addToOutlook", &json!({"account": a, "name": "Old local"})).unwrap();
    let sent = changes(&mut s, a);
    took(&mut s, a, &sent);
    s.run("category.remove", &json!({"account": a, "name": "Red category"})).unwrap();
    let sent = changes(&mut s, a);
    took(&mut s, a, &sent);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(said_and_deleted(&mut s, a, false), (vec!["Old local".to_string()], vec!["Old local".to_string()]));
    // A redo of a removal whose undo the server took.
    let (mut s, a) = rig(vec![tag("Red category", RED), tag("Old", GREEN)], true);
    s.run("category.remove", &json!({"account": a, "name": "Old"})).unwrap();
    let sent = changes(&mut s, a);
    took(&mut s, a, &sent);
    s.run("edit.undo", &json!({})).unwrap();
    let sent = changes(&mut s, a);
    assert_eq!(sent, [change(CategoryChangeKind::Create, "Old", GREEN)]);
    took(&mut s, a, &sent);
    assert_eq!(said_and_deleted(&mut s, a, true), (vec!["Old".to_string()], vec!["Old".to_string()]));
    // A redo of a removal after a change of letters, none of it sent yet.
    let (mut s, a) = rig(vec![tag("Red category", RED), tag("Foo", GREEN)], true);
    s.run("category.rename", &json!({"account": a, "from": "Foo", "to": "foo"})).unwrap();
    s.run("category.remove", &json!({"account": a, "name": "foo"})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(said_and_deleted(&mut s, a, true), (vec!["Foo".to_string()], vec!["Foo".to_string()]));
    // Nothing, when the owner's own deletion waits on a creation, or a removal is undone before
    // anything was sent.
    let (mut s, a) = rig(vec![tag("Red category", RED), tag("K", GREEN)], true);
    s.run("category.remove", &json!({"account": a, "name": "K"})).unwrap();
    s.run("category.set", &json!({"account": a, "name": "Y", "color": "#2E8B57"})).unwrap();
    assert_eq!(said_and_deleted(&mut s, a, false), (vec![], vec![]));
    let (mut s, a) = rig(vec![tag("Red category", RED), tag("Old", GREEN)], true);
    s.run("category.set", &json!({"account": a, "name": "New", "color": "#2E8B57"})).unwrap();
    s.run("category.remove", &json!({"account": a, "name": "Old"})).unwrap();
    assert_eq!(said_and_deleted(&mut s, a, false), (vec![], vec![]));
    // Nothing, when the list may no longer be changed there: it says nothing of Outlook either.
    let (mut s, a) = rig(vec![tag("Red category", RED)], true);
    s.run("category.set", &json!({"account": a, "name": "X", "color": "#2E8B57"})).unwrap();
    let sent = changes(&mut s, a);
    took(&mut s, a, &sent);
    s.run("sync.categoryWrites", &json!({"account": a, "allowed": false})).unwrap();
    if let Verdict::Ask(_, text) = check(&s, "edit.undo", &json!({}), &[]) {
        assert!(!text.contains("in Outlook"), "{text}");
    }
    assert_eq!(said_and_deleted(&mut s, a, false), (vec![], vec![]));
}

// ---- what an agent may do to Outlook's list without the owner (#661) ----

#[test]
fn an_agent_asks_before_it_sends_a_category_to_outlook_or_renames_one_there() {
    let (s, a) = rig_with_local();
    // Sending one kept on this computer only to Outlook, as `tasks.sendLocal` for the to-dos.
    match check(&s, "category.addToOutlook", &json!({"account": a, "name": "Old local"}), &[]) {
        Verdict::Ask(Class::Send, text) => assert!(text.contains("\u{201c}Old local\u{201d}") && text.contains("to Outlook"), "{text}"),
        other => panic!("an agent sends a local category to Outlook unasked: {other:?}"),
    }
    // Renaming one Outlook has: the new name is made there and the old one deleted there.
    match check(&s, "category.rename", &json!({"account": a, "from": "Red category", "to": "Urgent"}), &[]) {
        // Whose Outlook: another account may have the same name.
        Verdict::Ask(Class::Send, text) => assert!(text.contains("in Outlook too") && text.contains("\u{201c}a@example.org\u{201d}"), "{text}"),
        other => panic!("an agent renames a category in Outlook unasked: {other:?}"),
    }
    assert_eq!(check(&s, "category.rename", &json!({"account": a, "from": "Red category", "to": "Urgent"}), &[Class::Send]), Verdict::Run);
    // Asked from a shared mailbox, both name the Outlook they change: its owner's.
    let mut s = s;
    let shared = s.run("account.addSharedMailbox", &json!({"account": a, "address": "team@example.org"})).unwrap()["id"].as_u64().unwrap();
    for (command, params) in [
        ("category.addToOutlook", json!({"account": shared, "name": "Old local"})),
        ("category.rename", json!({"account": shared, "from": "Red category", "to": "Urgent"})),
    ] {
        match check(&s, command, &params, &[]) {
            Verdict::Ask(Class::Send, text) => {
                assert!(text.contains("\u{201c}a@example.org\u{201d}") && !text.contains("team@"), "{command}: {text}")
            }
            other => panic!("{command}: {other:?}"),
        }
    }
    // One kept on this computer only, or on the list IMAP accounts and this computer share, is
    // renamed here alone: nothing to ask.
    assert_eq!(check(&s, "category.rename", &json!({"account": a, "from": "Old local", "to": "Mine"}), &[]), Verdict::Run);
    let mut s = s;
    s.run("category.set", &json!({"name": "Shared", "color": "#2E8B57"})).unwrap();
    assert_eq!(check(&s, "category.rename", &json!({"from": "Shared", "to": "Other"}), &[]), Verdict::Run);
}

#[test]
fn an_agent_is_refused_at_once_a_change_of_a_list_mailcraft_may_not_change_in_outlook() {
    let (mut s, a) = rig_with_local();
    s.run("sync.categoryWrites", &json!({"account": a, "allowed": false})).unwrap();
    let lists =
        |mb: &Mailbox| (mb.account_categories.clone(), mb.local_categories.clone(), mb.synced_categories.clone(), mb.category_renames.clone());
    let before = lists(&s.mailbox);
    for (command, params) in [
        ("category.set", json!({"account": a, "name": "Travel", "color": "#2E8B57"})),
        ("category.rename", json!({"account": a, "from": "Red category", "to": "Urgent"})),
        ("category.remove", json!({"account": a, "name": "Red category"})),
        ("category.addToOutlook", json!({"account": a, "name": "Old local"})),
    ] {
        match check(&s, command, &params, &[]) {
            Verdict::Refuse(text) => {
                // (Not "no permission": it may be that nobody looked yet.)
                assert!(
                    text.contains("read-only here until MailCraft may change them there")
                        && !text.contains("no permission")
                        && !text.contains("Outlook too"),
                    "{command}: {text}"
                )
            }
            other => panic!("{command}: {other:?}"),
        }
        assert!(s.run(command, &params).is_err(), "{command}");
    }
    // Categorize with a name the list hasn't got asks nothing of Outlook: the command refuses it.
    let m = message_of(&mut s, a, &[]);
    assert_eq!(check(&s, "mail.categorize", &json!({"ids": [m], "category": "Travel"}), &[]), Verdict::Run);
    assert!(s.run("mail.categorize", &json!({"ids": [m], "category": "Travel"})).is_err());
    assert!(lists(&s.mailbox) == before);
}

#[test]
fn an_agents_undo_of_an_address_change_sends_nothing_the_old_server_has_and_says_so() {
    let (mut s, a) = rig_with_local();
    s.run("account.edit", &json!({"id": a, "email": "other@example.org"})).unwrap();
    // The other mailbox's list: what the old one had is kept on this computer alone there.
    read_as(&mut s, a, "other@example.org", vec![tag("Theirs", GREEN)]);
    s.run("sync.categoryWrites", &json!({"account": a, "allowed": true})).unwrap();
    assert!(s.mailbox.category_is_local(a, "Red category"));
    // (The fork asks no Accounts question for a reversible account edit; whatever is asked must
    // not claim to send the categories.)
    match check(&s, "edit.undo", &json!({}), &[]) {
        Verdict::Ask(_, text) => assert!(!text.contains("sends the categor"), "{text}"),
        Verdict::Run => {}
        other => panic!("{other:?}"),
    }
    assert!(s.undo_sends_categories(false).is_empty());
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.mailbox.account(a).unwrap().email, "a@example.org");
    assert!(changes(&mut s, a).is_empty(), "{:?}", changes(&mut s, a));
}

/// A rule that moves mail into another account's folder before it gives it a category puts the
/// category on the list of the account the mail lands in, as the rule runs, or, where the move is
/// refused, on its own: an agent's question names both lists (#661).
#[test]
fn a_rule_that_moves_mail_before_it_categorises_it_names_the_list_the_mail_lands_in() {
    let (mut s, a) = rig(vec![tag("Red category", RED)], true);
    let b = s.run("account.add", &json!({"email": "b@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    read_as(&mut s, b, "b@example.org", vec![tag("Red category", RED)]);
    s.run("sync.categoryWrites", &json!({"account": b, "allowed": true})).unwrap();
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    let theirs = s.mailbox.folder_of_kind(b, FolderKind::Inbox).unwrap();
    s.mailbox.rules.push(Rule {
        id: 900,
        name: "R".into(),
        enabled: true,
        account: a,
        conditions: vec![Condition::SubjectContains(vec!["x".into()])],
        actions: vec![Action::MoveTo(theirs), Action::Categorize("Zed".into())],
        ..Default::default()
    });
    match check(&s, "rules.run", &json!({"folder": inbox}), &[]) {
        Verdict::Ask(Class::Send, text) => {
            assert!(text.contains("\u{201c}Zed\u{201d}") && text.contains("b@example.org") && text.contains("a@example.org"), "{text}");
        }
        other => panic!("{other:?}"),
    }
    // One whole message, moved; one with only its headers here, which can't be.
    let m = s.mailbox.add_message(Message { folder: inbox, subject: "x".into(), ..Default::default() }).unwrap();
    let headers = s.mailbox.add_message(Message { folder: inbox, subject: "x 2".into(), incomplete: true, ..Default::default() }).unwrap();
    s.run("rules.run", &json!({"folder": inbox})).unwrap();
    assert_eq!(s.mailbox.message(m).unwrap().account, b);
    assert_eq!(s.mailbox.message(headers).unwrap().account, a);
    // (In the fork a rule waits for the whole of a headers-only message before acting on it.)
    assert!(s.mailbox.category_of(b, "Zed").is_some());
}

/// Deleting a rule its server has deletes no mail, so it is no delete in the fork; while a rule
/// that runs with it gives mail a name new on a list kept in step with Outlook, it is a send (#661).
#[test]
fn deleting_a_server_rule_that_lets_another_give_a_new_category_asks_send() {
    let (mut s, a) = rig(vec![tag("Red category", RED)], true);
    let server = mailcraft_model::ServerRule { id: "srv-1".into(), synced_enabled: true, ..Default::default() };
    s.mailbox.rules = vec![
        Rule {
            id: 911,
            name: "Stop".into(),
            enabled: true,
            stop: true,
            account: a,
            conditions: vec![Condition::SubjectContains(vec!["y".into()])],
            actions: vec![Action::Flag],
            keep: mailcraft_model::Keep::Server,
            server: Some(server),
            ..Default::default()
        },
        Rule {
            id: 912,
            name: "Tag".into(),
            enabled: true,
            account: a,
            conditions: vec![Condition::SubjectContains(vec!["y".into()])],
            actions: vec![Action::Categorize("Zed".into())],
            ..Default::default()
        },
    ];
    let params = json!({"id": 911});
    assert!(matches!(check(&s, "rules.remove", &params, &[]), Verdict::Ask(Class::Send, _)), "it makes a category in Outlook");
    assert_eq!(check(&s, "rules.remove", &params, &[Class::Send]), Verdict::Run, "removing a rule deletes no mail");
}

/// In the fork, rules that delete no mail are no change of settings the owner is asked about: a
/// rule call or an undo of rules asked about as a send (a category made in Outlook) needs nothing
/// else (#661).
#[test]
fn a_rule_call_or_an_undo_asked_about_as_a_send_needs_nothing_else() {
    let (mut s, a) = rig(vec![tag("Red category", RED)], true);
    let rule = |id: Id, actions: Vec<Action>| Rule {
        id,
        name: format!("R{id}"),
        enabled: true,
        account: a,
        conditions: vec![Condition::SubjectContains(vec!["y".into()])],
        actions,
        ..Default::default()
    };
    s.mailbox.rules = vec![rule(902, vec![Action::Flag]), rule(903, vec![Action::Categorize("Zed".into())])];
    let tag_it = json!({"name": "T", "account": a, "conditions": [{"type": "subjectContains", "value": "z"}], "actions": [{"type": "categorize", "value": "Zed"}]});
    for (command, params) in [("rules.remove", json!({"id": 902})), ("rules.add", tag_it)] {
        assert!(matches!(check(&s, command, &params, &[]), Verdict::Ask(Class::Send, _)), "{command}");
        assert_eq!(check(&s, command, &params, &[Class::Send]), Verdict::Run, "{command}");
    }
    s.run("rules.remove", &json!({"id": 903})).unwrap();
    assert_eq!(check(&s, "edit.undo", &json!({}), &[Class::Send]), Verdict::Run);
    // A change that writes to people that it puts back is said.
    if let Some(step) = s.history.last_mut() {
        step.mailbox.event_changes.push(mailcraft_model::remote::EventChange { account: a, send: true, ..Default::default() });
    }
    assert!(s.undo_sends_items(false));
    assert!(crate::agent::describe(&s, "edit.undo", &json!({})).contains("a change to a meeting"));
}

/// An undo that puts an account back as a Microsoft account, with a category of its list still to
/// go to Outlook, needs `send` (#661).
#[test]
fn an_undo_that_puts_back_an_account_and_what_it_sends_needs_send_too() {
    let (mut s, a) = rig(vec![tag("Red category", RED)], true);
    s.run("category.set", &json!({"account": a, "name": "Travel", "color": GREEN.hex()})).unwrap();
    s.run("account.edit", &json!({"id": a, "kind": "imap"})).unwrap();
    // (A reversible account edit asks nothing in the fork; what it sends is the question.)
    assert_eq!(s.undo_reverts(false), Some(Class::Send));
    assert!(!s.undo_sends_categories(false).is_empty());
    assert!(!matches!(check(&s, "edit.undo", &json!({}), &[]), Verdict::Run), "it sends a category to Outlook");
    assert_eq!(check(&s, "edit.undo", &json!({}), &[Class::Send]), Verdict::Run);
}

/// An undo or redo that puts back a Safe Sender, or an account's address a rule reads, beside a
/// rule that gives mail a category new on the list kept in step with Outlook, is asked as the call
/// itself is: a send that names the category, with the settings or the accounts too (#566, #661).
#[test]
fn undoing_or_redoing_a_change_beside_a_rule_that_gives_a_category_new_in_outlook_asks_as_a_send() {
    use crate::agent::{Access, classify};
    let (mut s, a) = rig(vec![tag("Red category", RED)], true);
    let rule = |id: Id, condition: Condition| Rule {
        id,
        name: format!("R{id}"),
        enabled: true,
        account: a,
        conditions: vec![condition],
        actions: vec![Action::Categorize("Zed".into())],
        ..Default::default()
    };
    s.mailbox.rules = vec![rule(9001, Condition::SubjectContains(vec!["report".into()]))];
    let safe = json!({"list": "safe", "entry": "zoe@example.org", "account": a});
    s.run("junk.add", &safe).unwrap();
    // Taking the sender off again lets no more mail through: asked as before, which in the fork is
    // nothing (a Safe Senders change isn't a settings question).
    assert_eq!(classify(&s, "edit.undo", &json!({})), Access::Safe);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(classify(&s, "edit.redo", &json!({})), Access::Owner(Class::Send));
    match check(&s, "edit.redo", &json!({}), &[]) {
        Verdict::Ask(Class::Send, text) => assert!(text.contains("“Zed”") && text.contains("Outlook"), "{text}"),
        other => panic!("the redo of the Safe Sender was {other:?}"),
    }
    // (In the fork the send is all it needs: no settings beside it.)
    assert_eq!(check(&s, "edit.redo", &json!({}), &[Class::Send]), Verdict::Run);
    s.mailbox.rules = vec![rule(9002, Condition::ToMe)];
    s.run("account.edit", &json!({"id": a, "email": "new@example.org"})).unwrap();
    // Asked as a send (in the fork putting an address back isn't an Accounts question, whatever is
    // allowed), the question names the category.
    for (allowed, class) in [(vec![Class::Accounts], Class::Send), (vec![], Class::Send)] {
        match check(&s, "edit.undo", &json!({}), &allowed) {
            Verdict::Ask(c, text) if c == class => {
                assert!(text.contains("may let other new mail reach the rules") && text.contains("“Zed”") && text.contains("Outlook"), "{text}")
            }
            other => panic!("the undo of the address, with {allowed:?} allowed, was {other:?}"),
        }
    }
    assert_eq!(check(&s, "edit.undo", &json!({}), &[Class::Accounts, Class::Send]), Verdict::Run);
    // The redo that puts the new address back is asked as the call is: the list of another mailbox
    // is kept on this computer alone until its server is read (`restart_category_sync`), and the
    // rule gives the mail to the new address the category there then.
    s.run("edit.undo", &json!({})).unwrap();
    for (allowed, class) in [(vec![Class::Accounts], Class::Send), (vec![], Class::Send)] {
        match check(&s, "edit.redo", &json!({}), &allowed) {
            Verdict::Ask(c, text) if c == class => {
                assert!(text.contains("may let other new mail reach the rules") && text.contains("“Zed”"), "{text}")
            }
            other => panic!("the redo of the address, with {allowed:?} allowed, was {other:?}"),
        }
    }
}
