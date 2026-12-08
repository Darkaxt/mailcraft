// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Writing styles in the window: the composer's Style menu (Message › Include), and the styles
//! read from the styles folder beside MailCraft's settings (`styles/*.toml`, through the host's
//! [`crate::Services::read_styles`]).

use egui::{Color32, Ui, vec2};
use mailcraft_model::writing_style::LETTER;
use serde_json::json;

use crate::MailApp;

/// How long a look at the styles folder holds while the Style menu stays open, in seconds.
const LOOK_AGAIN: f64 = 2.0;

/// When the styles folder was last read: `None` before the first look.
#[derive(Clone, Copy, Default)]
struct Looked(Option<f64>);

fn looked_id() -> egui::Id {
    egui::Id::unique("mailcraft-writing-styles-read")
}

/// Read the styles folder again through the host, when it has one: at once the first time, and
/// then no more than every [`LOOK_AGAIN`] seconds while `again` (the Style menu is open), so that
/// a file put there shows without a restart.
pub(crate) fn reload(app: &mut MailApp, ctx: &egui::Context, again: bool) {
    let now = ctx.input(|i| i.time);
    let Looked(last) = ctx.data(|d| d.get_temp::<Looked>(looked_id())).unwrap_or_default();
    let due = match last {
        None => true,
        Some(at) => again && now - at >= LOOK_AGAIN,
    };
    if !due {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(looked_id(), Looked(Some(now))));
    if let Some(read) = &app.services.read_styles {
        let files = read();
        app.session.set_styles(&files);
    }
}

/// Whether the Style menu can be opened: a new message is being written (not a reply or a
/// forward, which start without a style).
pub(crate) fn usable(app: &MailApp) -> bool {
    app.session.compose.as_ref().is_some_and(mailcraft_engine::cmd::compose_style::styleable)
}

/// What a menu calls a style: Letter in the interface's language, a file's style by its own name.
pub(crate) fn shown_name<'a>(key: &str, name: &'a str) -> &'a str {
    if key == LETTER { tl!("Letter") } else { name }
}

/// The Style menu: None, then every style there is, the one in use checked.
pub(crate) fn menu(ui: &mut Ui, app: &mut MailApp) {
    reload(app, ui.ctx(), true);
    let current = app.session.compose.as_ref().and_then(|c| c.style.as_ref()).map(|s| s.key.clone()).unwrap_or_default();
    let styles: Vec<(String, String)> = app.session.styles.iter().map(|s| (s.key.clone(), s.name.clone())).collect();
    let none = std::iter::once((String::new(), tl!("None").to_string()));
    for (key, name) in none.chain(styles.iter().map(|(key, name)| (key.clone(), shown_name(key, name).to_string()))) {
        let checked = key == current;
        let mark = egui::RichText::new("✓");
        let mark = if checked { mark } else { mark.color(Color32::TRANSPARENT) };
        let resp = ui.add(egui::Button::new((mark, name.as_str())).selected(checked).min_size(vec2(190.0, 0.0)));
        if resp.clicked() {
            if let Err(e) = app.run("compose.style", json!({"value": key})) {
                log::warn!("couldn't lay the message out in a style: {e}");
            }
            ui.close();
        }
    }
}

#[cfg(test)]
#[path = "writing_style_ui_tests.rs"]
mod writing_style_ui_tests;
