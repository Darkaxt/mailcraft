// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Rules kept on a Microsoft account's server, in the window (#566): the server's rules read when
//! they are due, a rule that waits sent only with the owner's permission, which is asked for once
//! and by itself, and what the host brings taken in. Hosts are fakes; every address is invented.

use std::collections::VecDeque;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use mailcraft_engine::Session;
use mailcraft_model::remote_rules::{RemoteRule, RuleOpKind, RuleOutcome, RuleResult, RulesDownload, RulesUploaded};
use mailcraft_model::sync::Tokens;
use mailcraft_model::{Action, Condition, Id};
use serde_json::json;

use crate::rule_sync::{Permission, RulesJob, RulesResult};
use crate::{MailApp, Services, SignInRequest};

const OWNER: &str = "noor@example.org";
const NOW: i64 = 1_791_993_600;

type Jobs = Arc<Mutex<Vec<(Id, usize)>>>;
type Answers = Arc<Mutex<VecDeque<RulesResult>>>;
type SignIns = Arc<Mutex<Vec<(Id, bool)>>>;

fn tokens(access: &str, refresh: &str) -> Tokens {
    Tokens { access: access.into(), refresh: refresh.into(), expires_at: mailcraft_time::now() + 3_600, ..Default::default() }
}

fn window() -> (MailApp, Id, Answers, Jobs, SignIns) {
    let mut app = MailApp::new(Session::at(mailcraft_model::Mailbox::with_local_account("", ""), NOW, 0), Services::default());
    app.autosave = false;
    let owner = app.execute("account.add", json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    app.tokens.insert(owner, tokens("own-access", "ref-1"));
    let (answers, jobs, sign_ins): (Answers, Jobs, SignIns) = Default::default();
    let (to_answer, log) = (answers.clone(), jobs.clone());
    app.services.graph_rules = Some(Box::new(move |job: RulesJob| {
        log.lock().unwrap().push((job.account.id, job.upload.ops.len()));
        let (tx, rx) = mpsc::channel();
        tx.send(to_answer.lock().unwrap().pop_front().unwrap_or_default()).unwrap();
        rx
    }));
    let log = sign_ins.clone();
    app.services.sign_in = Some(Box::new(move |req: SignInRequest| {
        log.lock().unwrap().push((req.account, req.sync));
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(tokens("rules-access", "ref-2"))).unwrap();
        rx
    }));
    (app, owner, answers, jobs, sign_ins)
}

fn add_rule(app: &mut MailApp, owner: Id) -> Id {
    let made = app
        .execute(
            "rules.add",
            json!({"name": "Receipts", "account": owner, "conditions": [{"type": "subjectContains", "value": "receipt"}], "actions": [{"type": "markRead"}]}),
        )
        .unwrap();
    assert_eq!(made["keep"], "server");
    made["id"].as_u64().unwrap()
}

fn permission_request(app: &mut MailApp, account: Id) -> serde_json::Value {
    use crate::control::{ControlRequest, Outcome, handle};
    let request = ControlRequest::new("engine.execute", json!({"command": "ui.requestRulesPermission", "params": {"account": account}}))
        .0
        .from_agent(Vec::new());
    let Outcome::Done(answer) = handle(app, &egui::Context::default(), &request) else {
        panic!("requesting Microsoft's page must not wait for an invisible app question")
    };
    answer
}

#[test]
fn headless_rules_permission_is_reported_without_a_modal_or_automatic_browser() {
    let (mut app, owner, answers, _, sign_ins) = window();
    add_rule(&mut app, owner);
    app.start_headless();
    answers.lock().unwrap().push_back(RulesResult { account: owner, consent_needed: true, ..Default::default() });
    assert!(app.rules_tick_at(0.0));
    app.poll_rules();
    assert!(!app.rules_tick_at(6_000.0));
    assert!(app.dialog.is_none());
    assert!(sign_ins.lock().unwrap().is_empty());
    assert_eq!(app.session.driver.rules.perm.get(&owner), Some(&Permission::Needed));
    let status = app.lifecycle_status();
    assert_eq!(status["canClose"], true);
    assert_eq!(status["interactionRequired"], false);
    assert_eq!(status["permissionsNeeded"][0]["account"], owner);
    assert_eq!(status["permissionsNeeded"][0]["scope"], "MailboxSettings.ReadWrite");
    assert_eq!(status["permissionsNeeded"][0]["requestCommand"], "ui.requestRulesPermission");
}

#[test]
fn headless_rules_permission_request_only_starts_one_rules_authorization() {
    let (mut app, owner, _, _, sign_ins) = window();
    let rule = add_rule(&mut app, owner);
    app.start_headless();
    app.session.driver.rules.perm.insert(owner, Permission::Needed);
    let before = app.session.mailbox.rules.clone();
    let answer = permission_request(&mut app, owner);
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["result"]["pending"], "signIn");
    assert_eq!(*sign_ins.lock().unwrap(), [(owner, true)]);
    assert_eq!(app.session.driver.rules.perm.get(&owner), Some(&Permission::Asking));
    assert_eq!(app.tokens[&owner].refresh, "ref-1");
    assert_eq!(serde_json::to_value(&app.session.mailbox.rules).unwrap(), serde_json::to_value(&before).unwrap());
    assert!(app.dialog.is_none() && app.asking.is_empty());
    assert_eq!(permission_request(&mut app, owner)["ok"], true);
    assert_eq!(sign_ins.lock().unwrap().len(), 1, "never duplicate a pending provider request");
    // Only the actual provider callback can let the next server job try again.
    app.poll_sign_in();
    assert_eq!(app.session.driver.rules.perm.get(&owner), None);
    assert_eq!(app.tokens[&owner].refresh, "ref-2");
    assert!(app.session.mailbox.rules.iter().find(|r| r.id == rule).unwrap().waiting());
}

#[test]
fn headless_rules_permission_request_preserves_other_work_and_offline_state() {
    let (mut app, owner, _, _, sign_ins) = window();
    app.start_headless();
    app.session.driver.rules.perm.insert(owner, Permission::Needed);
    assert_eq!(permission_request(&mut app, 999_999)["ok"], false);
    let google = app.execute("account.add", json!({"email": "lee@example.org", "kind": "imap"})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(permission_request(&mut app, google)["ok"], false);
    assert!(app.rules_tick_at(0.0));
    assert_eq!(permission_request(&mut app, owner)["ok"], false, "preserve an in-flight native rules job");
    app.poll_rules();
    app.execute("sync.offline", json!({"value": true})).unwrap();
    assert_eq!(permission_request(&mut app, owner)["ok"], false);
    app.execute("sync.offline", json!({"value": false})).unwrap();
    let _ = app.ask_sync(owner);
    assert_eq!(permission_request(&mut app, owner)["ok"], false);
    assert!(app.dialog.is_some(), "never dismiss an existing dialog implicitly");
    app.dialog = None;
    let oauth = app.session.mailbox.account(owner).unwrap().oauth.clone().unwrap();
    app.begin_sign_in(owner, oauth, OWNER, String::new(), false, true).unwrap();
    assert_eq!(permission_request(&mut app, owner)["ok"], false);
    assert_eq!(*sign_ins.lock().unwrap(), [(owner, false)]);
}

#[test]
fn headless_rules_authorization_can_be_cancelled_without_consuming_a_late_answer() {
    use crate::control::{ControlRequest, Outcome, handle};
    let (mut app, owner, _, _, sign_ins) = window();
    add_rule(&mut app, owner);
    app.start_headless();
    app.session.driver.rules.perm.insert(owner, Permission::Needed);
    let before = app.session.mailbox.rules.clone();
    assert_eq!(permission_request(&mut app, owner)["ok"], true);
    let cancel = app.signing_in.as_ref().unwrap().cancel.clone();
    // The fake provider's successful answer is already queued. Explicit cancel
    // must discard it rather than save its tokens or authorize pending writes.
    let request = ControlRequest::new("engine.execute", json!({"command": "ui.cancelSignIn", "params": {}})).0.from_agent(Vec::new());
    let Outcome::Done(answer) = handle(&mut app, &egui::Context::default(), &request) else {
        panic!("headless cancellation must finish without an owner question")
    };
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["result"]["cancelled"], owner);
    assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
    assert!(!app.signing_in());
    app.poll_sign_in();
    assert_eq!(app.tokens[&owner].refresh, "ref-1");
    assert_eq!(app.session.driver.rules.perm.get(&owner), Some(&Permission::Needed));
    assert_eq!(app.lifecycle_status()["canClose"], true);
    assert_eq!(app.lifecycle_status()["permissionsNeeded"][0]["state"], "needed");
    assert_eq!(serde_json::to_value(&app.session.mailbox.rules).unwrap(), serde_json::to_value(&before).unwrap());
    assert!(app.dialog.is_none() && app.asking.is_empty());
    // A new explicit request is possible, but cancellation starts none itself.
    assert_eq!(sign_ins.lock().unwrap().len(), 1);
    assert_eq!(permission_request(&mut app, owner)["ok"], true);
    assert_eq!(sign_ins.lock().unwrap().len(), 2);
    app.poll_sign_in();
    assert_eq!(app.tokens[&owner].refresh, "ref-2");
}

#[test]
fn headless_rules_permission_refusal_preserves_tokens_and_pending_rules() {
    let (mut app, owner, _, _, _) = window();
    let rule = add_rule(&mut app, owner);
    app.start_headless();
    app.services.sign_in = Some(Box::new(|_| {
        let (tx, rx) = mpsc::channel();
        tx.send(Err("synthetic provider refusal".into())).unwrap();
        rx
    }));
    app.session.driver.rules.perm.insert(owner, Permission::Needed);
    assert_eq!(permission_request(&mut app, owner)["ok"], true);
    app.poll_sign_in();
    app.rules_tick_at(0.0);
    app.poll_rules();
    assert!(matches!(app.session.driver.rules.perm.get(&owner), Some(Permission::Refused(_))));
    assert_eq!(app.tokens[&owner].refresh, "ref-1");
    assert!(app.session.mailbox.rules.iter().find(|r| r.id == rule).unwrap().waiting());
    assert!(app.dialog.is_none());
    assert_eq!(app.lifecycle_status()["canClose"], true);
}

#[test]
fn headless_rules_permission_rejects_another_identity_without_saving_its_tokens() {
    let (mut app, owner, _, _, _) = window();
    add_rule(&mut app, owner);
    app.start_headless();
    app.services.sign_in = Some(Box::new(|_| {
        let (tx, rx) = mpsc::channel();
        let mut other = tokens("other-access", "other-refresh");
        other.email = "somebody-else@example.org".into();
        tx.send(Ok(other)).unwrap();
        rx
    }));
    app.session.driver.rules.perm.insert(owner, Permission::Needed);
    assert_eq!(permission_request(&mut app, owner)["ok"], true);
    app.poll_sign_in();
    assert_eq!(app.session.driver.rules.perm.get(&owner), Some(&Permission::Needed));
    assert_eq!(app.tokens[&owner].refresh, "ref-1");
    assert!(app.dialog.is_none());
    assert_eq!(app.lifecycle_status()["canClose"], true);
}

#[test]
fn the_servers_rules_are_read_when_due_and_shown() {
    let (mut app, owner, answers, jobs, _) = window();
    let made_there = RemoteRule {
        id: "S1".into(),
        name: "From the shop".into(),
        sequence: 1,
        enabled: true,
        conditions: vec![Condition::FromContains(vec!["shop@example.org".into()])],
        actions: vec![Action::MarkRead],
        ..Default::default()
    };
    let download = RulesDownload { account: owner, email: OWNER.into(), complete: true, rules: vec![made_there] };
    answers.lock().unwrap().push_back(RulesResult { account: owner, download: Some(download), ..Default::default() });
    assert!(app.rules_tick_at(0.0));
    // Nothing waits: the job only reads.
    assert_eq!(*jobs.lock().unwrap(), [(owner, 0)]);
    app.poll_rules();
    let rule = app.session.mailbox.rules.iter().find(|r| r.name == "From the shop").unwrap();
    assert!(rule.on_server() && rule.account == owner);
    assert_eq!(crate::forms::rules::mark(&app, rule, owner), "On the server");
    let (line, again) = app.rules_line(owner).unwrap();
    assert!(!again && line == "Rules: the server's are shown", "{line}");
    // Not again before it is due.
    assert!(!app.rules_tick_at(60_000.0));
    assert!(app.rules_tick_at(6.0 * 60_000.0));
}

#[test]
fn a_rule_waits_here_until_the_owner_allows_changing_the_rules_on_the_server() {
    let (mut app, owner, answers, jobs, sign_ins) = window();
    let rule = add_rule(&mut app, owner);
    // The first look sends it, with a token that may change the rules: there is none.
    answers.lock().unwrap().push_back(RulesResult { account: owner, consent_needed: true, ..Default::default() });
    // (The first look is due at once, and takes what waits with it.)
    assert!(app.rules_tick_at(0.0));
    assert_eq!(*jobs.lock().unwrap(), [(owner, 1)]);
    app.poll_rules();
    assert_eq!(app.session.driver.rules.perm.get(&owner), Some(&Permission::Needed));
    // It runs here meanwhile, and says why it is not on the server.
    let r = app.session.mailbox.rules.iter().find(|r| r.id == rule).unwrap().clone();
    assert!(r.waiting() && !r.on_server());
    let mark = crate::forms::rules::mark(&app, &r, owner);
    assert!(mark.contains("Only on this computer for now") && mark.contains("permission"), "{mark}");
    // The window asks first; no page yet.
    assert!(!app.rules_tick_at(6_000.0));
    let Some(crate::dialogs::Dialog::Confirm { command, params, ask }) = &app.dialog else { panic!("the owner is asked first") };
    assert_eq!((command.as_str(), params["account"].as_u64()), ("ui.allowSync", Some(owner)));
    assert!(ask.text.contains(OWNER) && ask.text.contains("stay on this computer"), "{}", ask.text);
    assert_eq!(ask.cancel.as_deref(), Some("Not Now"));
    assert!(sign_ins.lock().unwrap().is_empty());
    // Not now: the server's rules are still read, as due, and nothing is sent.
    app.dialog = None;
    assert!(!app.rules_tick_at(7_000.0));
    assert_eq!(app.session.driver.rules.perm.get(&owner), Some(&Permission::Declined));
    let (line, again) = app.rules_line(owner).unwrap();
    assert!(again && line.contains("not allowed on the server yet"), "{line}");
    assert!(!app.rules_tick_at(60_000.0), "what waits for a permission makes no job");
    assert!(app.rules_tick_at(6.0 * 60_000.0));
    app.poll_rules();
    assert_eq!(jobs.lock().unwrap().last(), Some(&(owner, 0)));
    // Ask again (File › Info): the question, then Microsoft's page for all of it.
    app.ask_sync_again(owner);
    assert!(app.run("ui.allowRules", json!({"account": owner})).is_err());
    assert!(app.run("ui.allowRules", json!({"account": 9_999, "confirmed": true})).is_err());
    app.dialog = None;
    assert_eq!(app.run("ui.allowRules", json!({"account": owner, "confirmed": true})).unwrap()["account"], owner);
    assert_eq!(*sign_ins.lock().unwrap(), [(owner, true)]);
    app.poll_sign_in();
    assert_eq!(app.session.driver.rules.perm.get(&owner), None);
    // Allowed: the next look sends it.
    assert!(app.rules_tick_at(7.0 * 60_000.0));
    assert_eq!(jobs.lock().unwrap().last(), Some(&(owner, 1)));
}

#[test]
fn a_server_that_refuses_changes_is_said_and_the_rules_stay_here() {
    let (mut app, owner, answers, _, _) = window();
    add_rule(&mut app, owner);
    answers.lock().unwrap().push_back(RulesResult { account: owner, denied: true, ..Default::default() });
    assert!(app.rules_tick_at(0.0));
    app.poll_rules();
    assert!(matches!(app.session.driver.rules.perm.get(&owner), Some(Permission::Refused(_))));
    let (line, again) = app.rules_line(owner).unwrap();
    assert!(again && line.contains("not allowed on the server"), "{line}");
    // Rules of an account whose server keeps none have no line.
    let local = app.execute("account.add", json!({"email": "me@example.org", "kind": "local"})).unwrap()["id"].as_u64().unwrap();
    assert!(app.rules_line(local).is_none());
}

/// A held Space or Enter on a rule's Delete button deletes that rule alone: its repeats don't
/// reach the button that takes its place, the next rule's.
#[test]
fn a_held_key_deletes_one_rule() {
    for held in [egui::Key::Space, egui::Key::Enter] {
        let mut app = MailApp::new(Session::at(mailcraft_model::Mailbox::with_local_account("", ""), NOW, 0), Services::default());
        app.autosave = false;
        for name in ["One", "Two", "Three"] {
            let rule = json!({"name": name, "conditions": [{"type": "subjectContains", "value": "x"}], "actions": [{"type": "markRead"}]});
            app.execute("rules.add", rule).unwrap();
        }
        app.execute("ui.dialog", json!({"name": "rules"})).unwrap();
        let mut h = egui_kittest::Harness::builder()
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .with_size(egui::vec2(1280.0, 800.0))
            .build_ui_state(
                |ui, app: &mut MailApp| {
                    let ctx = ui.ctx().clone();
                    app.logic(&ctx);
                    app.ui(ui);
                },
                app,
            );
        h.run_steps(6);
        // Focus the actual action; adding editor controls must not turn this
        // regression check into a dependency on an old tab count.
        use egui_kittest::kittest::Queryable as _;
        h.query_all_by_label("Delete this rule").next().unwrap().focus();
        h.run_steps(2);
        let key = |pressed, repeat| egui::Event::Key { key: held, physical_key: None, pressed, repeat, modifiers: egui::Modifiers::NONE };
        h.event(key(true, false));
        h.step();
        for _ in 0..6 {
            h.event(key(true, true));
            h.step();
        }
        h.event(key(false, false));
        h.run_steps(3);
        let names: Vec<&str> = h.state().session.mailbox.rules.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Two", "Three"], "{held:?}");
    }
}

/// A held Space or Enter on a rule's Down button moves that rule alone, one place.
#[test]
fn a_held_key_moves_one_rule_one_place() {
    for held in [egui::Key::Space, egui::Key::Enter] {
        let mut app = MailApp::new(Session::at(mailcraft_model::Mailbox::with_local_account("", ""), NOW, 0), Services::default());
        app.autosave = false;
        for name in ["One", "Two", "Three"] {
            let rule = json!({"name": name, "conditions": [{"type": "subjectContains", "value": "x"}], "actions": [{"type": "markRead"}]});
            app.execute("rules.add", rule).unwrap();
        }
        app.execute("ui.dialog", json!({"name": "rules"})).unwrap();
        let mut h = egui_kittest::Harness::builder()
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .with_size(egui::vec2(1280.0, 800.0))
            .build_ui_state(
                |ui, app: &mut MailApp| {
                    let ctx = ui.ctx().clone();
                    app.logic(&ctx);
                    app.ui(ui);
                },
                app,
            );
        h.run_steps(6);
        // The first rule's Down button. (In the fork each row has more controls, an editor's
        // among them, so it is focused by its name, not by a count of Tabs.)
        use egui_kittest::kittest::Queryable as _;
        let down =
            h.query_all_by_label_contains("Move this rule down").next().or_else(|| h.query_all_by_label_contains("Move after").next()).unwrap();
        down.focus();
        h.run_steps(2);
        let key = |pressed, repeat| egui::Event::Key { key: held, physical_key: None, pressed, repeat, modifiers: egui::Modifiers::NONE };
        h.event(key(true, false));
        h.step();
        for _ in 0..6 {
            h.event(key(true, true));
            h.step();
        }
        h.event(key(false, false));
        h.run_steps(3);
        let names: Vec<&str> = h.state().session.mailbox.rules.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Two", "One", "Three"], "{held:?}");
    }
}

fn read_whole(owner: Id, rules: Vec<RemoteRule>) -> RulesResult {
    RulesResult { account: owner, download: Some(RulesDownload { account: owner, email: OWNER.into(), complete: true, rules }), ..Default::default() }
}

#[test]
fn a_rule_whose_answer_was_lost_is_not_made_twice() {
    let (mut app, owner, answers, jobs, _) = window();
    let rule = add_rule(&mut app, owner);
    // The first job ends without a word: the rule may be on the server now.
    let log = jobs.clone();
    let to_answer = answers.clone();
    let lost = Arc::new(Mutex::new(true));
    app.services.graph_rules = Some(Box::new(move |job: RulesJob| {
        log.lock().unwrap().push((job.account.id, job.upload.ops.len()));
        let (tx, rx) = mpsc::channel();
        if !std::mem::replace(&mut *lost.lock().unwrap(), false) {
            tx.send(to_answer.lock().unwrap().pop_front().unwrap_or_default()).unwrap();
        }
        rx
    }));
    assert!(app.rules_tick_at(0.0));
    app.poll_rules();
    assert!(app.session.mailbox.rules.iter().any(|r| r.id == rule && r.unanswered));
    // Not sent again: the next job only reads, and the server's rules, read whole, haven't it.
    answers.lock().unwrap().push_back(read_whole(owner, Vec::new()));
    assert!(app.rules_tick_at(6.0 * 60_000.0));
    assert_eq!(*jobs.lock().unwrap(), [(owner, 1), (owner, 0)]);
    app.poll_rules();
    assert!(app.session.mailbox.rules.iter().any(|r| r.id == rule && !r.unanswered && r.waiting()));
    // Then it goes again.
    assert!(app.rules_tick_at(13.0 * 60_000.0));
    assert_eq!(jobs.lock().unwrap().last(), Some(&(owner, 1)));
}

#[test]
fn a_job_stopped_part_way_sends_what_it_did_not_reach_with_the_next() {
    let (mut app, owner, answers, jobs, _) = window();
    let first = add_rule(&mut app, owner);
    let second = app
        .execute(
            "rules.add",
            json!({"name": "Invoices", "account": owner, "conditions": [{"type": "subjectContains", "value": "invoice"}], "actions": [{"type": "markRead"}]}),
        )
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    // The first went and no answer came; then the sign-in was refused, before the second.
    let lost = RuleOutcome { kind: RuleOpKind::Create, rule: first, result: RuleResult::Failed, error: "timed out".into(), ..Default::default() };
    let uploaded = RulesUploaded { account: owner, email: OWNER.into(), outcomes: vec![lost], token_refused: true };
    answers.lock().unwrap().push_back(RulesResult { account: owner, uploaded: Some(uploaded), ..Default::default() });
    assert!(app.rules_tick_at(0.0));
    assert_eq!(*jobs.lock().unwrap(), [(owner, 2)]);
    app.poll_rules();
    let unanswered = |app: &MailApp, id: Id| app.session.mailbox.rules.iter().any(|r| r.id == id && r.unanswered);
    assert!(unanswered(&app, first), "the server may have the first");
    assert!(!unanswered(&app, second), "the second never went");
}
