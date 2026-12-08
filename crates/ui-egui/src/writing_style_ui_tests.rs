// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The composer's Style menu (Message › Include): Letter lays a new message out and None takes
//! it back; a reply can't take a style; the styles folder's files are listed after Letter.

use egui_kittest::kittest::Queryable as _;
use mailcraft_engine::Session;
use serde_json::json;

use crate::MailApp;
use crate::ribbon::hit_id;

type Harness = egui_kittest::Harness<'static, MailApp>;

const NOW: i64 = 1_791_993_600;
const THEMES: [&str; 2] = ["light", "dark"];

fn app(theme: &str) -> MailApp {
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), crate::Services::default());
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    app.execute("ui.theme", json!({"value": theme})).unwrap();
    app
}

fn window(app: MailApp) -> Harness {
    let mut harness = egui_kittest::Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size(egui::vec2(1400.0, 900.0))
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
    // The sample mailbox's reminders float over the ribbon's left end.
    crate::reminders::dismiss(harness.state_mut(), None);
    harness.run_steps(2);
    harness
}

fn click(harness: &mut Harness, pos: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        harness.step();
    }
    harness.run_steps(3);
}

/// Click the ribbon's Style button; whether its menu opened.
fn open_style_menu(harness: &mut Harness) -> bool {
    let rect = harness
        .state()
        .hit
        .rect("ribbonMenu", hit_id("style"))
        .or_else(|| harness.state().hit.rect("ribbon", hit_id("style")))
        .expect("the ribbon's Style button");
    click(harness, rect.center());
    egui::Popup::is_any_open(&harness.ctx)
}

fn body(harness: &Harness) -> String {
    harness.state().session.compose.as_ref().unwrap().body.plain()
}

#[test]
fn the_style_menu_applies_letter_and_none() {
    for theme in THEMES {
        let mut harness = window(app(theme));
        harness.state_mut().run("mail.new", json!({"to": "Maria Lopez <m@x.test>"})).unwrap();
        harness.run_steps(3);
        assert!(open_style_menu(&mut harness), "{theme}: the Style menu opens for a new message");
        harness.get_by_label_contains("Letter").click();
        harness.run_steps(3);
        assert!(body(&harness).starts_with("Dear Maria,"), "{theme}: {:?}", body(&harness));
        assert!(open_style_menu(&mut harness), "{theme}");
        harness.get_by_label_contains("None").click();
        harness.run_steps(3);
        assert!(!body(&harness).contains("Dear Maria,"), "{theme}: {:?}", body(&harness));
        assert!(harness.state().session.compose.as_ref().unwrap().style.is_none(), "{theme}");
    }
}

#[test]
fn the_style_menu_is_disabled_for_a_reply() {
    for theme in THEMES {
        let mut harness = window(app(theme));
        let id = harness.state().session.mailbox.messages.values().find(|m| !m.draft).map(|m| m.id).unwrap();
        harness.state_mut().run("mail.reply", json!({"id": id})).unwrap();
        harness.run_steps(3);
        assert!(!crate::writing_style_ui::usable(harness.state()), "{theme}");
        assert!(!open_style_menu(&mut harness), "{theme}: a reply's Style menu doesn't open");
        assert!(harness.state().session.compose.as_ref().unwrap().style.is_none(), "{theme}");
    }
}

#[test]
fn styles_from_the_folder_are_listed() {
    for theme in THEMES {
        let mut app = app(theme);
        app.services.read_styles =
            Some(Box::new(|| vec![("memo".to_string(), "name = \"Memo\"\nbodyFont = \"Arial\"\ngreeting = \"Hi {first_name},\"".to_string())]));
        let mut harness = window(app);
        assert_eq!(
            harness.state().session.styles.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(),
            ["letter", "memo"],
            "{theme}: read at the start"
        );
        harness.state_mut().run("mail.new", json!({"to": "Maria Lopez <m@x.test>"})).unwrap();
        harness.run_steps(3);
        assert!(open_style_menu(&mut harness), "{theme}");
        assert!(harness.query_by_label_contains("Letter").is_some(), "{theme}");
        harness.get_by_label_contains("Memo").click();
        harness.run_steps(3);
        assert!(body(&harness).starts_with("Hi Maria,"), "{theme}: {:?}", body(&harness));
    }
}
