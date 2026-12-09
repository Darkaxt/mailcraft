// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! More than one calendar item at a time, through the window's own pointer and keys: a Command
//! (Ctrl) click adds and takes away, Shift-click takes the range in view, a right click keeps the
//! set, and Copy, Cut, Paste and Delete act on the whole set, once, with the clipboard belonging
//! to the mailbox it was taken from.
//!
//! The set itself is put in place through `Selection::events` — the shared state the engine's
//! `calendar.select` writes — so that what the set's keys do is tested without depending on how
//! the set is made. Everything else is the real window: the sample's invented events, drawn
//! where the calendar draws them, and clicked where the window's own hit entries say they are.

use std::sync::Arc;

use egui::{Modifiers, PointerButton, Pos2, Rect};
use mailcraft_engine::SelectedEvent;
use mailcraft_model::{Event, Id};
use mailcraft_time::{Date, DateTime};
use serde_json::json;

use super::HOUR_H;
use crate::people_view::testing::{Window, window};

/// Ctrl, or Command on a Mac, as the window's own input reports it — the calendar's own Ctrl,
/// which is this.
const MAC: bool = cfg!(target_os = "macos");
const COMMAND: Modifiers = Modifiers { alt: false, ctrl: !MAC, shift: false, mac_cmd: MAC, command: true };

/// The sample's calendar in the Week view, ready to be clicked, on the week of its today
/// (Wednesday 14 October 2026).
fn calendar() -> Window {
    let mut w = window("view.calendar");
    // (The sample has reminders that are due, whose window would come up over the grid.)
    w.state_mut().session.driver.set_auto_sync(false);
    let _ = w.state_mut().execute("ui.dismissReminder", json!({ "all": true }));
    let _ = w.state_mut().execute("view.week", json!({}));
    w.run_steps(3);
    w
}

/// A day of the week the sample is on.
fn date(month: u8, day: u8) -> Date {
    Date::new(2026, month, day).expect("a day of the sample's week")
}

/// A time of day on `day`.
fn at(day: Date, hour: u8, minute: u8) -> DateTime {
    DateTime::new(day, hour, minute, 0).expect("a time of day")
}

/// The sample's event whose title begins with `title` (its first occurrence in view is the one
/// [`drawn`] gives for it).
fn event(w: &Window, title: &str) -> Arc<Event> {
    w.state()
        .session
        .mailbox
        .events
        .values()
        .find(|e| e.title.starts_with(title))
        .cloned()
        .unwrap_or_else(|| panic!("the sample has no event \"{title}\""))
}

/// Every event of the mailbox with exactly this title, in time order: a copy is told from the
/// event it was made of by there being two of them.
fn titled(w: &Window, title: &str) -> Vec<Event> {
    let mut all: Vec<Event> = w.state().session.mailbox.events.values().filter(|e| e.title == title).map(|e| (**e).clone()).collect();
    all.sort_by_key(|e| (e.start, e.id));
    all
}

/// Where the drawn `title` is.
fn drawn(w: &Window, title: &str) -> Rect {
    let id = event(w, title).id;
    w.state().hit.rect("event", id).unwrap_or_else(|| panic!("\"{title}\" isn't drawn"))
}

/// A point of Wednesday's hours, `hours` after noon: empty grid, which a click picks out (the
/// sample's review there ends at noon).
fn after_noon(w: &Window, hours: f32) -> Pos2 {
    let review = drawn(w, "Design review");
    egui::pos2(review.center().x, review.max.y + hours * HOUR_H + 6.0)
}

/// Click `pos` with `modifiers` held and `button` down, a moment after whatever came before (so
/// that a second click in the same place isn't a double click).
fn click(w: &mut Window, pos: Pos2, modifiers: Modifiers, button: PointerButton) {
    w.run_steps(45);
    w.input_mut().events.push(egui::Event::ModifiersChanged(modifiers));
    w.input_mut().events.push(egui::Event::PointerMoved(pos));
    w.step();
    for pressed in [true, false] {
        w.input_mut().events.push(egui::Event::ModifiersChanged(modifiers));
        w.input_mut().events.push(egui::Event::PointerButton { pos, button, pressed, modifiers });
        w.step();
    }
    w.input_mut().events.push(egui::Event::ModifiersChanged(Modifiers::NONE));
    w.run_steps(2);
}

/// `key` pressed and let go with `modifiers` held.
fn chord(w: &mut Window, modifiers: Modifiers, key: egui::Key) {
    for pressed in [true, false] {
        w.input_mut().events.push(egui::Event::ModifiersChanged(modifiers));
        w.input_mut().events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
        w.step();
    }
    w.input_mut().events.push(egui::Event::ModifiersChanged(Modifiers::NONE));
    w.run_steps(2);
}

/// What the window says is selected, in selection order, as `calendar.select`'s items say it: the
/// id and, for an occurrence of a series, its own day.
fn selected(w: &Window) -> Vec<(Id, Option<Date>)> {
    w.state().session.sel.events.iter().map(|item| (item.id, item.day)).collect()
}

/// The focused item, as the legacy `event` and `event_day` keep it.
fn focused(w: &Window) -> (Option<Id>, Option<Date>) {
    (w.state().session.sel.event, w.state().session.sel.event_day)
}

/// Select `items`, the last of them focused, as a Command click of each and the engine's
/// `calendar.select` with them leave the window: the seam for what the set's keys do. The day of
/// a whole event is `None`; of an occurrence, its own day. `event_day` stays the displayed date
/// of the one in focus, as it does for a click.
fn select(w: &mut Window, items: &[(Id, Option<Date>)]) {
    let (last, day) = *items.last().unwrap_or_else(|| panic!("a selection of at least one item"));
    let shown = day.or_else(|| w.state().session.mailbox.event(last).map(|e| e.start.date));
    let sel = &mut w.state_mut().session.sel;
    sel.events = items.iter().map(|(id, day)| SelectedEvent { id: *id, day: *day }).collect();
    sel.event = Some(last);
    sel.event_day = shown;
    w.run_steps(2);
}

/// The key an occurrence's own entry in the hit map is recorded under, beside the series' own
/// `event` entry: the occurrence's day is part of it, so that the fifth stand-up of the week can
/// be asked for rather than given the first one drawn. This spelling is the test's expectation of
/// that key; what is required is that each occurrence is addressable on its own.
fn occurrence_hit(event: Id, day: Date) -> String {
    format!("eventOccurrence:{event}:{}", day.iso())
}

/// Where the occurrence of `event` on its own `day` is drawn.
fn occurrence(w: &Window, event: Id, day: Date) -> Rect {
    w.state()
        .hit
        .rect(&occurrence_hit(event, day), 0)
        .unwrap_or_else(|| panic!("the occurrence of event {event} on {} has no entry of its own", day.iso()))
}

#[test]
fn delete_takes_the_whole_set_in_one_step() {
    let mut w = calendar();
    let lunch = event(&w, "Lunch with Dev");
    let dentist = event(&w, "Dentist");
    let on_review = drawn(&w, "Design review").center();
    click(&mut w, on_review, Modifiers::NONE, PointerButton::Primary);
    select(&mut w, &[(lunch.id, None), (dentist.id, None)]);

    // (The fork's Delete shortcut is Mod+D: no single key deletes.)
    chord(&mut w, egui::Modifiers::COMMAND, egui::Key::D);
    w.run_steps(3);
    assert!(w.state().session.mailbox.event(lunch.id).is_none(), "the first member went");
    assert!(w.state().session.mailbox.event(dentist.id).is_none(), "and so did the second");

    assert!(w.state_mut().session.undo(), "a delete of a set is undoable");
    w.run_steps(2);
    assert_eq!((event(&w, "Lunch with Dev").start, event(&w, "Dentist").start), (lunch.start, dentist.start), "one step brings both back");
}

#[path = "calendar_review_regression_tests.rs"]
mod review_regressions;

#[path = "calendar_late_approval_tests.rs"]
mod late_approval_tests;

#[path = "paste_safety_tests.rs"]
mod paste_safety_tests;

#[path = "calendar_review_followup_tests.rs"]
mod review_followup_tests;

#[path = "calendar_one_item_tests.rs"]
mod one_item_tests;
