// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A category a rule puts on mail goes on the list that mail uses (#2171): the one IMAP accounts
//! and this computer share, or an account's own, in the account the mail ends up in.

use crate::*;

const RED: Rgb = Rgb(200, 0, 0);

fn clock() -> RuleClock {
    RuleClock { now: 0, zone: crate::time::Zone::UTC, due_hour: 17 }
}

fn tagged(name: &str, color: Rgb) -> Category {
    Category { name: name.into(), color }
}

/// This computer's account, which uses the shared list, empty here, and a Microsoft account with
/// an empty list of its own.
fn mailbox() -> (Mailbox, Id, Id) {
    let mut mb = Mailbox::with_local_account("", "");
    let here = mb.accounts[0].id;
    let own = mb.add_account(Account { email: "a@example.org".into(), kind: AccountKind::Microsoft, ..Default::default() });
    mb.categories.clear();
    mb.account_categories.insert(own, Vec::new());
    (mb, here, own)
}

/// A rule for `account`'s mail "Weekly", after those there are.
fn rule(mb: &mut Mailbox, account: Id, actions: Vec<Action>) -> Id {
    let id = mb.alloc_id();
    let conditions = vec![Condition::SubjectContains(vec!["Weekly".into()])];
    mb.rules.push(Rule { id, enabled: true, account, conditions, actions, ..Default::default() });
    id
}

fn weekly(mb: &mut Mailbox, account: Id, categories: &[&str]) -> Id {
    let folder = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let categories = categories.iter().map(|c| c.to_string()).collect();
    mb.add_message(Message { folder, subject: "Weekly".into(), categories, ..Default::default() }).unwrap()
}

fn categorize(name: &str) -> Action {
    Action::Categorize(name.into())
}

#[test]
fn a_new_name_joins_the_shared_list_in_grey_once() {
    let (mut mb, here, own) = mailbox();
    rule(&mut mb, here, vec![categorize("Rule Made")]);
    for _ in 0..2 {
        let m = weekly(&mut mb, here, &[]);
        mb.apply_rules(m, &clock());
        assert_eq!(mb.message(m).unwrap().categories, ["Rule Made"]);
    }
    assert_eq!(mb.categories, [tagged("Rule Made", GREY_CATEGORY)]);
    assert!(mb.categories_of(own).is_empty(), "another account's own list is left alone");
}

/// Moved or copied into another account by the same rule or by one after it, the mail's category
/// is on that account's list too; put on by the rule that takes it there, in that list's spelling.
#[test]
fn mail_taken_into_another_account_has_its_category_listed_there() {
    for copied in [false, true] {
        for by_a_later_rule in [false, true] {
            let (mut mb, here, own) = mailbox();
            mb.account_categories.insert(own, vec![tagged("ZETA", RED)]);
            let into = mb.add_folder(own, None, "Kept").unwrap();
            let take = if copied { Action::CopyTo(into) } else { Action::MoveTo(into) };
            let put_on = vec![categorize("Zeta"), categorize("Eta")];
            if by_a_later_rule {
                rule(&mut mb, here, put_on);
                rule(&mut mb, here, vec![take]);
            } else {
                rule(&mut mb, here, [put_on, vec![take]].concat());
            }
            let m = weekly(&mut mb, here, &["The sender's"]);
            mb.apply_rules(m, &clock());
            let case = format!("copied: {copied}, by a later rule: {by_a_later_rule}");
            assert_eq!(mb.categories_of(own), [tagged("ZETA", RED), tagged("Eta", GREY_CATEGORY)], "{case}");
            let there = mb.messages_in(into).next().unwrap();
            let spelled = if by_a_later_rule { "Zeta" } else { "ZETA" };
            assert_eq!(there.categories, ["The sender's", spelled, "Eta"], "{case}");
            let listed_here = copied || by_a_later_rule;
            assert_eq!(mb.categories.len(), if listed_here { 2 } else { 0 }, "{case}");
            if copied {
                assert_eq!(mb.message(m).unwrap().categories, ["The sender's", "Zeta", "Eta"], "{case}");
            }
        }
    }
}
