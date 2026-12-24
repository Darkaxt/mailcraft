// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! (The fork, owner 2026-12-16: "I expected to right click and have the menu pop up without
//! loading the email".) A right click on a row outside the selection opens its menu and changes
//! nothing else: the selection, the reading pane (shown, or hidden while nothing is selected) and
//! what is being written stay as they are. A pane coming up narrowed the list and laid its rows
//! out again, and egui closes a menu whose row isn't drawn the same way: that took the first
//! right click.
//!
//! The menu's items work on the selection. While they are drawn, the row's message stands in for
//! it, so that what they offer and grey is the row's ([`target`], put back by [`end`] when they
//! are drawn); the item chosen selects the row first, as a click on it selects it ([`commit`],
//! from [`MailApp::run`]), and acts on it then.

use mailcraft_engine::Selection;
use mailcraft_engine::list::Row;
use mailcraft_model::Id;
use serde_json::json;

use crate::MailApp;

/// The row a menu is being drawn for, and the selection it stands in for meanwhile.
pub(crate) struct Target {
    id: Id,
    copy: u16,
    real: Selection,
}

/// Before a menu's items for `row` (outside the selection) are drawn: its message stands in for
/// the selection.
pub(crate) fn target(app: &mut MailApp, row: &Row) {
    end(app);
    let real = app.session.sel.clone();
    let at = Some((row.id, row.copy));
    let whole = if row.conversation() && row.under.is_none() { vec![row.id] } else { Vec::new() };
    let sel = &mut app.session.sel;
    (sel.messages, sel.focus_row, sel.anchor_row, sel.whole) = (vec![row.id], at, at, whole);
    app.menu_target = Some(Target { id: row.id, copy: row.copy, real });
}

/// After a menu's items are drawn: the selection back, when none was chosen.
pub(crate) fn end(app: &mut MailApp) {
    if let Some(target) = app.menu_target.take() {
        app.session.sel = target.real;
    }
}

/// An item of the menu chosen: the selection back as it was, then the row selected for the menu
/// (not read), as a click on it would select it. An error when it can't be (the message being
/// written can't be left): the item does nothing then.
pub(crate) fn commit(app: &mut MailApp) -> Result<(), String> {
    let Some(target) = app.menu_target.take() else { return Ok(()) };
    app.session.sel = target.real;
    app.run("mail.select", json!({"id": target.id, "copy": target.copy, "menu": true})).map(|_| ())
}
