// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Each Microsoft account's own list of categories (#633): whose list an item uses, what changing
//! one list reaches, and what a file brings.

use crate::mailbox::MAX_CATEGORIES;
use crate::{
    Account, AccountKind, Action, Calendar, Category, Condition, Contact, Event, FolderKind, GREY_CATEGORY, Id, Mailbox, Message, Origin, Rgb, Rule,
    Task,
};

const RED: Rgb = Rgb(200, 0, 0);
const WINE: Rgb = Rgb(90, 0, 30);

fn microsoft(mb: &mut Mailbox, email: &str) -> Id {
    mb.add_account(Account { email: email.into(), kind: AccountKind::Microsoft, ..Default::default() })
}

/// A mailbox with two Microsoft accounts, the first shared-list account being this computer.
fn two_accounts() -> (Mailbox, Id, Id) {
    let mut mb = Mailbox::with_local_account("", "");
    let a = microsoft(&mut mb, "a@example.org");
    let b = microsoft(&mut mb, "b@example.org");
    (mb, a, b)
}

fn tagged(name: &str, color: Rgb) -> Category {
    Category { name: name.into(), color }
}

/// A message of `account` with `categories`.
fn message_of(mb: &mut Mailbox, account: Id, categories: &[&str]) -> Id {
    let folder = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
    mb.add_message(Message { folder, categories: categories.iter().map(|c| c.to_string()).collect(), ..Default::default() }).unwrap()
}

/// One item of each kind that is kept by `account`.
fn items_of(mb: &mut Mailbox, account: Id, name: &str) -> (Id, Id, Id, Id) {
    let origin = Origin { account, id: format!("{account}"), ..Default::default() };
    let categories = vec![name.to_string()];
    let message = message_of(mb, account, &[name]);
    let contact = mb.add_contact(Contact { origin: origin.clone(), categories: categories.clone(), ..Default::default() });
    let task = mb.add_task(Task { origin: origin.clone(), categories: categories.clone(), ..Default::default() });
    let calendar = mb.alloc_id();
    mb.calendars.push(Calendar { id: calendar, origin: origin.clone(), ..Default::default() });
    let event = mb.add_event(Event { calendar, categories, ..Default::default() }).unwrap();
    (message, contact, task, event)
}

fn names(mb: &Mailbox, items: (Id, Id, Id, Id)) -> [Vec<String>; 4] {
    let (message, contact, task, event) = items;
    [
        mb.message(message).unwrap().categories.clone(),
        mb.contact(contact).unwrap().categories.clone(),
        mb.task(task).unwrap().categories.clone(),
        mb.event(event).unwrap().categories.clone(),
    ]
}

#[test]
fn an_account_with_its_own_list_has_its_own_colours_and_the_rest_share_one() {
    let (mut mb, a, b) = two_accounts();
    let here = mb.accounts[0].id;
    mb.account_categories.insert(a, vec![tagged("Red", RED)]);
    mb.account_categories.insert(b, vec![tagged("Red", WINE), tagged("Client X", RED)]);
    assert_eq!((mb.category_color_of(a, "red"), mb.category_color_of(b, "red")), (RED, WINE));
    // A's list doesn't have B's category: an item of A shows it grey, as Outlook does.
    assert_eq!(mb.category_color_of(a, "Client X"), GREY_CATEGORY);
    assert!(mb.category_of(a, "Client X").is_none() && mb.category_of(b, "Client X").is_some());
    // This computer, an account that is gone and no account at all use the shared list.
    for account in [here, 0, 9_999_999] {
        assert_eq!(mb.categories_of(account), mb.categories.as_slice());
        assert_eq!(mb.category_list_owner(account), None);
    }
    // So does a Microsoft account whose server's list wasn't read yet.
    let new = microsoft(&mut mb, "new@example.org");
    assert_eq!(mb.categories_of(new), mb.categories.as_slice());
}

#[test]
fn renaming_or_deleting_reaches_only_the_items_that_use_that_list() {
    let (mut mb, a, b) = two_accounts();
    let here = mb.accounts[0].id;
    mb.account_categories.insert(a, vec![tagged("Red", RED)]);
    mb.account_categories.insert(b, vec![tagged("Red", WINE)]);
    mb.set_category(0, "Red", RED).unwrap();
    let (of_a, of_b) = (items_of(&mut mb, a, "Red"), items_of(&mut mb, b, "Red"));
    let of_here = message_of(&mut mb, here, &["Red"]);
    let local = mb.add_contact(Contact { categories: vec!["Red".into()], ..Default::default() });

    mb.rename_category(a, "Red", "Urgent", 0).unwrap();
    assert_eq!(names(&mb, of_a), [["Urgent"], ["Urgent"], ["Urgent"], ["Urgent"]]);
    assert_eq!(names(&mb, of_b), [["Red"], ["Red"], ["Red"], ["Red"]]);
    assert_eq!((mb.category_of(a, "Urgent").map(|c| c.color), mb.category_of(b, "Red").map(|c| c.color)), (Some(RED), Some(WINE)));
    assert!(mb.category("Urgent").is_none() && mb.category("Red").is_some());

    // The shared list's reaches what uses it: this computer's, and no account with its own.
    mb.rename_category(0, "Red", "Warm", 0).unwrap();
    assert_eq!(mb.message(of_here).unwrap().categories, ["Warm"]);
    assert_eq!(mb.contact(local).unwrap().categories, ["Warm"]);
    assert_eq!(names(&mb, of_b), [["Red"], ["Red"], ["Red"], ["Red"]]);

    mb.remove_category(b, "Red", 0).unwrap();
    assert_eq!(names(&mb, of_b), [[""; 0], [""; 0], [""; 0], [""; 0]]);
    assert_eq!(names(&mb, of_a), [["Urgent"], ["Urgent"], ["Urgent"], ["Urgent"]]);
    assert!(mb.remove_category(b, "Red", 0).is_err() && mb.rename_category(b, "Nope", "X", 0).is_err());
    // A name another list has is free here.
    mb.set_category(b, "Urgent", WINE).unwrap();
    assert!(mb.rename_category(b, "Urgent", "Calm", 0).is_ok());
}

#[test]
fn a_rule_puts_its_category_on_the_list_of_an_account_with_its_own() {
    let (mut mb, a, _) = two_accounts();
    let here = mb.accounts[0].id;
    mb.set_category(0, "From a rule", RED).unwrap();
    mb.account_categories.insert(a, Vec::new());
    mb.rules.push(Rule {
        enabled: true,
        conditions: vec![Condition::SubjectContains(vec!["Weekly".into()])],
        actions: vec![Action::Categorize("From a rule".into()), Action::Categorize("Unknown".into())],
        ..Default::default()
    });
    let clock = crate::RuleClock { now: 0, zone: crate::time::Zone::fixed(0).unwrap(), due_hour: 17 };
    let m = message_of(&mut mb, a, &[]);
    mb.message_mut(m).unwrap().subject = "Weekly".into();
    mb.apply_rules(m, &clock);
    assert_eq!(mb.categories_of(a), [tagged("From a rule", RED), tagged("Unknown", GREY_CATEGORY)]);
    // One the message came with, now given by a rule, goes to its server: the rule did something.
    let (sale, rule) = (crate::keywords::keyword_of("Sale").unwrap(), mb.rules.len() as Id + 9000);
    let conditions = vec![Condition::SubjectContains(vec!["Weekly".into()])];
    mb.rules.push(Rule { id: rule, enabled: true, conditions, actions: vec![Action::Categorize("Sale".into())], ..Default::default() });
    let came = message_of(&mut mb, a, &["Sale"]);
    let m = mb.message_mut(came).unwrap();
    (m.subject, m.keywords.came_with) = ("Weekly".into(), vec![sale]);
    assert_eq!([mb.run_rule(came, rule, &clock).len(), mb.run_rule(came, rule, &clock).len()], [1, 0]);
    // Mail that uses the shared list has it take the name too, in grey (#2171).
    assert!(mb.category("Unknown").is_none());
    let m = message_of(&mut mb, here, &[]);
    mb.message_mut(m).unwrap().subject = "Weekly".into();
    mb.apply_rules(m, &clock);
    assert_eq!(mb.category("Unknown"), Some(&tagged("Unknown", GREY_CATEGORY)));
}

#[test]
fn a_removed_account_takes_its_list_and_a_file_is_tidied() {
    let (mut mb, a, b) = two_accounts();
    let shared = mb.add_account(Account { email: "team@example.org".into(), shared_of: Some(a), ..Default::default() });
    for account in [a, b] {
        mb.account_categories.insert(account, vec![tagged("Red", RED)]);
        mb.server_categories.insert(account, vec!["Red".into()]);
    }
    mb.remove_account(b).unwrap();
    assert!(mb.account_categories.keys().eq([&a]) && mb.server_categories.keys().eq([&a]));

    // From a file: an account that isn't there and a shared mailbox have no list; lists are capped
    // and their names clean.
    mb.account_categories.insert(9_999_999, vec![tagged("Stray", RED)]);
    mb.server_categories.insert(shared, vec!["Stray".into()]);
    mb.account_categories.insert(a, (0..MAX_CATEGORIES + 50).map(|i| tagged(&format!("c{i}\n"), RED)).collect());
    mb.server_categories.insert(a, vec!["n".into(); MAX_CATEGORIES + 50]);
    assert!(!mb.repair().is_empty());
    assert!(mb.account_categories.keys().eq([&a]) && mb.server_categories.keys().eq([&a]));
    assert_eq!((mb.account_categories[&a].len(), mb.server_categories[&a].len()), (MAX_CATEGORIES, MAX_CATEGORIES));
    assert_eq!(mb.account_categories[&a][0].name, "c0");
}

#[test]
fn a_file_keeps_the_lists_and_one_from_before_opens() {
    let (mut mb, a, _) = two_accounts();
    mb.account_categories.insert(a, vec![tagged("Red", RED)]);
    mb.server_categories.insert(a, vec!["Red".into()]);
    let text = serde_json::to_string(&mb).unwrap();
    let back: Mailbox = serde_json::from_str(&text).unwrap();
    assert_eq!((back.account_categories, back.server_categories), (mb.account_categories.clone(), mb.server_categories.clone()));

    // The old mailbox-wide list of Outlook's names is read again from each server.
    let mut value = serde_json::to_value(&mb).unwrap();
    let file = value.as_object_mut().unwrap();
    file.remove("accountCategories");
    file.remove("serverCategories");
    file.insert("outlookCategories".to_string(), serde_json::json!(["Red"]));
    let old: Mailbox = serde_json::from_value(value).unwrap();
    assert!(old.account_categories.is_empty() && old.server_categories.is_empty());
    assert_eq!(old.categories_of(a), old.categories.as_slice());
    // An empty mailbox writes neither.
    let text = serde_json::to_string(&Mailbox::default()).unwrap();
    assert!(!text.contains("accountCategories") && !text.contains("serverCategories"));
}

/// A rule of account A that categorizes new mail and moves it into a folder of account B, in
/// either order: the category goes on B's list, the list of the account the message is in now,
/// and not on A's.
#[test]
fn a_rule_moving_mail_into_another_account_puts_its_category_on_that_accounts_list() {
    for move_first in [true, false] {
        let (mut mb, a, b) = two_accounts();
        mb.account_categories.insert(a, Vec::new());
        mb.account_categories.insert(b, Vec::new());
        let into = mb.add_folder(b, None, "Kept for B").unwrap();
        let (moving, categorizing) = (Action::MoveTo(into), Action::Categorize("Zeta".into()));
        let actions = if move_first { vec![moving, categorizing] } else { vec![categorizing, moving] };
        let conditions = vec![Condition::SubjectContains(vec!["Weekly".into()])];
        mb.rules.push(Rule { enabled: true, account: a, conditions, actions, ..Default::default() });
        let clock = crate::RuleClock { now: 0, zone: crate::time::Zone::fixed(0).unwrap(), due_hour: 17 };
        let m = message_of(&mut mb, a, &[]);
        mb.message_mut(m).unwrap().subject = "Weekly".into();
        mb.apply_rules(m, &clock);
        let moved = mb.messages.values().find(|x| x.subject == "Weekly").unwrap();
        assert_eq!((moved.account, moved.categories.as_slice()), (b, ["Zeta".to_string()].as_slice()));
        let on = |acc: Id| mb.categories_of(acc).iter().any(|c| c.name == "Zeta");
        assert_eq!((on(a), on(b)), (false, true), "move first: {move_first}");
    }
}

/// A rule for every account, which a mailbox from before rules were each for one account may hold,
/// follows a rename on the list IMAP accounts and this computer share, and not one on a Microsoft
/// account's own list; a rule for that Microsoft account follows its list (#566).
#[test]
fn a_rename_follows_into_the_rules_for_the_mail_that_uses_that_list() {
    let (mut mb, a, _) = two_accounts();
    mb.account_categories.insert(a, vec![tagged("Red", RED)]);
    mb.categories = vec![tagged("Red", RED)];
    let rule = |account: Id| Rule {
        enabled: true,
        account,
        conditions: vec![Condition::SubjectContains(vec!["Weekly".into()])],
        actions: vec![Action::Categorize("Red".into())],
        ..Default::default()
    };
    mb.rules = vec![rule(0), rule(a)];
    let named = |mb: &Mailbox| mb.rules.iter().map(|r| r.actions.clone()).collect::<Vec<_>>();
    mb.rename_category(a, "Red", "Urgent", 0).unwrap();
    assert_eq!(named(&mb), [vec![Action::Categorize("Red".into())], vec![Action::Categorize("Urgent".into())]]);
    let shared = mb.accounts.iter().find(|x| mb.category_list_owner(x.id).is_none()).map(|x| x.id).unwrap();
    mb.rename_category(shared, "Red", "Crimson", 0).unwrap();
    assert_eq!(named(&mb), [vec![Action::Categorize("Crimson".into())], vec![Action::Categorize("Urgent".into())]]);
}
