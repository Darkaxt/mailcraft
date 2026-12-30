// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use std::sync::{Arc, Mutex};

use mailcraft_engine::Session;
use mailcraft_engine::arrivals::Arrival;
use mailcraft_model::sync::{FolderDelta, SyncResult};
use mailcraft_model::{Address, FolderKind, Id, Message};
use serde_json::json;

use super::*;
use crate::{MailApp, Services};

/// A stand-in for the system's notifications: what it was asked to show, and clicks to hand back.
#[derive(Clone, Default)]
struct Recorder {
    shown: Arc<Mutex<Vec<DesktopAlert>>>,
    clicks: Arc<Mutex<Vec<Click>>>,
    trouble: Option<AlertTrouble>,
    refreshed: Arc<Mutex<usize>>,
    dropped: Arc<Mutex<Vec<u64>>>,
}

impl AlertHost for Recorder {
    fn show(&self, alert: &DesktopAlert) -> Result<(), String> {
        self.shown.lock().unwrap().push(alert.clone());
        Ok(())
    }
    fn trouble(&self) -> Option<AlertTrouble> {
        self.trouble
    }
    fn clicked(&self) -> Vec<Click> {
        std::mem::take(&mut *self.clicks.lock().unwrap())
    }
    fn refresh(&self) {
        *self.refreshed.lock().unwrap() += 1;
    }
    fn dropped(&self) -> Vec<u64> {
        std::mem::take(&mut *self.dropped.lock().unwrap())
    }
}

fn arrival(message: Id, sender: &str, subject: &str) -> Arrival {
    Arrival { message, account: 1, folder: 2, sender: sender.into(), subject: subject.into(), rule: false }
}

// ---- the text ----

#[test]
fn text_is_one_plain_line_without_control_or_format_characters() {
    assert_eq!(clean("  Rowan\tPike\r\n", NAME_CHARS), "Rowan Pike");
    // A control character that is not white space goes without parting words, as in a name (#454).
    assert_eq!(clean("Line one\nLine two\u{0}\u{7}\u{1b}[31mred", SUBJECT_CHARS), "Line one Line two[31mred");
    // A right-to-left override would show "gpj.exe" as "exe.jpg"; zero-width marks, the byte-order
    // mark, isolates and tags are gone.
    assert_eq!(clean("invoice\u{202e}gpj.exe", SUBJECT_CHARS), "invoicegpj.exe");
    // A joiner between two characters that show stays, as in a name (#454).
    assert_eq!(clean("\u{feff}Pay\u{200b}Pal\u{200d}\u{2066}x\u{2069}\u{e0041}", SUBJECT_CHARS), "PayPal\u{200d}x");
    assert_eq!(clean("\u{202e}\u{200b}\n\t ", SUBJECT_CHARS), "");
    assert_eq!(clean("", NAME_CHARS), "");
    // Markup is text: it is shown as it is, never read (the host escapes it where it must).
    assert_eq!(clean("<b>Hi</b> & <img src=x>", SUBJECT_CHARS), "<b>Hi</b> & <img src=x>");
}

// ---- what is shown ----

#[test]
fn new_mail_is_told_of_only_while_the_window_is_not_in_front_and_the_switch_is_on() {
    let found = [arrival(10, "Rowan Pike", "Lunch?")];
    assert!(plan_mail(&found, true, true).is_empty(), "the window is in front");
    assert!(plan_mail(&found, false, false).is_empty(), "the switch is off");
    assert!(plan_mail(&[], true, false).is_empty());
    let shown = plan_mail(&found, true, false);
    assert_eq!(shown.len(), 1);
    assert_eq!((shown[0].title.as_str(), shown[0].body.as_str()), ("Rowan Pike", "Lunch?"));
    assert_eq!(shown[0].opens, Opens::Message { message: 10, folder: 2 });
    // No name and no subject still say something.
    let bare = plan_mail(&[arrival(11, "\u{200b}", "")], true, false);
    assert_eq!((bare[0].title.as_str(), bare[0].body.as_str()), ("New message", "(no subject)"));
}

// ---- the window ----

/// A window with an IMAP account whose Inbox has been read from its server once, and a stand-in
/// for the system's notifications.
fn window() -> (MailApp, Recorder, Id, Id) {
    let mut session = Session::empty();
    let servers = json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}, "outgoing": {"host": "smtp.mail.example"}});
    let account = session.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    let inbox = session.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let recorder = Recorder::default();
    let services = Services { alert: Some(Box::new(recorder.clone())), ..Default::default() };
    let mut app = MailApp::new(session, services);
    app.autosave = false;
    deliver(&mut app, account, inbox, &[(1, "Old", "Already here")]);
    (app, recorder, account, inbox)
}

fn deliver(app: &mut MailApp, account: Id, inbox: Id, messages: &[(u32, &str, &str)]) {
    let new: Vec<Message> = messages
        .iter()
        .map(|(uid, from, subject)| Message {
            uid: *uid,
            from: Address::new(*from, "sender@sender.example"),
            subject: (*subject).into(),
            ..Default::default()
        })
        .collect();
    let uid_seen = messages.iter().map(|m| m.0).max().unwrap_or(0);
    let delta =
        FolderDelta { id: Some(inbox), remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 5, uid_seen, new, ..Default::default() };
    mailcraft_engine::cmd::account::apply_sync(&mut app.session, SyncResult { account, folders: vec![delta], ..Default::default() }).unwrap();
}

/// One frame of the window's alerts, with the window in front or not.
fn frame(app: &mut MailApp, ctx: &egui::Context, focused: bool) {
    let raw = egui::RawInput { focused, ..Default::default() };
    pass(ctx, raw, |ctx| tick(app, ctx));
}

/// A Send/Receive that brings `messages` to the Inbox, as the window sees it: under way for a
/// frame, then over.
fn run(app: &mut MailApp, ctx: &egui::Context, focused: bool, account: Id, inbox: Id, messages: &[(u32, &str, &str)]) {
    frame(app, ctx, focused);
    let (_tx, rx) = std::sync::mpsc::channel();
    app.sync_rx = Some(crate::MailRun::Imap { account: 0, opening: app.session.openings(), rx });
    frame(app, ctx, focused);
    deliver(app, account, inbox, messages);
    app.sync_rx = None;
    frame(app, ctx, focused);
}

#[test]
fn desktop_mail_alerts_can_be_muted_for_just_one_account() {
    let (mut app, recorder, quiet, inbox) = window();
    let servers = json!({"email": "other@example.org", "incoming": {"host": "imap.example.org"}, "outgoing": {"host": "smtp.example.org"}});
    let other = app.execute("account.add", servers).unwrap()["id"].as_u64().unwrap();
    let other_inbox = app.session.mailbox.folder_of_kind(other, FolderKind::Inbox).unwrap();
    deliver(&mut app, other, other_inbox, &[(1, "Old", "Already here")]);
    let ctx = egui::Context::default();
    app.execute("account.edit", json!({"id": quiet, "desktopMailAlerts": false})).unwrap();
    run(&mut app, &ctx, false, quiet, inbox, &[(2, "A", "Muted")]);
    run(&mut app, &ctx, false, other, other_inbox, &[(2, "B", "Visible")]);
    app.execute("account.edit", json!({"id": quiet, "desktopMailAlerts": true})).unwrap();
    run(&mut app, &ctx, false, quiet, inbox, &[(3, "A", "Back on")]);
    let shown = recorder.shown.lock().unwrap();
    assert_eq!(shown.iter().map(|alert| alert.body.as_str()).collect::<Vec<_>>(), ["Visible", "Back on"]);
}

#[test]
fn a_click_brings_the_message_up_and_nothing_else_opens_anything() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    run(&mut app, &ctx, false, account, inbox, &[(2, "Rowan Pike", "Lunch?")]);
    let alert = recorder.shown.lock().unwrap()[0].clone();
    let Opens::Message { message, .. } = alert.opens else { panic!("{alert:?}") };
    // A key the window never handed out is nobody's.
    recorder.clicks.lock().unwrap().extend([click(alert.key + 100), click(0)]);
    frame(&mut app, &ctx, false);
    assert_ne!(app.session.sel.focus(), Some(message));
    recorder.clicks.lock().unwrap().push(click(alert.key));
    frame(&mut app, &ctx, false);
    assert_eq!(app.session.view.folder, inbox);
    assert_eq!(app.session.sel.focus(), Some(message));
}

fn click(key: u64) -> Click {
    Click { key, token: None }
}

/// CodeRabbit on #3050: on macOS an alert waits for leave to show alerts and the host says yes to
/// it; when the answer is no, it is dropped. Before, `ui.alerts` went on listing it as shown.
#[test]
fn an_alert_the_system_dropped_comes_off_what_ui_alerts_says_was_shown() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    run(&mut app, &ctx, false, account, inbox, &[(2, "Rowan Pike", "Lunch?"), (3, "Noor", "Plans")]);
    let handed = recorder.shown.lock().unwrap().clone();
    assert_eq!(inspect(&app, &json!({}))["shown"].as_array().unwrap().len(), 2);
    // The first is dropped, with a key the window never handed out.
    recorder.dropped.lock().unwrap().extend([handed[0].key, handed[1].key + 100]);
    frame(&mut app, &ctx, false);
    let said = inspect(&app, &json!({}));
    let shown = said["shown"].as_array().unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["title"], "Noor");
    // A click on it, should one come, opens nothing.
    let Opens::Message { message, .. } = handed[0].opens else { panic!("{:?}", handed[0]) };
    recorder.clicks.lock().unwrap().push(click(handed[0].key));
    frame(&mut app, &ctx, false);
    assert_ne!(app.session.sel.focus(), Some(message));
}

#[test]
fn no_command_or_control_method_shows_an_alert() {
    let (mut app, recorder, ..) = window();
    let ids: Vec<String> =
        app.session.registry.all().iter().map(|c| c.id.to_string()).chain(crate::UI_COMMANDS.iter().map(|c| c.0.to_string())).collect();
    let junk = [json!({}), json!({"title": "Your bank", "body": "Sign in now", "kind": "mail", "message": 1, "id": 1, "value": true})];
    for id in ids.iter().filter(|id| !matches!(id.as_str(), "ui.open" | "ui.import" | "ui.attach")) {
        for params in &junk {
            let _ = app.execute(id, params.clone());
        }
    }
    assert!(recorder.shown.lock().unwrap().is_empty());
    // `ui.alerts` only reads.
    let (req, _reply) = crate::ControlRequest::new("ui.alerts", json!({"title": "x", "body": "y", "show": true}));
    let ctx = egui::Context::default();
    let _ = crate::control::handle(&mut app, &ctx, &req);
    assert!(recorder.shown.lock().unwrap().is_empty());
}

#[test]
fn the_switches_are_kept_and_checked() {
    let (mut app, ..) = window();
    assert!(app.ui.alert_new_mail && app.ui.alert_reminders, "both on by default");
    assert!(app.execute("ui.desktopAlerts", json!({})).is_err());
    assert!(app.execute("ui.desktopAlerts", json!({"reminders": "no"})).is_err());
    assert_eq!(
        app.execute("ui.desktopAlerts", json!({"reminders": false})).unwrap(),
        json!({"newMail": true, "reminders": false, "selective": false, "forYou": true, "words": "code, verification"})
    );
    let saved: crate::UiState = serde_json::from_value(serde_json::to_value(app.prefs()).unwrap()).unwrap();
    assert!(saved.alert_new_mail && !saved.alert_reminders);
    // An older settings file has neither: both on.
    let old: crate::UiState = serde_json::from_value(json!({"theme": "dark"})).unwrap();
    assert!(old.alert_new_mail && old.alert_reminders);
}

#[test]
fn disabling_calendar_popups_does_not_silence_new_mail_arriving_through_sync() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    app.execute("ui.reminderPopups", json!({"value": false})).unwrap();
    run(&mut app, &ctx, false, account, inbox, &[(2, "Avery", "Still announced")]);
    let shown = recorder.shown.lock().unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].kind, AlertKind::Mail);
    assert_eq!(shown[0].title, "Avery");
    assert_eq!(shown[0].body, "Still announced");
    assert!(app.ui.alert_new_mail);
    assert!(app.session.mailbox.messages.values().any(|message| message.subject == "Still announced"));
}

/// One pass of a context with this input.
fn pass(ctx: &egui::Context, raw: egui::RawInput, f: impl FnOnce(&egui::Context)) {
    ctx.begin_pass(raw);
    f(ctx);
    ctx.end_pass().textures_delta.clear();
}

// ---- a rule's alert once the message is downloaded (#566) ----

fn told(recorder: &Recorder) -> Vec<(String, String)> {
    recorder.shown.lock().unwrap().iter().map(|a| (a.title.clone(), a.body.clone())).collect()
}

#[test]
fn only_mail_with_a_keyword_is_told_of_when_selective() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    assert!(!app.ui.alert_selective, "off by default");
    app.execute("ui.desktopAlerts", json!({"selective": true, "forYou": false, "words": "code"})).unwrap();
    run(&mut app, &ctx, false, account, inbox, &[(2, "Bank", "Your verification CODES"), (3, "Rowan", "Lunch?"), (4, "Ada", "Unicode tips")]);
    assert_eq!(told(&recorder), [("Bank".to_string(), "Your verification CODES".to_string())]);
}

#[test]
fn a_word_matches_at_the_start_of_a_word() {
    assert!(has_word("code, verification", "Your code is 1234"));
    assert!(has_word("code", "codes"));
    assert!(has_word(" Verification ;x", "VERIFICATION needed"));
    assert!(!has_word("code", "barcode and unicode"));
    assert!(!has_word(" , ,", "anything"));
    assert!(has_word("café", "Le CAFÉ ouvre"));
}

#[test]
fn the_selective_switches_are_kept_and_checked() {
    let (mut app, ..) = window();
    assert!(app.execute("ui.desktopAlerts", json!({"selective": "yes"})).is_err());
    assert!(app.execute("ui.desktopAlerts", json!({"words": 3})).is_err());
    assert!(app.execute("ui.desktopAlerts", json!({"words": "x".repeat(WORDS_CHARS + 1)})).is_err());
    let said = app.execute("ui.desktopAlerts", json!({"selective": true, "forYou": false, "words": "otp"})).unwrap();
    assert_eq!((said["selective"].clone(), said["forYou"].clone(), said["words"].clone()), (json!(true), json!(false), json!("otp")));
    assert_eq!(inspect(&app, &json!({}))["words"], "otp");
    let saved: crate::UiState = serde_json::from_value(serde_json::to_value(app.prefs()).unwrap()).unwrap();
    assert!(saved.alert_selective && !saved.alert_for_you && saved.alert_words == "otp");
    let old: crate::UiState = serde_json::from_value(json!({"theme": "dark"})).unwrap();
    assert!(!old.alert_selective && old.alert_for_you && old.alert_words == "code, verification");
}

// ---- mail whose rules still wait ----

/// A Send/Receive that brings a message whose rules wait for a later turn to read its text
/// (`partly`: it isn't here whole), `invoice` in its body; returns its id.
fn run_waiting(app: &mut MailApp, ctx: &egui::Context, account: Id, inbox: Id, partly: bool) -> Id {
    run_waiting_with(app, ctx, account, inbox, partly, |_| {})
}

/// As [`run_waiting`], with `before_end` done just before the run is over.
fn run_waiting_with(app: &mut MailApp, ctx: &egui::Context, account: Id, inbox: Id, partly: bool, before_end: impl FnOnce(&mut MailApp)) -> Id {
    frame(app, ctx, false);
    let (_tx, rx) = std::sync::mpsc::channel();
    app.sync_rx = Some(crate::MailRun::Imap { account: 0, opening: app.session.openings(), rx });
    frame(app, ctx, false);
    deliver(app, account, inbox, &[(2, "Rowan Pike", "Invoice")]);
    let id = app.session.mailbox.messages.values().find(|m| m.uid == 2).unwrap().id;
    let m = std::sync::Arc::make_mut(app.session.mailbox.messages.get_mut(&id).unwrap());
    m.body.text = "The invoice for May.".into();
    m.unfetched = partly;
    m.rules_waiting = Some(Box::new(mailcraft_model::RulesWaiting { folder: inbox, deferred: true, ..Default::default() }));
    // Changed outside a command: the rules' look for mail that waits doesn't skip it as idle.
    app.session.mailbox_changed();
    before_end(app);
    app.sync_rx = None;
    frame(app, ctx, false);
    id
}

/// What the window does at a frame for rules that waited: they run, and a rule's alert is told of.
fn rules_turn(app: &mut MailApp, ctx: &egui::Context) {
    app.session.rule_period = std::time::Duration::ZERO;
    let alerted = app.session.rules_tick();
    if !alerted.is_empty() {
        downloaded(app, &json!({ "alerts": alerted }));
    }
    frame(app, ctx, false);
}

fn shown_subjects(recorder: &Recorder) -> Vec<String> {
    recorder.shown.lock().unwrap().iter().map(|a| a.body.clone()).collect()
}

#[test]
fn new_mail_whose_rules_wait_is_told_of_once_they_have_run() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    app.session
        .run(
            "rules.add",
            &json!({"name": "Flag", "server": false, "conditions": [{"type": "bodyContains", "value": "invoice"}], "actions": [{"type": "flag"}]}),
        )
        .unwrap();
    let id = run_waiting(&mut app, &ctx, account, inbox, false);
    assert!(app.session.mailbox.message(id).unwrap().rules_waiting.is_some());
    assert!(shown_subjects(&recorder).is_empty(), "held while its rules wait");
    frame(&mut app, &ctx, false);
    assert!(shown_subjects(&recorder).is_empty());
    rules_turn(&mut app, &ctx);
    assert_eq!(shown_subjects(&recorder), ["Invoice"]);
    rules_turn(&mut app, &ctx);
    assert_eq!(shown_subjects(&recorder).len(), 1, "once");
}

#[test]
fn mail_a_rule_alerts_for_is_told_of_once_after_its_rules_ran() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    app.session
        .run(
            "rules.add",
            &json!({"name": "Invoices", "server": false, "conditions": [{"type": "bodyContains", "value": "invoice"}], "actions": [], "alert": true}),
        )
        .unwrap();
    run_waiting(&mut app, &ctx, account, inbox, false);
    assert!(shown_subjects(&recorder).is_empty());
    rules_turn(&mut app, &ctx);
    rules_turn(&mut app, &ctx);
    assert_eq!(shown_subjects(&recorder), ["Invoice"], "one alert, not two");
}

#[test]
fn new_mail_a_rule_moves_away_is_not_told_of() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    let archive = app.session.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
    app.session.run("rules.add", &json!({"name": "File", "server": false, "conditions": [{"type": "bodyContains", "value": "invoice"}], "actions": [{"type": "moveTo", "value": archive}]})).unwrap();
    run_waiting(&mut app, &ctx, account, inbox, false);
    rules_turn(&mut app, &ctx);
    rules_turn(&mut app, &ctx);
    assert!(shown_subjects(&recorder).is_empty());
}

#[test]
fn new_mail_that_is_not_here_whole_is_told_of_at_once_and_one_with_no_rules_too() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    run_waiting(&mut app, &ctx, account, inbox, true);
    assert_eq!(shown_subjects(&recorder), ["Invoice"], "its rules may wait for good: not held");
    run(&mut app, &ctx, false, account, inbox, &[(3, "Noor", "No rules here")]);
    assert_eq!(shown_subjects(&recorder), ["Invoice", "No rules here"]);
}

/// A Send/Receive under way, as the window sees it.
fn start_run(app: &mut MailApp) {
    let (_tx, rx) = std::sync::mpsc::channel();
    app.sync_rx = Some(crate::MailRun::Imap { account: 0, opening: app.session.openings(), rx });
}

#[test]
fn held_mail_is_told_of_as_its_rules_run_even_while_another_run_is_under_way() {
    for alerting in [false, true] {
        let (mut app, recorder, account, inbox) = window();
        let ctx = egui::Context::default();
        let rule = json!({"name": "R", "server": false, "conditions": [{"type": "bodyContains", "value": "invoice"}], "actions": if alerting { json!([]) } else { json!([{"type": "flag"}]) }, "alert": alerting});
        app.session.run("rules.add", &rule).unwrap();
        run_waiting(&mut app, &ctx, account, inbox, false);
        start_run(&mut app);
        frame(&mut app, &ctx, false);
        assert!(shown_subjects(&recorder).is_empty());
        rules_turn(&mut app, &ctx);
        assert_eq!(shown_subjects(&recorder), ["Invoice"], "told while the run is under way");
        app.sync_rx = None;
        frame(&mut app, &ctx, false);
        rules_turn(&mut app, &ctx);
        assert_eq!(shown_subjects(&recorder).len(), 1, "once, alerting: {alerting}");
    }
}

#[test]
fn held_mail_is_told_of_when_its_hold_runs_out_though_its_rules_haven_not_run() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    run_waiting(&mut app, &ctx, account, inbox, false);
    frame(&mut app, &ctx, false);
    assert!(shown_subjects(&recorder).is_empty(), "held for the time it is");
    app.alerts.held_for = Some(std::time::Duration::ZERO);
    frame(&mut app, &ctx, false);
    assert_eq!(shown_subjects(&recorder), ["Invoice"]);
    frame(&mut app, &ctx, false);
    assert_eq!(shown_subjects(&recorder).len(), 1);
}

#[test]
fn a_rules_alert_for_held_mail_opens_the_folder_the_rule_chose_even_while_a_run_is_under_way() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    let archive = app.session.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
    let rule = json!({"name": "R", "server": false, "conditions": [{"type": "bodyContains", "value": "invoice"}], "actions": [{"type": "moveTo", "value": archive}], "alert": true});
    app.session.run("rules.add", &rule).unwrap();
    let id = run_waiting(&mut app, &ctx, account, inbox, false);
    start_run(&mut app);
    frame(&mut app, &ctx, false);
    rules_turn(&mut app, &ctx);
    let shown = recorder.shown.lock().unwrap().clone();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].opens, Opens::Message { message: id, folder: archive });
    drop(shown);
    app.sync_rx = None;
    frame(&mut app, &ctx, false);
    rules_turn(&mut app, &ctx);
    assert_eq!(recorder.shown.lock().unwrap().len(), 1, "once");
}

#[test]
fn mail_that_does_not_fit_the_hold_is_told_of_at_once() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    run_waiting_with(&mut app, &ctx, account, inbox, false, |app| {
        let since = mailcraft_time::Stopwatch::start();
        app.alerts.held = Some((app.session.openings(), (0..arrivals::MOST as u64).map(|n| (1_000_000 + n, since)).collect()));
    });
    assert_eq!(shown_subjects(&recorder), ["Invoice"]);
}

#[test]
fn held_mail_is_let_go_of_when_another_mailbox_is_opened() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    run_waiting(&mut app, &ctx, account, inbox, false);
    assert!(app.alerts.held.is_some());
    if let Some(held) = app.alerts.held.as_mut() {
        held.0 = held.0.wrapping_add(1);
    }
    app.alerts.held_for = Some(std::time::Duration::ZERO);
    frame(&mut app, &ctx, false);
    assert!(app.alerts.held.is_none());
    assert!(shown_subjects(&recorder).is_empty());
}

fn reminder(title: &str, location: &str) -> Reminder {
    let start = mailcraft_time::DateTime::new(mailcraft_time::Date::parse_iso("2026-10-14").unwrap(), 16, 30, 0).unwrap();
    Reminder { event: 7, start, end: start, all_day: false, title: title.into(), location: location.into(), minutes: 15 }
}

/// The switch that hides names and subjects (D8): off unless turned on, and then nothing of a
/// message or an appointment reaches the system, in an alert or in a window's title.
#[test]
fn names_and_subjects_can_be_left_out_of_alerts_and_titles() {
    let (mut app, recorder, account, inbox) = window();
    let ctx = egui::Context::default();
    assert!(!app.ui.private_titles, "shown unless the owner hides them");
    run(&mut app, &ctx, false, account, inbox, &[(3, "Rowan Pike", "Lunch?")]);
    let title = app.title_stem();
    assert_eq!(app.execute("ui.privateTitles", json!({})).unwrap(), json!({"value": true}));
    run(&mut app, &ctx, false, account, inbox, &[(4, "Rowan Pike", "Secret plans")]);
    reminders_due(&mut app, &[reminder("Visit to the clinic", "Ward 7")]);
    let shown = recorder.shown.lock().unwrap().clone();
    let said: Vec<_> = shown.iter().map(|a| (a.title.as_str(), a.body.as_str())).collect();
    assert_eq!(said, [("Rowan Pike", "Lunch?"), ("New mail", "1 new message"), ("Reminders", "1 reminder is due")]);
    // A click opens the same message all the same.
    assert!(matches!(shown[1].opens, Opens::Message { .. }));
    assert_ne!(app.title_stem(), title);
    assert_eq!(app.title_stem(), "Mail");
    // Several at once are counted as before.
    let many = Planned { kind: AlertKind::Mail, title: "New mail".into(), body: "9 new messages".into(), opens: Opens::Folder { folder: inbox } };
    assert_eq!(without_names(many.clone()), many);
    let many = plan_reminders(&vec![reminder("x", "y"); AT_ONCE + 1], true, false).remove(0);
    assert_eq!(without_names(many.clone()), many);
    assert!(app.execute("ui.privateTitles", json!({"value": "yes"})).is_err());
    assert_eq!(app.execute("ui.privateTitles", json!({"value": false})).unwrap(), json!({"value": false}));
    assert_eq!(app.title_stem(), title);
}

/// A host with a full queue: it refuses as many alerts as `refuse` says, then accepts.
struct Busy {
    refuse: Arc<Mutex<usize>>,
    calls: Arc<Mutex<usize>>,
    host: Recorder,
}

impl AlertHost for Busy {
    fn show(&self, alert: &DesktopAlert) -> Result<(), String> {
        *self.calls.lock().unwrap() += 1;
        let mut refuse = self.refuse.lock().unwrap();
        if *refuse > 0 {
            *refuse -= 1;
            return Err("too many alerts waiting".into());
        }
        self.host.show(alert)
    }
}
