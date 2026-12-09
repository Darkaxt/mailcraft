// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Each Microsoft account's own list of categories (#633): what a read of a server's list does to
//! it, and the commands that name a list.

use mailcraft_model::remote::CategoriesDownload;
use mailcraft_model::{AccountKind, Category, FolderKind, GREY_CATEGORY, Id, Mailbox, Message, Rgb};
use serde_json::json;

use crate::Session;

const NOW: i64 = 1_800_000_000;
const RED: Rgb = Rgb(200, 0, 0);
const WINE: Rgb = Rgb(90, 0, 30);

/// Two Microsoft accounts and a shared list with nothing on it, so that a list holds what a test
/// puts there; what comes across from the shared list has tests of its own.
fn rig() -> (Session, Id, Id) {
    let (mut s, a) = one_account();
    let b = add(&mut s, "b@example.org");
    s.mailbox.categories.clear();
    (s, a, b)
}

fn add(s: &mut Session, email: &str) -> Id {
    s.run("account.add", &json!({"email": email, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap()
}

fn one_account() -> (Session, Id) {
    let mut s = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
    let a = add(&mut s, "a@example.org");
    (s, a)
}

fn tag(name: &str, color: Rgb) -> Category {
    Category { name: name.into(), color }
}

/// A read of `account`'s server's list, whose sign-in covers changing it (#661): its list here
/// may be changed. (Read-only lists have tests of their own.)
fn read(s: &mut Session, account: Id, categories: Vec<Category>) -> serde_json::Value {
    let email = s.mailbox.account(account).unwrap().email.clone();
    let owner = s.mailbox.junk_owner(account);
    s.mailbox.category_writes.insert(owner);
    super::remote::apply_categories(s, &CategoriesDownload { account, email, categories, complete: true }).unwrap()
}

fn message_of(s: &mut Session, account: Id, categories: &[&str]) -> Id {
    let folder = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let categories = categories.iter().map(|c| c.to_string()).collect();
    s.mailbox.add_message(Message { folder, categories, ..Default::default() }).unwrap()
}

fn names(s: &Session, account: Id) -> Vec<&str> {
    s.mailbox.categories_of(account).iter().map(|c| c.name.as_str()).collect()
}

#[test]
fn each_server_fills_its_own_accounts_list_and_the_shared_list_stays() {
    let (mut s, a, b) = rig();
    let shared = s.mailbox.categories.clone();
    read(&mut s, a, vec![tag("Red", RED), tag("Client X", RED)]);
    read(&mut s, b, vec![tag("Red", WINE)]);
    assert_eq!(names(&s, a), ["Red", "Client X"]);
    assert_eq!(names(&s, b), ["Red"]);
    assert_eq!((s.mailbox.category_color_of(a, "Red"), s.mailbox.category_color_of(b, "Red")), (RED, WINE));
    assert_eq!(s.mailbox.categories, shared, "the servers' lists don't reach the shared one");
    assert_eq!(s.mailbox.server_categories[&a], ["Red", "Client X"]);
    assert_eq!(s.mailbox.server_categories[&b], ["Red"]);
    // Nothing new: nothing changes.
    assert_eq!(read(&mut s, a, vec![tag("Red", RED), tag("Client X", RED)])["changed"], 0);
}

#[test]
fn a_first_read_keeps_what_the_accounts_items_carry() {
    let (mut s, a, _) = rig();
    s.mailbox.set_category(0, "Mine", WINE).unwrap();
    let m = message_of(&mut s, a, &["Mine", "blue category"]);
    read(&mut s, a, vec![tag("Blue category", RED)]);
    assert_eq!(names(&s, a), ["Mine", "Blue category"], "the server's spelling, and what only the items had");
    assert_eq!(s.mailbox.category_color_of(a, "Mine"), WINE);
    assert_eq!(s.mailbox.message(m).unwrap().categories, ["Mine", "Blue category"]);
}

#[test]
fn a_name_its_server_stopped_listing_leaves_the_list_and_what_was_made_here_stays() {
    let (mut s, a, b) = rig();
    read(&mut s, a, vec![tag("Red", RED), tag("Old", WINE)]);
    read(&mut s, b, vec![tag("Old", WINE)]);
    let m = message_of(&mut s, a, &["Old"]);
    s.run("category.set", &json!({"account": a, "name": "Made here", "color": "#2E8B57"})).unwrap();
    read(&mut s, a, vec![tag("Red", RED)]);
    assert_eq!(names(&s, a), ["Red", "Made here"]);
    // Its items keep the name, in grey; the other account's list has its own.
    assert_eq!(s.mailbox.message(m).unwrap().categories, ["Old"]);
    assert_eq!(s.mailbox.category_color_of(a, "Old"), GREY_CATEGORY);
    assert_eq!(s.mailbox.category_color_of(b, "Old"), WINE);
}

#[test]
fn the_servers_spelling_reaches_only_its_accounts_items() {
    let (mut s, a, b) = rig();
    read(&mut s, a, vec![tag("Client", RED)]);
    read(&mut s, b, vec![tag("Client", RED)]);
    let (of_a, of_b) = (message_of(&mut s, a, &["Client"]), message_of(&mut s, b, &["Client"]));
    read(&mut s, a, vec![tag("CLIENT", RED)]);
    assert_eq!(names(&s, a), ["CLIENT"]);
    assert_eq!(s.mailbox.message(of_a).unwrap().categories, ["CLIENT"]);
    assert_eq!(s.mailbox.message(of_b).unwrap().categories, ["Client"]);
}

#[test]
fn another_kind_of_account_adds_to_the_shared_list() {
    let (mut s, a, _) = rig();
    s.mailbox.accounts.iter_mut().find(|x| x.id == a).unwrap().kind = AccountKind::Imap;
    read(&mut s, a, vec![tag("From elsewhere", RED)]);
    assert!(s.mailbox.category("From elsewhere").is_some());
    assert!(s.mailbox.account_categories.is_empty() && s.mailbox.server_categories.is_empty());
}
