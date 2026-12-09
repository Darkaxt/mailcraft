// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #727: what is selected in the message list is what the reading pane shows. With a message
//! being written in the reading pane (a draft after Continue editing, a New Email), a click on
//! another message, or Up and Down in the list, saves what is written to Drafts and shows the
//! message selected, as the other ways of leaving a message do (#442); a draft with no changes is
//! not saved again; one in a window of its own stays where it is; a draft that can't be saved
//! stays in the reading pane, with the selection as it was, and why is said. Delete then acts on
//! what is shown.

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use mailcraft_engine::Session;
use mailcraft_model::{FlagStatus, FolderKind, Id};
use serde_json::json;

use crate::{MailApp, Services};

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;

fn app() -> MailApp {
    let mut a = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    a.autosave = false;
    a.session.driver.set_auto_sync(false);
    let _ = a.execute("ui.dismissReminder", json!({"all": true}));
    a
}

fn folder(a: &MailApp, kind: FolderKind) -> Id {
    let account = a.session.mailbox.default_account().unwrap().id;
    a.session.mailbox.folder_of_kind(account, kind).unwrap()
}

/// The message with `subject` in the folder of `kind`.
fn in_folder(a: &MailApp, kind: FolderKind, subject: &str) -> Option<Id> {
    let f = folder(a, kind);
    a.session.mailbox.messages.values().find(|m| m.folder == f && m.subject == subject).map(|m| m.id)
}

fn draft(a: &MailApp, subject: &str) -> Option<Id> {
    in_folder(a, FolderKind::Drafts, subject)
}

fn body(a: &MailApp, id: Id) -> String {
    a.session.mailbox.message(id).unwrap().body.text.clone()
}

/// The message being written in the reading pane.
fn pane(a: &MailApp) -> Option<u64> {
    crate::windows::compose_window::pane_compose(a)
}

/// Two drafts kept in Drafts, the Drafts folder in view, and nothing being written.
fn two_drafts() -> (MailApp, Id, Id) {
    let mut a = app();
    for subject in ["First draft", "Second draft"] {
        a.execute("mail.new", json!({})).unwrap();
        a.execute("compose.set", json!({"to": "ada@example.org", "subject": subject, "body": "Kept as it was"})).unwrap();
        a.execute("compose.saveDraft", json!({})).unwrap();
        a.execute("compose.close", json!({})).unwrap();
    }
    a.run("folder.select", json!({"kind": "drafts"})).unwrap();
    let (first, second) = (draft(&a, "First draft").unwrap(), draft(&a, "Second draft").unwrap());
    (a, first, second)
}

/// The first draft selected and opened in the reading pane, as Continue editing opens it.
fn continued() -> (MailApp, Id, Id) {
    let (mut a, first, second) = two_drafts();
    a.run("mail.select", json!({"id": first})).unwrap();
    a.run("mail.editDraft", json!({})).unwrap();
    assert!(pane(&a).is_some(), "the draft is in the reading pane");
    (a, first, second)
}

/// What the owner types in the draft being written.
fn typed(a: &mut MailApp) {
    a.execute("compose.set", json!({"body": "Words not saved yet"})).unwrap();
    assert!(a.session.compose.as_ref().unwrap().dirty);
}

#[test]
fn clicking_another_draft_saves_this_one_and_shows_the_one_clicked() {
    let (mut a, _, second) = continued();
    typed(&mut a);
    a.run("mail.select", json!({"id": second})).unwrap();
    assert_eq!(a.session.sel.messages, vec![second]);
    assert!(pane(&a).is_none(), "the reading pane shows the draft clicked");
    assert_eq!(a.session.composing_count(), 0, "the one being written is closed");
    let first = draft(&a, "First draft").expect("still in Drafts");
    assert!(body(&a, first).contains("Words not saved yet"), "saved to Drafts first");
}

#[test]
fn a_draft_whose_saved_copy_is_gone_is_saved_again_before_it_goes() {
    let (mut a, first, second) = continued();
    // Deleted for good meanwhile, with nothing typed since.
    a.session.mailbox.messages.remove(&first);
    assert!(!a.session.compose.as_ref().unwrap().dirty);
    a.run("mail.select", json!({"id": second})).unwrap();
    assert!(pane(&a).is_none());
    assert!(draft(&a, "First draft").is_some(), "what was written is in Drafts again");
}

#[test]
fn leaving_saves_every_one_before_closing_any() {
    // Written in, then put aside for a New Email that can't be saved: neither goes.
    let (mut a, first, second) = continued();
    typed(&mut a);
    a.run("mail.new", json!({})).unwrap();
    a.execute("compose.set", json!({"subject": "Nowhere", "body": "More"})).unwrap();
    let d = folder(&a, FolderKind::Drafts);
    a.session.mailbox.folders.iter_mut().find(|f| f.id == d).unwrap().kind = FolderKind::Custom;
    let shown = pane(&a);
    assert!(a.run("mail.select", json!({"id": second})).is_err());
    assert_eq!(a.session.composing_count(), 2, "both still open");
    assert_eq!(pane(&a), shown, "the reading pane shows what it did");
    assert_eq!(a.session.sel.messages, vec![first]);
}

#[test]
fn a_draft_that_cant_be_saved_stays_with_the_selection_as_it_was() {
    let (mut a, first, second) = continued();
    typed(&mut a);
    let d = folder(&a, FolderKind::Drafts);
    a.session.mailbox.folders.iter_mut().find(|f| f.id == d).unwrap().kind = FolderKind::Custom;
    a.status_msg = None;
    let compose = a.session.compose.clone();
    assert!(a.run("mail.select", json!({"id": second})).is_err());
    assert_eq!(a.session.compose, compose, "still being written");
    assert!(pane(&a).is_some(), "in the reading pane");
    assert_eq!(a.session.sel.messages, vec![first], "the selection is the draft shown");
    assert!(a.status_msg.as_ref().is_some_and(|(said, _)| said.contains("Drafts")), "{:?}", a.status_msg);
}

/// A message of the Inbox flagged, as something done before the click that Undo is meant for.
fn flagged(a: &mut MailApp) -> Id {
    let inbox = folder(a, FolderKind::Inbox);
    let other = a.session.mailbox.messages.values().find(|m| m.folder == inbox && !m.draft && m.flag == FlagStatus::None).unwrap().id;
    a.run("mail.flag", json!({"id": other})).unwrap();
    assert_eq!(a.session.mailbox.message(other).unwrap().flag, FlagStatus::Flagged);
    other
}

#[test]
fn a_click_then_undo_keeps_what_was_written_in_a_new_message() {
    // The click is no step to undo: Undo undoes what was done before it, and what was written
    // stays in Drafts, as nothing holds it any more in the reading pane.
    let (mut a, first, _) = two_drafts();
    let marked = flagged(&mut a);
    let label = a.session.undo_label();
    a.run("mail.new", json!({})).unwrap();
    a.execute("compose.set", json!({"subject": "Brand new", "body": "Words not saved yet"})).unwrap();
    a.run("mail.select", json!({"id": first})).unwrap();
    assert!(pane(&a).is_none(), "the draft clicked is shown");
    assert_eq!(a.session.undo_label(), label, "the click made no step of its own");
    a.run("edit.undo", json!({})).unwrap();
    assert_eq!(a.session.mailbox.message(marked).unwrap().flag, FlagStatus::None, "Undo undid the flag");
    assert!(draft(&a, "Brand new").is_some_and(|d| body(&a, d).contains("Words not saved yet")), "what was written is still in Drafts");
}

#[test]
fn a_script_selecting_leaves_the_owners_message_alone() {
    let (mut a, _, second) = continued();
    typed(&mut a);
    a.execute("mail.select", json!({"id": second})).unwrap();
    assert!(pane(&a).is_some(), "only the owner's own click leaves it");
    assert!(a.session.compose.as_ref().unwrap().dirty);
}

// In the window.

fn window(a: MailApp) -> Harness<'static, MailApp> {
    let mut h = Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut MailApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        a,
    );
    h.run_steps(4);
    h
}

fn click_at(h: &mut Harness<'static, MailApp>, pos: egui::Pos2, button: egui::PointerButton) {
    h.event(egui::Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(3);
}

fn row(h: &Harness<'static, MailApp>, id: Id) -> egui::Pos2 {
    h.state().hit.rect("message", id).expect("its row is drawn").center()
}

fn key_with(h: &mut Harness<'static, MailApp>, m: egui::Modifiers, key: Key) {
    h.event(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: m });
    h.step();
    h.event(egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: m });
    h.run_steps(3);
}

/// The window with Drafts in view, the first draft selected and Continue editing pressed.
fn continued_in_window() -> (Harness<'static, MailApp>, Id, Id) {
    let (mut a, first, second) = two_drafts();
    a.run("mail.select", json!({"id": first})).unwrap();
    let mut h = window(a);
    h.get_by_label("Continue editing").click();
    h.run_steps(4);
    assert!(pane(h.state()).is_some(), "Continue editing opens it in the reading pane");
    (h, first, second)
}

#[test]
fn a_click_then_delete_deletes_the_message_shown() {
    for ribbon in [false, true] {
        let (mut h, _, second) = continued_in_window();
        typed(h.state_mut());
        let at = row(&h, second);
        click_at(&mut h, at, egui::PointerButton::Primary);
        assert_eq!(h.state().session.sel.messages, vec![second], "ribbon: {ribbon}");
        assert!(pane(h.state()).is_none(), "ribbon: {ribbon}: the draft clicked is shown");
        if ribbon {
            h.state_mut().run("mail.delete", json!({})).unwrap();
            h.run_steps(3);
        } else {
            key_with(&mut h, egui::Modifiers::COMMAND, Key::D);
        }
        assert!(in_folder(h.state(), FolderKind::Deleted, "Second draft").is_some(), "ribbon: {ribbon}: the one shown is deleted");
        let first = draft(h.state(), "First draft").expect("the one written in stays in Drafts");
        assert!(body(h.state(), first).contains("Words not saved yet"), "ribbon: {ribbon}: with what was typed");
    }
}
