// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! (The fork, owner 2026-12-16: "I expected to right click and have the menu pop up without
//! loading the email".) A right click on a row outside the selection selects its message, for the
//! menu's commands act on the selection; while that menu is open, the reading pane goes on
//! showing what it showed, and stays hidden when it was (`view.paneAutoHide`). A pane coming up
//! narrows the list and lays its rows out again, and egui closes a menu whose row isn't drawn
//! the same way: that took the first right click.
//!
//! The menu closed with that selection still in place (Escape, a click outside it, or a command
//! that leaves the selection as it is, as Mark as Read), the selection before it comes back,
//! with its wait to be marked read. One a command or a click changed (Delete, another row) stays.

use mailcraft_engine::Selection;
use mailcraft_model::Id;

use crate::MailApp;

/// The selection a right click's menu put aside, and the one it made.
pub(crate) struct Hold {
    /// The menu's popup: the hold lasts while it is open.
    popup: egui::Id,
    /// What the right click selected.
    made: Selection,
    before: Before,
}

#[derive(Clone)]
struct Before {
    sel: Selection,
    /// The message the reading pane showed.
    reading: Option<Id>,
    /// Its wait to be marked read (File › Options' seconds), started again when it comes back.
    waiting: Option<(Id, u64)>,
}

/// What is selected now, or what a menu already open put aside (a right click on another row
/// while it is open keeps the first selection to come back to).
fn before(app: &MailApp) -> Before {
    match &app.menu_hold {
        Some(hold) => hold.before.clone(),
        None => Before { sel: app.session.sel.clone(), reading: app.session.reading(), waiting: app.session.read_waiting() },
    }
}

/// A right click on a row outside the selection: `select` selects its message for the menu of
/// `resp`. False when it can't be selected (the menu then doesn't open).
pub(crate) fn select_for_menu(app: &mut MailApp, resp: &egui::Response, select: impl FnOnce(&mut MailApp) -> bool) -> bool {
    let before = before(app);
    if !select(app) {
        return false;
    }
    app.menu_hold = Some(Hold { popup: egui::Popup::default_response_id(resp), made: app.session.sel.clone(), before });
    true
}

/// While a right click's menu is open: the message the reading pane goes on showing and how
/// many messages were selected before it.
pub(crate) fn held(app: &MailApp) -> Option<(Option<Id>, usize)> {
    app.menu_hold.as_ref().map(|hold| (hold.before.reading, hold.before.sel.messages.len()))
}

/// The menu closed: the selection before it comes back while the menu's is still in place and
/// what it had is still in the mailbox. Each frame, and before a command the owner runs outside
/// the menu (a button of the reading pane acts on the message it shows).
pub(crate) fn settle(app: &mut MailApp) {
    let Some(hold) = &app.menu_hold else { return };
    if app.ctx.as_ref().is_some_and(|ctx| egui::Popup::is_id_open(ctx, hold.popup)) {
        return;
    }
    let Some(hold) = app.menu_hold.take() else { return };
    let sel = &app.session.sel;
    let unchanged = sel.messages == hold.made.messages && sel.focus_row == hold.made.focus_row && sel.whole == hold.made.whole;
    let there = hold.before.sel.messages.iter().all(|id| app.session.mailbox.message(*id).is_some());
    if unchanged && there {
        app.session.put_back_selection(hold.before.sel, hold.before.waiting);
    }
}
