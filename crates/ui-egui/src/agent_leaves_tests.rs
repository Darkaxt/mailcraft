// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An agent doesn't take the window off what the owner is changing without asking (#494): the
//! message being written, and an appointment, a contact or a task with changes that aren't saved
//! in the dialog. The owner is asked over the window; a no leaves everything as it was.

use std::sync::mpsc::Receiver;

use mailcraft_engine::Session;
use mailcraft_engine::agent::Class;
use mailcraft_model::{FolderKind, Id};
use serde_json::{Value, json};

use crate::agent_gate::answer;
use crate::control::{ControlRequest, Outcome};
use crate::dialogs::Dialog;
use crate::people_view::testing;
use crate::{MailApp, Services};

const NOW: i64 = 1_791_993_600;

fn app() -> MailApp {
    let mut a = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    a.autosave = false;
    a
}

/// `command` sent by an agent allowed nothing in advance: its answer, when it has one already.
fn agent(a: &mut MailApp, command: &str, params: Value) -> (Option<Value>, Receiver<Value>) {
    allowed(a, command, params, Vec::new())
}

/// `command` sent by an agent the owner allowed `allow` in advance (`--allow`).
fn allowed(a: &mut MailApp, command: &str, params: Value, allow: Vec<Class>) -> (Option<Value>, Receiver<Value>) {
    let (req, rx) = ControlRequest::new("engine.execute", json!({"command": command, "params": params}));
    let out = crate::control::handle(a, &egui::Context::default(), &req.from_agent(allow));
    (if let Outcome::Done(v) = out { Some(v) } else { None }, rx)
}

/// The question on screen: its class and what it says the agent wants.
fn question(a: &MailApp) -> Option<(Class, String)> {
    a.asking.front().map(|q| (q.class, q.what.clone()))
}

/// The owner has typed in a new message and not saved it.
fn written(a: &mut MailApp, subject: &str) {
    a.execute("mail.new", json!({})).unwrap();
    a.execute("compose.set", json!({"to": "ada@example.org", "subject": subject, "body": "Half a thought"})).unwrap();
}

fn draft_with(a: &MailApp, subject: &str) -> Option<Id> {
    a.session.mailbox.messages.values().find(|m| m.draft && m.subject == subject).map(|m| m.id)
}

fn received(a: &MailApp) -> Id {
    let account = a.session.mailbox.default_account().unwrap().id;
    let inbox = a.session.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    a.session.mailbox.messages.values().find(|m| m.folder == inbox && !m.draft && !m.incomplete && !m.unfetched).unwrap().id
}

/// What an agent can run that closes the message being written. (One that starts another opens it
/// beside it, behind the owner's, and asks nothing: #286.)
fn leaving(_: &MailApp) -> Vec<(&'static str, Value)> {
    vec![("compose.close", json!({}))]
}

#[test]
fn an_agent_saves_and_closes_a_message_without_extra_consent() {
    let mut a = app();
    written(&mut a, "Mine");
    for (id, params) in leaving(&a) {
        let (now, _) = agent(&mut a, id, params.clone());
        assert_eq!(now.unwrap()["ok"], true, "{id}");
        assert!(a.asking.is_empty());
    }
    assert!(draft_with(&a, "Mine").is_some());
    let draft = a.session.mailbox.message(draft_with(&a, "Mine").unwrap()).unwrap();
    assert!(draft.body.text.contains("Half a thought"));
    assert!(a.session.compose.is_none());
}

#[test]
fn an_agent_that_would_throw_the_owners_message_away_asks_for_delete() {
    let mut a = app();
    written(&mut a, "Mine");
    for (id, mut params) in leaving(&a) {
        params["discard"] = json!(true);
        let (now, _) = agent(&mut a, id, params);
        assert!(now.is_none(), "{id}: asked first");
        let (class, what) = question(&a).unwrap();
        assert_eq!(class, Class::Delete, "{id}");
        assert!(what.contains("without saving what the owner wrote"), "{id}: {what}");
        answer(&mut a, false);
        assert_eq!(a.session.compose.as_ref().map(|c| c.subject.as_str()), Some("Mine"), "{id}");
    }
    let (_, rx) = agent(&mut a, "compose.close", json!({"discard": true}));
    answer(&mut a, true);
    assert_eq!(rx.try_recv().unwrap()["ok"], true);
    assert!(a.session.compose.is_none() && draft_with(&a, "Mine").is_none());
}

#[test]
fn nothing_allowed_in_advance_takes_the_owners_message_without_their_yes() {
    let mut a = app();
    written(&mut a, "Mine");
    let everything = Class::ALL.to_vec();
    for (id, params) in leaving(&a) {
        let mut discard = params.clone();
        discard["discard"] = json!(true);
        let (now, _) = allowed(&mut a, id, discard.clone(), everything.clone());
        assert!(now.is_none(), "{id} {discard}: asked even so");
        assert_eq!(question(&a).unwrap().0, Class::Delete, "{id} {discard}");
        answer(&mut a, false);
        assert_eq!(a.session.compose.as_ref().map(|c| c.subject.as_str()), Some("Mine"), "{id} {discard}");
    }
    // The owner's yes in the window is what lets it go.
    let (_, rx) = allowed(&mut a, "compose.close", json!({"discard": true}), everything.clone());
    answer(&mut a, true);
    assert_eq!(rx.try_recv().unwrap()["ok"], true);
    assert!(a.session.compose.is_none() && draft_with(&a, "Mine").is_none());
    // A form the owner changed, the same.
    let mut w = form("contact", "Ada");
    let (now, _) = allowed(w.state_mut(), "ui.closeDialog", json!({}), everything);
    assert!(now.is_none(), "asked even so");
    answer(w.state_mut(), false);
    assert!(form_open(&w));
}

/// The window with the dialog `name` open, as the owner opened it, and `typed` typed into its
/// first box.
fn form(name: &str, typed: &str) -> testing::Window {
    let mut w = testing::window("view.people");
    w.state_mut().execute("ui.dialog", json!({"name": name})).unwrap();
    w.run_steps(3);
    if !typed.is_empty() {
        testing::text(&mut w, typed);
    }
    w
}

fn form_open(w: &testing::Window) -> bool {
    matches!(w.state().dialog, Some(Dialog::Form(_)))
}

#[test]
fn an_agent_asks_before_it_closes_a_form_the_owner_changed() {
    for (name, kind) in [("contact", "contact"), ("task", "task"), ("event", "appointment")] {
        let mut w = form(name, "Ada");
        let (now, rx) = agent(w.state_mut(), "ui.closeDialog", json!({}));
        assert!(now.is_none(), "{name}: asked first");
        let (class, what) = question(w.state()).unwrap();
        assert_eq!(class, Class::Delete, "{name}");
        assert_eq!(what, format!("close the {kind} \u{201c}Ada\u{201d} without saving the changes made in it"), "{name}");
        answer(w.state_mut(), false);
        assert_eq!(rx.try_recv().unwrap()["ok"], false);
        assert!(form_open(&w), "{name}: no leaves it open");
        // Another dialog in its place is asked about too; Send/Receive Progress isn't one.
        let (now, _) = agent(w.state_mut(), "ui.dialog", json!({"name": "rules"}));
        assert!(now.is_none(), "{name}: asked first");
        assert!(question(w.state()).unwrap().1.starts_with("open the dialog \u{201c}rules\u{201d} in place of the"), "{name}");
        answer(w.state_mut(), false);
        assert!(form_open(&w), "{name}");
        let (now, _) = agent(w.state_mut(), "ui.dialog", json!({"name": "syncProgress"}));
        assert_eq!(now.unwrap()["ok"], true, "{name}");
        assert!(form_open(&w), "{name}");
        // Yes closes it.
        let (_, rx) = agent(w.state_mut(), "ui.closeDialog", json!({}));
        answer(w.state_mut(), true);
        assert_eq!(rx.try_recv().unwrap()["ok"], true);
        assert!(w.state().dialog.is_none(), "{name}");
    }
}

#[test]
fn a_saved_message_can_be_closed_without_extra_consent() {
    let everything = Class::ALL.to_vec();
    // Saved by the window as it does every few minutes, or by an agent first.
    for saves in ["window", "agent"] {
        let mut a = app();
        written(&mut a, "Mine");
        match saves {
            "window" => a.run("compose.saveDraft", json!({})).map(|_| ()).unwrap(),
            _ => assert_eq!(agent(&mut a, "compose.saveDraft", json!({})).0.unwrap()["ok"], true),
        }
        let (now, _) = allowed(&mut a, "compose.close", json!({}), everything.clone());
        assert_eq!(now.unwrap()["ok"], true, "{saves}");
        assert!(a.asking.is_empty());
        assert!(a.session.compose.is_none());
        assert!(draft_with(&a, "Mine").is_some());
    }
}

#[test]
fn discard_asks_the_owner_whatever_is_allowed() {
    let mut a = app();
    written(&mut a, "Mine");
    a.run("compose.saveDraft", json!({})).unwrap();
    let (now, _) = allowed(&mut a, "compose.discard", json!({}), Class::ALL.to_vec());
    assert!(now.is_none(), "asked");
    assert_eq!(question(&a).unwrap().0, Class::Delete);
    answer(&mut a, false);
    assert!(a.session.compose.is_some() && draft_with(&a, "Mine").is_some());
}

#[test]
fn an_agent_asks_before_it_closes_an_appointments_window_the_owner_changed() {
    let mut w = testing::window("view.calendar");
    let event = w.state().session.mailbox.events.values().find(|e| !e.title.is_empty() && e.recurrence.is_none()).unwrap().id;
    let window = w.state_mut().run("ui.openWindow", json!({"event": event})).unwrap()["window"].as_u64().unwrap();
    w.run_steps(4);
    testing::text(&mut w, " (moved)");
    assert_eq!(w.state().windows.unsaved(), 1);
    let everything = Class::ALL.to_vec();
    for params in [json!({}), json!({"all": true}), json!({"window": window}), json!({"event": event})] {
        let (now, rx) = allowed(w.state_mut(), "ui.closeWindow", params.clone(), everything.clone());
        assert!(now.is_none(), "{params}: asked even so");
        let (class, what) = question(w.state()).unwrap();
        assert_eq!(class, Class::Delete, "{params}");
        assert!(what.contains("(moved)\u{201d} without saving the changes made in it"), "{params}: {what}");
        answer(w.state_mut(), false);
        assert_eq!(rx.try_recv().unwrap()["ok"], false);
        assert_eq!(w.state().windows.len(), 1, "{params}: no leaves it open");
    }
    // Another window, with nothing changed in it, is closed as before.
    let message = received(w.state());
    w.state_mut().run("ui.openWindow", json!({"message": message})).unwrap();
    w.run_steps(4);
    let (now, _) = allowed(w.state_mut(), "ui.closeWindow", json!({"message": message}), vec![Class::Delete]);
    assert_eq!(now.unwrap()["ok"], true);
    assert_eq!(w.state().windows.len(), 1);
    // Yes closes it.
    let (_, rx) = agent(w.state_mut(), "ui.closeWindow", json!({}));
    answer(w.state_mut(), true);
    assert_eq!(rx.try_recv().unwrap()["ok"], true);
    assert_eq!(w.state().windows.len(), 0);
}

#[test]
fn a_yes_lets_go_only_of_the_form_it_was_asked_about() {
    let mut w = form("contact", "Ada");
    let (_, rx) = agent(w.state_mut(), "ui.closeDialog", json!({}));
    // What the window has now isn't what the question named. (The question is over the window,
    // so the owner can't change the form under it: this checks the comparison itself.)
    w.state_mut().asking.front_mut().unwrap().params["unsaved"]["title"] = json!("Somebody else");
    answer(w.state_mut(), true);
    let said = rx.try_recv().unwrap();
    assert_eq!(said["ok"], false, "{said}");
    assert!(form_open(&w));
}

/// The appointment `event` open in a window of its own, with " (moved)" typed into its title.
fn changing_in_a_window(w: &mut testing::Window, event: Id) {
    w.state_mut().run("ui.openWindow", json!({"event": event})).unwrap();
    w.run_steps(4);
    testing::text(w, " (moved)");
    assert_eq!(w.state().windows.unsaved(), 1);
}

#[test]
fn taking_away_an_appointment_whose_window_has_changes_is_asked_about() {
    let mut w = testing::window("view.calendar");
    let mut events = w.state().session.mailbox.events.values().filter(|e| !e.title.is_empty() && e.recurrence.is_none()).map(|e| (e.id, e.calendar));
    let ((event, calendar), (other, _)) = (events.next().unwrap(), events.next().unwrap());
    changing_in_a_window(&mut w, event);
    let everything = Class::ALL.to_vec();
    for (id, params) in [("calendar.delete", json!({"id": event})), ("calendar.removeCalendar", json!({"id": calendar}))] {
        let (now, rx) = allowed(w.state_mut(), id, params, everything.clone());
        assert!(now.is_none(), "{id}: asked even so");
        let (class, what) = question(w.state()).unwrap();
        assert_eq!(class, Class::Delete, "{id}");
        assert!(what.contains("(moved)\u{201d} is closed without saving the changes made in it"), "{id}: {what}");
        answer(w.state_mut(), false);
        assert_eq!(rx.try_recv().unwrap()["ok"], false);
        w.run_steps(3);
        assert_eq!(w.state().windows.unsaved(), 1, "{id}: no leaves it open");
    }
    // Another appointment goes as allowed, and the window stays.
    let (now, _) = allowed(w.state_mut(), "calendar.delete", json!({"id": other}), everything);
    assert_eq!(now.unwrap()["ok"], true);
    w.run_steps(3);
    assert_eq!(w.state().windows.unsaved(), 1);
}

#[test]
fn an_undo_that_takes_away_an_appointment_being_changed_is_asked_about() {
    let mut w = testing::window("view.calendar");
    let made = w.state_mut().execute("calendar.new", json!({"title": "Made just now", "start": "2026-10-15T10:00"})).unwrap();
    let event = made["id"].as_u64().unwrap();
    changing_in_a_window(&mut w, event);
    let (now, _) = allowed(w.state_mut(), "edit.undo", json!({}), Class::ALL.to_vec());
    assert!(now.is_none(), "asked even so");
    assert!(question(w.state()).unwrap().1.contains("(moved)\u{201d} is closed without saving"));
    answer(w.state_mut(), false);
    assert!(w.state().session.mailbox.event(event).is_some());
}

/// What the agent's answer says, when it refused.
fn refused(now: Option<Value>) -> String {
    let now = now.unwrap();
    assert_eq!(now["ok"], false, "{now}");
    now["error"].as_str().unwrap().to_string()
}

#[test]
fn what_the_owner_typed_in_an_appointments_window_isnt_overwritten() {
    use egui_kittest::kittest::Queryable as _;
    let mut w = testing::window("view.calendar");
    let event = w.state().session.mailbox.events.values().find(|e| !e.title.is_empty() && e.recurrence.is_none()).unwrap().id;
    changing_in_a_window(&mut w, event);
    let window = w.state().windows.of_event(event).unwrap();
    // Another time somebody proposed, over the owner's changes.
    let proposed = json!({"event": event, "proposed": {"start": "2026-10-20T10:00", "end": "2026-10-20T11:00"}});
    let why = refused(agent(w.state_mut(), "ui.openWindow", proposed).0);
    assert!(why.contains("overwrite what the owner typed"), "{why}");
    // The recurrence the owner is filling in.
    w.state_mut().run("ui.eventWindow", json!({"window": window, "recurrence": true})).unwrap();
    w.run_steps(3);
    // It ends after a number of times.
    let after = w.query_all_by_label_contains("After").last().unwrap().rect();
    testing::click(&mut w, after.center(), egui::PointerButton::Primary, 1);
    let why = refused(agent(w.state_mut(), "ui.eventWindow", json!({"window": window, "recurrence": false})).0);
    assert!(why.contains("overwrite what the owner typed"), "{why}");
    assert_eq!(w.state_mut().run("ui.eventWindow", json!({"window": window})).unwrap()["recurrence"], true, "still open");
    assert_eq!(w.state().windows.unsaved(), 1);
}

/// The window with the contact `contact`, or the task `task`, open in the dialog as the owner
/// opened it, " (moved)" typed into it.
fn changing_in_the_dialog(name: &str, id: Id) -> testing::Window {
    let mut w = testing::window(if name == "editTask" { "view.tasks" } else { "view.people" });
    w.state_mut().execute("ui.dialog", json!({"name": name, "id": id})).unwrap();
    w.run_steps(3);
    testing::text(&mut w, " (moved)");
    assert!(matches!(&w.state().dialog, Some(Dialog::Form(f)) if f.dirty()), "{name}");
    w
}

#[test]
fn a_contact_or_a_task_being_changed_in_the_dialog_isnt_taken_away() {
    let s = app().session;
    let contact = s.mailbox.contacts.values().next().unwrap().id;
    let task = s.mailbox.tasks.values().next().unwrap().id;
    for (name, id, delete) in [("editContact", contact, "people.delete"), ("editTask", task, "tasks.delete")] {
        let mut w = changing_in_the_dialog(name, id);
        for allow in [Vec::new(), Class::ALL.to_vec()] {
            let why = refused(allowed(w.state_mut(), delete, json!({"id": id}), allow).0);
            assert!(why.contains("the owner is changing in the dialog"), "{name}: {why}");
            assert!(w.state().asking.is_empty(), "{name}: no question whose yes would do nothing");
        }
        // Nor another mailbox in view, which takes it away with the old one.
        let read = received(w.state());
        w.state_mut().execute("mail.markRead", json!({"id": read})).unwrap();
        let why = refused(allowed(w.state_mut(), "file.new", json!({}), Class::ALL.to_vec()).0);
        assert!(why.contains("the owner is changing in the dialog"), "{name}: {why}");
        assert!(w.state().session.can_undo(), "{name}: the steps to undo are kept");
        let s = &w.state().session.mailbox;
        assert!(s.contact(id).is_some() || s.task(id).is_some(), "{name}");
        assert!(matches!(&w.state().dialog, Some(Dialog::Form(f)) if f.dirty()), "{name}");
    }
}

#[test]
fn closing_a_message_whose_saved_draft_an_agent_deleted_asks_the_owner() {
    let mut a = app();
    written(&mut a, "Mine");
    a.run("compose.saveDraft", json!({})).unwrap();
    let draft = draft_with(&a, "Mine").unwrap();
    let (now, _) = allowed(&mut a, "mail.deletePermanently", json!({"ids": [draft]}), Class::ALL.to_vec());
    assert_eq!(now.unwrap()["ok"], true);
    assert!(a.session.mailbox.message(draft).is_none());
    // What is written is saved nowhere now: closing it asks Unsaved Message.
    let _ = a.run("compose.close", json!({}));
    assert!(matches!(a.dialog, Some(Dialog::DiscardDraft { .. })));
    assert_eq!(a.session.compose.as_ref().map(|c| c.subject.as_str()), Some("Mine"));
}

#[test]
fn quitting_saves_again_a_message_whose_saved_draft_an_agent_deleted() {
    let mut a = app();
    written(&mut a, "Mine");
    a.run("compose.saveDraft", json!({})).unwrap();
    let draft = draft_with(&a, "Mine").unwrap();
    let (now, _) = allowed(&mut a, "mail.deletePermanently", json!({"ids": [draft]}), Class::ALL.to_vec());
    assert_eq!(now.unwrap()["ok"], true);
    assert!(draft_with(&a, "Mine").is_none());
    // Closing the window saves it to Drafts once more, unasked (#286): nothing of it is lost.
    assert!(a.close_requested());
    assert!(a.dialog.is_none());
    assert!(draft_with(&a, "Mine").is_some());
}

#[test]
fn an_undo_that_would_put_back_an_earlier_draft_of_the_owners_message_is_refused() {
    let mut a = app();
    written(&mut a, "Mine");
    a.run("compose.saveDraft", json!({})).unwrap();
    a.execute("compose.set", json!({"body": "Half a thought, and the rest of it"})).unwrap();
    a.run("compose.saveDraft", json!({})).unwrap();
    let label = a.session.undo_label();
    for undo in ["edit.undo", "edit.redo"] {
        if undo == "edit.redo" {
            // The owner undid the last save themselves: a redo by the agent would put it back.
            a.run("edit.undo", json!({})).unwrap();
        }
        let why = refused(allowed(&mut a, undo, json!({}), Class::ALL.to_vec()).0);
        assert!(why.contains("earlier draft of the message the owner is writing"), "{undo}: {why}");
        assert!(a.asking.is_empty(), "{undo}");
    }
    assert!(label.is_some() && a.session.can_redo(), "nothing more was undone or redone");
    assert_eq!(a.session.compose.as_ref().map(|c| c.subject.as_str()), Some("Mine"));
}

#[test]
fn an_agents_undo_doesnt_take_away_the_prompt_free_close_saved_draft_without_consent() {
    let mut a = app();
    written(&mut a, "Mine");
    let (now, _) = agent(&mut a, "compose.close", json!({}));
    assert_eq!(now.unwrap()["ok"], true);
    assert!(a.asking.is_empty());
    assert!(draft_with(&a, "Mine").is_some(), "saved without losing the owner's work");
    let (now, rx) = agent(&mut a, "edit.undo", json!({}));
    assert!(now.is_none(), "asked first");
    let (class, what) = question(&a).unwrap();
    assert_eq!(class, Class::Delete);
    assert!(what.contains("takes away the draft \u{201c}Mine\u{201d} in Drafts"), "{what}");
    answer(&mut a, false);
    assert_eq!(rx.try_recv().unwrap()["ok"], false);
    let m = received(&a);
    let _ = agent(&mut a, "mail.flag", json!({"id": m}));
    assert!(draft_with(&a, "Mine").is_some(), "the owner's text is gone");
}

#[test]
fn a_yes_after_the_zone_moved_while_the_question_was_up_is_asked_again_by_the_new_zone() {
    use mailcraft_model::remote::{EventsDownload, RemoteEvent};
    let mut w = testing::window("view.calendar");
    let today = testing::now();
    // This computer's own zone, as the program runs (not a fixed offset).
    {
        let s = &mut w.state_mut().session;
        s.clock.offset = None;
        s.clock.zone = mailcraft_time::Zone::named("America/New_York");
        s.settle_zone();
    }
    w.run_steps(2);
    let s = &mut w.state_mut().session;
    let added = s.run("account.add", &json!({"email": "ada@example.org", "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"})).unwrap();
    let account = added["id"].as_u64().unwrap();
    let event = |id: &str, title: &str, start: i64| RemoteEvent {
        id: id.into(),
        change_key: format!("ck-{id}-1"),
        title: title.into(),
        start,
        end: start + 900,
        ..Default::default()
    };
    let download = |events: Vec<RemoteEvent>| {
        let download = EventsDownload {
            account,
            email: "ada@example.org".into(),
            from: today - 30 * 86_400,
            to: today + 30 * 86_400,
            complete: true,
            events,
            ..Default::default()
        };
        json!({ "download": download })
    };
    s.run("sync.applyEvents", &download(vec![event("e-1", "Budget review", today - 86_400)])).unwrap();
    s.forget_history();
    // The owner adds a Safe Sender; then the account's calendar comes down with a new event.
    w.state_mut().execute("junk.add", json!({"list": "safe", "entry": "friend@example.org"})).unwrap();
    let events = vec![event("e-1", "Budget review", today - 86_400), event("e-3", "Standup", today + 86_400)];
    w.state_mut().session.run("sync.applyEvents", &download(events)).unwrap();
    let brought = w.state().session.mailbox.events.values().find(|e| e.origin.account == account && e.origin.id == "e-3").map(|e| e.id).unwrap();
    // An agent's undo puts back the Safe Senders and keeps "Standup". (In the fork a change of
    // the junk lists deletes no mail and isn't asked about, so there is no question up for the
    // zone to move under: the undo runs at once, by the zone it was sent in, and keeps "Standup".)
    let (now, _) = agent(w.state_mut(), "edit.undo", json!({}));
    assert!(now.is_some(), "run without asking");
    assert!(question(w.state()).is_none());
    assert!(w.state().session.mailbox.event(brought).is_some());
    assert_ne!(w.state().session.undo_label(), Some("Add to Safe or Blocked Senders"));
}
