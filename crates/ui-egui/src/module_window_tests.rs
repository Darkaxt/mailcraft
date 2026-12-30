// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! View › Open in New Window (#287): the calendar and the contacts in windows of their own, each
//! with its own place and selection. (The windows are inside the main one here, as in a browser.)

use egui::{Key, Modifiers};
use mailcraft_engine::{Module, Session};
use mailcraft_model::Id;
use serde_json::{Value, json};

use crate::dialogs::Dialog;
use crate::windows::DialogOwner;
use crate::{MailApp, Services};

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;

type Harness = egui_kittest::Harness<'static, MailApp>;

fn window() -> Harness {
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    let mut harness = egui_kittest::Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, app: &mut MailApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
    harness.run_steps(3);
    harness
}

fn run(h: &mut Harness, command: &str, params: Value) -> Value {
    let answer = h.state_mut().execute(command, params).unwrap_or_else(|e| panic!("{command}: {e}"));
    h.run_steps(3);
    answer
}

/// `view.newWindow`: the number of the window.
fn open(h: &mut Harness, module: &str) -> u64 {
    let answer = run(h, "view.newWindow", json!({"module": module}));
    assert_eq!(answer["module"], module);
    answer["window"].as_u64().expect("a window")
}

fn click(h: &mut Harness, pos: egui::Pos2) {
    press(h, pos, egui::PointerButton::Primary);
}

fn press(h: &mut Harness, pos: egui::Pos2, button: egui::PointerButton) {
    h.event(egui::Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    h.run_steps(3);
}

/// Where something drawn in a window is (`window` 0: the main one).
fn rect(h: &Harness, window: u64, kind: &str, id: Id) -> Option<egui::Rect> {
    h.state().hit.rect_in(window, kind, id)
}

fn type_text(h: &mut Harness, text: &str) {
    h.event(egui::Event::Text(text.into()));
    h.run_steps(3);
}

/// An agent that closes the window is held to the owner's yes when a form open in it has changes
/// that aren't saved; the yes closes both.
#[test]
fn an_agent_asks_before_it_closes_a_form_with_changes() {
    use crate::control::{ControlRequest, Outcome};
    let agent = |h: &mut Harness, w: u64| {
        let (req, _rx) = ControlRequest::new("engine.execute", json!({"command": "ui.closeWindow", "params": {"window": w}}));
        let asks = matches!(
            crate::control::handle(h.state_mut(), &egui::Context::default(), &req.from_agent(mailcraft_engine::agent::Class::ALL.to_vec())),
            Outcome::Pending
        );
        h.run_steps(3);
        asks
    };
    let form = |h: &mut Harness, w: u64, typed: bool| {
        let dialog = crate::dialogs::open_dialog(h.state_mut(), "contact", &json!({})).expect("the form");
        h.state_mut().set_dialog(Some(dialog));
        h.state_mut().windows.claim_dialog(DialogOwner::Module(w));
        h.run_steps(4);
        if typed {
            type_text(h, "Nadia");
        }
        let Some(Dialog::Form(form)) = &h.state().dialog else { panic!("no form") };
        assert_eq!(form.changed(), typed);
    };
    let mut h = window();
    run(&mut h, "ui.dismissReminder", json!({"all": true}));
    // Nothing typed: nothing to ask about.
    let w = open(&mut h, "people");
    form(&mut h, w, false);
    assert!(!agent(&mut h, w));
    assert!(h.state().windows.is_empty() && h.state().dialog.is_none());
    for yes in [false, true] {
        let w = open(&mut h, "people");
        form(&mut h, w, true);
        assert!(agent(&mut h, w), "the owner is asked");
        assert!(h.state().dialog.is_some() && h.state().windows.len() == 1, "nothing closed meanwhile");
        crate::agent_gate::answer(h.state_mut(), yes);
        h.run_steps(3);
        assert_eq!((h.state().windows.is_empty(), h.state().dialog.is_none()), (yes, yes));
        if !yes {
            assert_eq!(crate::windows::dialog_owner(h.state()), Some(DialogOwner::Module(w)), "the form is still its window's");
            h.state_mut().set_dialog(None);
            run(&mut h, "ui.closeWindow", json!({"window": w}));
        }
    }
}

/// A form with changes in the main window isn't lost to a dialog that comes up from elsewhere (a
/// message's window, a script): the owner is asked, and the dialog comes up on their yes.
#[test]
fn a_dialog_asks_before_it_takes_a_forms_place() {
    let mut h = window();
    run(&mut h, "ui.dismissReminder", json!({"all": true}));
    let typed = |h: &Harness| matches!(&h.state().dialog, Some(Dialog::Form(form)) if form.unsaved().is_some_and(|u| u["title"] == "Nadia"));
    let asks = |h: &Harness| rect(h, 0, "unsavedDiscard", 0);
    // Nothing typed: nothing to ask about.
    run(&mut h, "ui.dialog", json!({"name": "contact"}));
    run(&mut h, "ui.dialog", json!({"name": "goToDate"}));
    assert!(matches!(h.state().dialog, Some(Dialog::GoToDate { .. })) && asks(&h).is_none());

    run(&mut h, "ui.dialog", json!({"name": "contact"}));
    type_text(&mut h, "Nadia");
    assert!(typed(&h));
    for escape in [true, false] {
        run(&mut h, "ui.dialog", json!({"name": "goToDate"}));
        assert!(typed(&h) && asks(&h).is_some());
        // Enter isn't a yes, and doesn't reach the form under the question.
        h.key_press(Key::Enter);
        h.run_steps(3);
        assert!(typed(&h) && asks(&h).is_some());
        if escape {
            h.key_press(Key::Escape);
            h.run_steps(3);
        } else {
            let at = rect(&h, 0, "unsavedCancel", 0).unwrap().center();
            click(&mut h, at);
        }
        assert!(typed(&h) && asks(&h).is_none() && h.state().dialog_next.is_none());
    }
    type_text(&mut h, "!");
    assert!(!typed(&h), "the form has the keyboard again");
    run(&mut h, "ui.dialog", json!({"name": "goToDate"}));
    let at = asks(&h).expect("the question").center();
    click(&mut h, at);
    assert!(matches!(h.state().dialog, Some(Dialog::GoToDate { .. })) && asks(&h).is_none());
}

/// The owner's yes to an agent's command that then fails takes no form away, though another
/// dialog waits for its place.
#[test]
fn a_command_that_fails_after_the_yes_leaves_the_form() {
    use crate::control::{ControlRequest, Outcome};
    let mut h = window();
    run(&mut h, "ui.dismissReminder", json!({"all": true}));
    let w = open(&mut h, "people");
    run(&mut h, "mail.new", json!({}));
    run(&mut h, "compose.popOut", json!({}));
    let dialog = crate::dialogs::open_dialog(h.state_mut(), "contact", &json!({})).expect("the form");
    h.state_mut().set_dialog(Some(dialog));
    h.state_mut().windows.claim_dialog(DialogOwner::Module(w));
    h.run_steps(4);
    type_text(&mut h, "Nadia");
    run(&mut h, "ui.dialog", json!({"name": "goToDate"}));
    assert!(h.state().dialog_next.is_some() && h.state().windows.len() == 2);
    // (It doesn't say what becomes of the message being written.)
    let (req, answer) = ControlRequest::new("engine.execute", json!({"command": "ui.closeWindow", "params": {"all": true}}));
    let req = req.from_agent(mailcraft_engine::agent::Class::ALL.to_vec());
    assert!(matches!(crate::control::handle(h.state_mut(), &egui::Context::default(), &req), Outcome::Pending));
    crate::agent_gate::answer(h.state_mut(), true);
    let answer = answer.try_recv().expect("an answer");
    assert!(answer.to_string().contains("say `save: true`"), "{answer}");
    h.run_steps(3);
    assert!(matches!(&h.state().dialog, Some(Dialog::Form(form)) if form.changed()), "the form stays");
    assert!(h.state().dialog_next.is_some() && h.state().windows.len() == 2);
}

/// One the control channel opened is known as its own, as any window is: it doesn't bring the main
/// window back from the tray (#2767). One the owner opened does.
#[test]
fn who_opened_it_is_kept() {
    let mut h = window();
    let owners = h.state_mut().run("view.newWindow", json!({"module": "calendar"})).unwrap()["window"].as_u64().unwrap();
    h.state_mut().driven = true;
    let agents = h.state_mut().run("view.newWindow", json!({"module": "people"})).unwrap()["window"].as_u64().unwrap();
    h.state_mut().driven = false;
    assert_eq!((h.state().windows.is_agents(owners), h.state().windows.is_agents(agents)), (false, true));
}

/// A contact's form with changes, open in the window numbered `w`.
fn typed_form(h: &mut Harness, w: u64) {
    let dialog = crate::dialogs::open_dialog(h.state_mut(), "contact", &json!({})).expect("the form");
    h.state_mut().set_dialog(Some(dialog));
    h.state_mut().windows.claim_dialog(DialogOwner::Module(w));
    h.run_steps(4);
    type_text(h, "Nadia");
    assert!(has_typed(h));
}

fn has_typed(h: &Harness) -> bool {
    matches!(&h.state().dialog, Some(Dialog::Form(form)) if form.unsaved().is_some_and(|u| u["title"] == "Nadia"))
}

/// Another mailbox closes the window, and what was typed in its form stays, in the main window.
#[test]
fn another_mailbox_leaves_a_form_with_changes() {
    let mut h = window();
    run(&mut h, "ui.dismissReminder", json!({"all": true}));
    let w = open(&mut h, "people");
    typed_form(&mut h, w);
    h.state_mut().session.replace_mailbox(mailcraft_engine::sample::mailbox(NOW, 0), None);
    h.run_steps(3);
    assert!(h.state().windows.is_empty());
    assert!(has_typed(&h), "the form stays");
    assert_eq!(crate::windows::dialog_owner(h.state()), None, "in the main window");
}
