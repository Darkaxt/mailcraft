// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Rules dialog laid out as Outlook's list of rules (#566): a search by name, a rule opened
//! to show what it does, its menu, and the New rule page in the lists' place.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

use super::*;
use crate::people_view::testing::key;
use crate::{MailApp, Services};

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;

/// A window with rules `names`, each marking mail with "x" in its subject read, and the Rules
/// dialog open.
fn window(names: &[&str]) -> Harness<'static, MailApp> {
    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("", ""), NOW, 0), Services::default());
    app.autosave = false;
    for name in names {
        let rule = json!({"name": name, "conditions": [{"type": "subjectContains", "value": "x"}], "actions": [{"type": "markRead"}]});
        app.execute("rules.add", rule).unwrap();
    }
    app.execute("ui.dialog", json!({"name": "rules"})).unwrap();
    let mut h = Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(1280.0, 800.0)).build_ui_state(
        |ui, app: &mut MailApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(6);
    h
}

fn names(h: &Harness<'_, MailApp>) -> Vec<String> {
    h.state().session.mailbox.rules.iter().map(|r| r.name.clone()).collect()
}

/// Opens "Rules for". (The fork: the button for the message list's rows is a choice too, which has
/// a name and no value.)
fn open_rules_for(h: &mut Harness<'_, MailApp>) {
    h.get_all_by_role(egui::accesskit::Role::ComboBox).find(|c| c.accesskit_node().value().is_some()).unwrap().click();
    h.run_steps(3);
}

/// Delete Rule asks first, over the lists, as Outlook does: Cancel and Escape leave the rule and
/// the window as they were, and Delete deletes it (#786).
#[test]
fn delete_rule_asks_first() {
    let mut h = window(&["Alpha", "Beta"]);
    let ask = |h: &mut Harness<'_, MailApp>| {
        h.get_by_label("More for the rule Alpha").click();
        h.run_steps(3);
        h.get_by_label("Delete Rule").click();
        h.run_steps(3);
    };
    let asked = |h: &Harness<'_, MailApp>| h.query_by_label("The rule \"Alpha\" will be deleted.").is_some();
    let rules_open = |h: &Harness<'_, MailApp>| h.state().dialog.as_ref().map(crate::dialogs::Dialog::name) == Some("rules");
    ask(&mut h);
    assert!(asked(&h) && rules_open(&h));
    assert_eq!(names(&h), ["Alpha", "Beta"]);
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(!asked(&h) && rules_open(&h));
    assert_eq!(names(&h), ["Alpha", "Beta"]);
    // Escape answers the question alone: the window stays.
    ask(&mut h);
    assert!(asked(&h));
    key(&mut h, egui::Key::Escape);
    h.run_steps(3);
    assert!(!asked(&h) && rules_open(&h));
    assert_eq!(names(&h), ["Alpha", "Beta"]);
    ask(&mut h);
    h.get_by_label("Delete").click();
    h.run_steps(3);
    assert!(!asked(&h) && rules_open(&h));
    assert_eq!(names(&h), ["Beta"]);
}

/// A rule deleted elsewhere while its question is up (an agent, the server's answer): the
/// question goes, and its Delete can't reach another rule (#786).
#[test]
fn a_rule_gone_under_its_question_closes_it() {
    let mut h = window(&["Alpha", "Beta"]);
    h.get_by_label("More for the rule Alpha").click();
    h.run_steps(3);
    h.get_by_label("Delete Rule").click();
    h.run_steps(3);
    assert!(h.query_by_label("The rule \"Alpha\" will be deleted.").is_some());
    let alpha = h.state().session.mailbox.rules.iter().find(|r| r.name == "Alpha").unwrap().id;
    h.state_mut().execute("rules.remove", json!({"id": alpha})).unwrap();
    h.run_steps(3);
    assert!(h.query_by_label("The rule \"Alpha\" will be deleted.").is_none() && h.query_by_label("Delete").is_none());
    assert_eq!(names(&h), ["Beta"]);
    assert_eq!(h.state().dialog.as_ref().map(crate::dialogs::Dialog::name), Some("rules"));
}

/// A rule's menu left open while the list changes under it (as a server's answer reorders it)
/// stays with its rule: Delete Rule deletes the rule whose menu was opened, not the one now in
/// its row (#786).
#[test]
fn a_rules_menu_stays_with_its_rule_when_the_list_changes_under_it() {
    let mut h = window(&["Alpha", "Beta", "Gamma"]);
    h.get_by_label("More for the rule Beta").click();
    h.run_steps(3);
    assert!(h.query_by_label("Delete Rule").is_some());
    let gamma = h.state().session.mailbox.rules.iter().find(|r| r.name == "Gamma").unwrap().id;
    h.state_mut().execute("rules.move", json!({"id": gamma, "direction": "up"})).unwrap();
    h.run_steps(3);
    assert_eq!(names(&h), ["Alpha", "Gamma", "Beta"]);
    h.get_by_label("Delete Rule").click();
    h.run_steps(3);
    assert!(h.query_by_label("The rule \"Beta\" will be deleted.").is_some());
    h.get_by_label("Delete").click();
    h.run_steps(3);
    assert_eq!(names(&h), ["Alpha", "Gamma"]);
}

/// The rules for every account, from before a rule was for one account, are listed apart, under
/// All accounts in "Rules for", and not in an account's list (#566). There they are switched on
/// or off, moved and deleted; a new rule isn't made there. Once there are none, All accounts goes.
#[test]
fn rules_for_every_account_are_listed_apart_under_all_accounts() {
    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("", ""), NOW, 0), Services::default());
    app.autosave = false;
    let rule = json!({"name": "Mine", "conditions": [{"type": "subjectContains", "value": "x"}], "actions": [{"type": "markRead"}]});
    app.execute("rules.add", rule).unwrap();
    let id = app.session.mailbox.alloc_id();
    let every = |id: Id, name: &str| Rule {
        id,
        name: name.into(),
        enabled: true,
        conditions: vec![mailcraft_model::Condition::HasAttachment],
        actions: vec![Action::MarkRead],
        ..Default::default()
    };
    app.session.mailbox.rules.push(every(id, "Old"));
    let second = app.session.mailbox.alloc_id();
    app.session.mailbox.rules.push(every(second, "Older"));
    app.execute("ui.dialog", json!({"name": "rules"})).unwrap();
    let mut h = Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(1280.0, 800.0)).build_ui_state(
        |ui, app: &mut MailApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(6);
    // The account's list: its own rule, and a word on when those of All accounts run.
    assert!(h.query_by_label("Mine").is_some());
    assert!(h.query_by_label("Old").is_none() && h.query_by_label("Older").is_none());
    assert!(h.query_by_label_contains("those of All accounts first, then these").is_some());
    open_rules_for(&mut h);
    h.get_by_label("All accounts").click();
    h.run_steps(4);
    assert!(h.query_by_label("Mine").is_none());
    assert!(h.query_by_label("Old").is_some() && h.query_by_label("Older").is_some());
    assert!(h.query_by_label_contains("They run on the mail of every account: after a server's rules, before an account's own").is_some());
    // New Rule makes nothing here.
    h.get_by_label("New Rule").click();
    h.run_steps(3);
    assert!(h.query_by_label("Add Rule").is_none());
    // Older goes up past Old, among them alone.
    let ups = h.get_all_by_label_contains(" up: it runs earlier").collect::<Vec<_>>().len();
    assert_eq!(ups, 2);
    h.get_by_label("Move the rule Older up: it runs earlier").click();
    h.run_steps(3);
    let order: Vec<String> = h.state().session.mailbox.rules.iter().filter(|r| r.account == 0).map(|r| r.name.clone()).collect();
    assert_eq!(order, ["Older", "Old"]);
    // None left: All accounts goes, and the account's rules are shown.
    h.state_mut().execute("rules.remove", json!({"id": id})).unwrap();
    h.state_mut().execute("rules.remove", json!({"id": second})).unwrap();
    h.run_steps(4);
    assert!(h.query_by_label("Mine").is_some());
    assert!(h.query_by_label("All accounts").is_none());
}

/// A rule that went to be made on its server, with no answer yet, can't be changed before the
/// server says whether it made it (`rules.edit` refuses it): Edit Rule is greyed for it, and the
/// window named open on it opens no page. Once the answer is in, it is edited as any other.
/// (The fork: the lists are worked out once per change to the mailbox, which is told of each, as
/// `mark_sent` and the server's answer do.)
#[test]
fn edit_rule_waits_for_the_servers_answer_to_a_new_rule() {
    let mut h = window(&["Alpha"]);
    let alpha = h.state().session.mailbox.rules.first().unwrap().id;
    h.state_mut().session.mailbox.rules.first_mut().unwrap().unanswered = true;
    h.state_mut().session.mailbox_changed();
    h.run_steps(3);
    h.get_by_label("More for the rule Alpha").click();
    h.run_steps(3);
    let edit_greyed = |h: &Harness<'_, MailApp>| h.get_by_label("Edit Rule").accesskit_node().is_disabled();
    assert!(edit_greyed(&h));
    assert!(!RulesForm::new(&h.state().session, &json!({"edit": alpha})).is_editing());
    // The answer comes while the menu is open.
    h.state_mut().session.mailbox.rules.first_mut().unwrap().unanswered = false;
    h.state_mut().session.mailbox_changed();
    h.run_steps(3);
    assert!(!edit_greyed(&h));
    assert!(RulesForm::new(&h.state().session, &json!({"edit": alpha})).is_editing());
}

/// Two accounts, A's Inbox in view and B chosen in "Rules for": Run Rules Now runs B's rules over
/// B's Inbox, as Outlook runs the rules of the mailbox chosen, and its tip says whose Inbox; so
/// does a rule's Run Rule Now. With a folder of B's in view, they run over that folder (#786).
#[test]
fn run_rules_now_runs_the_chosen_accounts_rules_over_that_accounts_mail() {
    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("", "a@example.org"), NOW, 0), Services::default());
    app.autosave = false;
    let a = app.session.mailbox.accounts[0].id;
    let b = app.session.mailbox.add_account(mailcraft_model::Account { name: "Work".into(), email: "b@example.org".into(), ..Default::default() });
    for (account, name) in [(a, "Mine"), (b, "Theirs")] {
        let rule =
            json!({"name": name, "account": account, "conditions": [{"type": "subjectContains", "value": "x"}], "actions": [{"type": "markRead"}]});
        app.execute("rules.add", rule).unwrap();
    }
    let mb = &mut app.session.mailbox;
    let folder = |mb: &Mailbox, account, kind| mb.folder_of_kind(account, kind).unwrap();
    let (a_inbox, b_inbox, b_archive) = (folder(mb, a, FolderKind::Inbox), folder(mb, b, FolderKind::Inbox), folder(mb, b, FolderKind::Archive));
    let mut mail = |folder| mb.add_message(mailcraft_model::Message { folder, subject: "x".into(), ..Default::default() }).unwrap();
    let (in_a, in_b, archived) = (mail(a_inbox), mail(b_inbox), mail(b_archive));
    app.session.view.folder = a_inbox;
    app.execute("ui.dialog", json!({"name": "rules"})).unwrap();
    let mut h = Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(1280.0, 800.0)).build_ui_state(
        |ui, app: &mut MailApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(6);
    let read = |h: &Harness<'_, MailApp>, id: Id| h.state().session.mailbox.message(id).unwrap().read;
    assert!(h.query_by_label("Mine").is_some());
    open_rules_for(&mut h);
    h.get_by_label("b@example.org").click();
    h.run_steps(4);
    assert!(h.query_by_label("Theirs").is_some() && h.query_by_label("Mine").is_none());
    // Its tip names the Inbox and whose it is.
    h.get_by_label("Run Rules Now").hover();
    h.run_steps(40);
    assert!(h.query_by_label_contains("over Inbox - b@example.org").is_some(), "the tip names B's Inbox");
    h.get_by_label("Run Rules Now").click();
    h.run_steps(3);
    assert!(read(&h, in_b), "B's rules ran over B's Inbox");
    assert!(!read(&h, in_a) && !read(&h, archived), "and over nothing else");
    // A rule's own Run Rule Now: the same Inbox.
    h.state_mut().session.mailbox.message_mut(in_b).unwrap().read = false;
    h.get_by_label("More for the rule Theirs").click();
    h.run_steps(3);
    h.get_by_label("Run Rule Now").hover();
    h.run_steps(40);
    assert!(h.query_by_label_contains("Run this rule over Inbox - b@example.org").is_some(), "the rule's tip names B's Inbox");
    h.get_by_label("Run Rule Now").click();
    h.run_steps(3);
    assert!(read(&h, in_b) && !read(&h, in_a) && !read(&h, archived));
    // A folder of B's in view: over that folder.
    h.state_mut().session.view.folder = b_archive;
    h.run_steps(3);
    h.get_by_label("Run Rules Now").click();
    h.run_steps(3);
    assert!(read(&h, archived) && !read(&h, in_a));
}
