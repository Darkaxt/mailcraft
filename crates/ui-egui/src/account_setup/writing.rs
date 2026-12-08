// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Account Settings › Writing style: the style new mail starts in, the handwriting font its
//! signature is drawn in (with the drawing itself to look at) and the closing. Saved on Save
//! through `account.writingStyle`.

use egui::Ui;
use mailcraft_model::Account;
use mailcraft_model::writing_style::{DEFAULT_CLOSING, MAX_CLOSING, WritingStyle};
use serde_json::{Value, json};

use super::{caption, field, note};
use crate::forms::kit::Pass;
use crate::handwriting;

/// What the account's writing style is: the style key ("" for none), the font ("" for the first
/// handwriting font installed) and the closing ("" for "Kind regards,").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Prefs {
    pub new_mail: String,
    pub font: String,
    pub closing: String,
}

/// The section's state: the settings as they were and as the page has them now, and the drawing
/// shown for the font and the name (drawn again when either changes).
pub(crate) struct Writing {
    pub was: Prefs,
    pub now: Prefs,
    preview: Option<(String, Option<egui::TextureHandle>)>,
}

impl Writing {
    pub(crate) fn of(a: &Account) -> Writing {
        let w = &a.writing;
        let prefs = Prefs { new_mail: w.new_mail.clone(), font: w.font.clone(), closing: w.closing.clone() };
        Writing { was: prefs.clone(), now: prefs, preview: None }
    }

    pub(crate) fn changed(&self) -> bool {
        self.was != self.now
    }

    /// The command that saves what changed, when something did.
    pub(crate) fn command(&self, account: mailcraft_model::Id) -> Option<(&'static str, Value)> {
        let now = &self.now;
        self.changed().then(|| {
            ("account.writingStyle", json!({"account": account, "newMail": now.new_mail, "font": now.font.trim(), "closing": now.closing.trim()}))
        })
    }

    /// Saved: what the page has is what the account has.
    pub(crate) fn saved(&mut self) {
        self.was = self.now.clone();
    }

    pub(crate) fn show(&mut self, ui: &mut Ui, pass: &mut Pass, styles: &[WritingStyle], name: &str) {
        let t = pass.t;
        caption(ui, tl!("Writing style for new mail"), &t);
        let shown = |key: &str| -> String {
            if key.is_empty() {
                tl!("None").to_string()
            } else {
                styles
                    .iter()
                    .find(|s| s.key == key)
                    .map_or_else(|| key.to_string(), |s| crate::writing_style_ui::shown_name(&s.key, &s.name).to_string())
            }
        };
        egui::ComboBox::from_id_salt(("account", "writing", "newMail")).width(220.0).selected_text(shown(&self.now.new_mail)).show_ui(ui, |ui| {
            for key in std::iter::once("").chain(styles.iter().map(|s| s.key.as_str())) {
                if ui.selectable_label(self.now.new_mail == key, shown(key)).clicked() {
                    self.now.new_mail = key.to_string();
                }
            }
        });
        note(ui, tl!("New mail starts laid out in it. Replies and forwards start without one."), t.text_dim);

        caption(ui, tl!("Handwriting font"), &t);
        let Some(index) = crate::fonts::index(ui.ctx()) else {
            crate::fonts::ask(ui.ctx());
            note(ui, tl!("Looking for the fonts installed on this computer…"), t.text_dim);
            self.closing(ui, pass);
            return;
        };
        let mut fonts: Vec<String> = Vec::new();
        for family in index.names() {
            let lower = family.to_lowercase();
            if index.script(&lower) && !fonts.iter().any(|f| f.eq_ignore_ascii_case(family)) {
                fonts.push(family.to_string());
            }
        }
        let chosen = handwriting::chosen_font(&index, &self.now.font);
        if fonts.is_empty() && chosen.is_none() {
            note(ui, tl!("No handwriting font is installed"), t.text_dim);
        } else {
            let automatic = tl!("The first one installed");
            let label = if self.now.font.trim().is_empty() { automatic.to_string() } else { self.now.font.clone() };
            egui::ComboBox::from_id_salt(("account", "writing", "font")).width(220.0).selected_text(label).show_ui(ui, |ui| {
                if ui.selectable_label(self.now.font.trim().is_empty(), automatic).clicked() {
                    self.now.font = String::new();
                }
                for font in &fonts {
                    if ui.selectable_label(self.now.font.eq_ignore_ascii_case(font), font.as_str()).clicked() {
                        self.now.font = font.clone();
                    }
                }
            });
            if let Some(font) = &chosen {
                let key = handwriting_key(font, name);
                if self.preview.as_ref().is_none_or(|(drawn, _)| *drawn != key) {
                    let picture = index
                        .face(&font.to_lowercase(), false)
                        .and_then(|face| handwriting::draw(face, name))
                        .and_then(|png| texture(ui.ctx(), &png));
                    self.preview = Some((key, picture));
                }
                match self.preview.as_ref().and_then(|(_, picture)| picture.as_ref()) {
                    Some(picture) => {
                        let size = picture.size_vec2() / 2.0;
                        ui.add(egui::Image::new((picture.id(), size)));
                    }
                    None => note(ui, tl!("Type your name above to see your handwritten signature"), t.text_dim),
                }
            }
        }
        self.closing(ui, pass);
    }

    fn closing(&mut self, ui: &mut Ui, pass: &mut Pass) {
        field(ui, pass, "closing", tl!("Closing"), &mut self.now.closing, DEFAULT_CLOSING, MAX_CLOSING);
    }
}

fn handwriting_key(font: &str, name: &str) -> String {
    mailcraft_model::writing_style::drawn_key(font, name.trim())
}

/// The drawing as a texture to show at half its size, as the message shows it.
fn texture(ctx: &egui::Context, png: &[u8]) -> Option<egui::TextureHandle> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    Some(ctx.load_texture("account-handwriting", color, egui::TextureOptions::LINEAR))
}
