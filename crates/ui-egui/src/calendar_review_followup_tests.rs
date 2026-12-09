// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a review of #1663 (CodeRabbit on #1665) found the window's own selection gestures did: a
//! Shift click took items the view doesn't draw (those behind a day's `+n more`, in the Month and
//! in the row of whole days), a range with a cancelled appointment in it was refused whole, and
//! Tab went on from the first member of a set rather than from the one in focus.
//!
//! One module of `calendar_selection_tests`, so `super::*` is that file's fixtures (`calendar`,
//! `event`, `select`, `selected`, `focused`, `click`, `chord`, `date`, `at`, `SHIFT`, `Window`,
//! `Event`, `Id`, `Modifiers`, `PointerButton`). The window is the real one; the events are the
//! sample's invented ones and appointments added through `Mailbox::add_event`; every act is a
//! pointer event or a key. No file, server, real account or wall clock.

use super::*;

/// A plain click on a cancelled appointment selects it as it did before typed sets, as the one
/// item in focus, so that it can still be opened or deleted from the calendar: it is never refused
/// with a message for being clicked.
#[test]
fn a_plain_click_on_a_cancelled_appointment_selects_it() {
    let mut w = calendar();
    let calendar = event(&w, "Design review").calendar;
    let start = at(date(10, 14), 13, 0);
    let off = Event { calendar, title: "Called off".into(), start, end: start.add_minutes(30), cancelled: true, ..Default::default() };
    let off = w.state_mut().session.mailbox.add_event(off).expect("the sample's calendar takes it");
    w.run_steps(3);
    let on_it = w.state().hit.rect("event", off).expect("fixture: the cancelled appointment is drawn").center();
    click(&mut w, on_it, Modifiers::NONE, PointerButton::Primary);
    assert_eq!(crate::people_view::testing::dialog(&w), None, "a click is never refused with a message");
    assert_eq!(focused(&w), (Some(off), Some(date(10, 14))), "the cancelled appointment is the one in focus");
    assert!(selected(&w).is_empty(), "and no typed set holds it");
    // (The fork's Delete shortcut is Mod+D: no single key deletes.)
    chord(&mut w, egui::Modifiers::COMMAND, egui::Key::D);
    w.run_steps(3);
    assert!(w.state().session.mailbox.event(off).is_none(), "Delete takes it out of the calendar, as before");
}
