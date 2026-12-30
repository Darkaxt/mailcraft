// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The handwritten signature a writing style signs with: the account's name drawn in a
//! handwriting font installed here, as a PNG the engine keeps on the account
//! (`account.handwriting`). Drawn on this computer, again whenever the font or the name changes.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use mailcraft_model::signature::MAX_PICTURE_BYTES;
use mailcraft_model::writing_style::{HAND_FONTS, drawn_key};
use mailcraft_model::{AccountKind, Id};
use serde_json::{Value, json};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

use crate::MailApp;
use crate::font_index::{Face, FontIndex};

/// How wide the picture is drawn: twice the 200 px it is shown at, for sharp ink.
pub const DRAWN_WIDTH: u32 = 400;
/// Room around the ink.
const MARGIN: f32 = 8.0;
/// The size the outlines are read at before they are scaled to fit.
const READ_SIZE: f32 = 100.0;
/// The largest a short name is drawn: its letters no taller than a 120 px font.
const MOST_SCALE: f32 = 1.2;
/// The ink: a fountain pen's blue.
const INK: (u8, u8, u8) = (0x1F, 0x3A, 0x93);

/// The handwriting font to draw in: `wanted` when it is installed, else the first installed of
/// [`HAND_FONTS`]. `None` when none is.
pub fn chosen_font(index: &FontIndex, wanted: &str) -> Option<String> {
    let wanted = wanted.trim();
    if !wanted.is_empty() && index.has(&wanted.to_lowercase()) {
        return Some(wanted.to_string());
    }
    HAND_FONTS.iter().find(|f| index.has(&f.to_lowercase())).map(|f| (*f).to_string())
}

/// Path commands from a glyph's outline, moved along the line and turned the right way up.
struct Pen<'a> {
    path: &'a mut PathBuilder,
    x: f32,
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(x + self.x, -y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(x + self.x, -y);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.path.quad_to(cx0 + self.x, -cy0, x + self.x, -y);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.path.cubic_to(cx0 + self.x, -cy0, cx1 + self.x, -cy1, x + self.x, -y);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

/// `text` drawn in `face` as a PNG [`DRAWN_WIDTH`] wide on a transparent ground, its height the
/// ink's and a margin. `None` when there is nothing to draw, the face can't be read, or the
/// picture would be over [`MAX_PICTURE_BYTES`].
pub fn draw(face: &Face, text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let bytes = std::fs::read(&*face.path).ok()?;
    let font = FontRef::from_index(&bytes, face.index).ok()?;
    let size = Size::new(READ_SIZE);
    let outlines = font.outline_glyphs();
    let metrics = font.glyph_metrics(size, LocationRef::default());
    let charmap = font.charmap();
    let mut path = PathBuilder::new();
    let mut x = 0.0_f32;
    for c in text.chars() {
        let Some(gid) = charmap.map(c) else { continue };
        if let Some(glyph) = outlines.get(gid) {
            let mut pen = Pen { path: &mut path, x };
            // A glyph that can't be drawn leaves only its advance.
            let _ = glyph.draw(DrawSettings::unhinted(size, LocationRef::default()), &mut pen);
        }
        x += metrics.advance_width(gid).unwrap_or(0.0);
    }
    let path = path.finish()?;
    let bounds = path.bounds();
    if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return None;
    }
    let scale = ((DRAWN_WIDTH as f32 - 2.0 * MARGIN) / bounds.width()).min(MOST_SCALE);
    let height = (bounds.height() * scale + 2.0 * MARGIN).ceil();
    if !(1.0..=4096.0).contains(&height) {
        return None;
    }
    let mut pixmap = Pixmap::new(DRAWN_WIDTH, height as u32)?;
    let mut paint = Paint::default();
    paint.set_color_rgba8(INK.0, INK.1, INK.2, 255);
    paint.anti_alias = true;
    let at = Transform::from_row(scale, 0.0, 0.0, scale, MARGIN - bounds.left() * scale, MARGIN - bounds.top() * scale);
    pixmap.fill_path(&path, &paint, FillRule::Winding, at, None);
    let png = pixmap.encode_png().ok()?;
    (png.len() <= MAX_PICTURE_BYTES).then_some(png)
}

/// Draws a name in a font, as [`draw`] does: what [`keep_drawn`] is given, so that tests can
/// count what is drawn.
pub type Drawer = fn(&FontIndex, &str, &str) -> Option<Vec<u8>>;

fn draw_in(index: &FontIndex, font: &str, name: &str) -> Option<Vec<u8>> {
    draw(index.face(&font.to_lowercase(), false)?, name)
}

/// What has been asked to be drawn, and what has come back.
struct Drawing {
    /// The account's `drawn` key last asked for: asked once, whatever comes back.
    asked: HashMap<Id, String>,
    send: Sender<(Id, String, Option<Vec<u8>>)>,
    done: Receiver<(Id, String, Option<Vec<u8>>)>,
}

impl Default for Drawing {
    fn default() -> Self {
        let (send, done) = channel();
        Drawing { asked: HashMap::new(), send, done }
    }
}

fn state(ctx: &egui::Context) -> Arc<Mutex<Drawing>> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Drawing>>>(egui::Id::unique("mailcraft-handwriting")).clone())
}

/// Keeps each account's handwritten signature drawn from its font and name: an account that
/// starts new mail in a style, or has a picture already, gets it drawn again when the font or its
/// name changes. The drawing is done on a thread; comparing two strings is all a frame costs.
pub fn keep_drawn(app: &mut MailApp, ctx: &egui::Context) {
    keep_drawn_with(app, ctx, draw_in, cfg!(not(target_arch = "wasm32")));
}

/// [`keep_drawn`], drawing with `drawer`, on a thread when `threaded`.
pub fn keep_drawn_with(app: &mut MailApp, ctx: &egui::Context, drawer: Drawer, threaded: bool) {
    // (The fork, owner 2026-12-15.) Also the account of a message being written in a style: its
    // picture is drawn the first time a style is chosen, not only for a default style.
    let styled = app.session.compose.as_ref().filter(|c| c.style.is_some()).map(|c| c.account);
    let wants: Vec<(Id, String, String, Option<String>)> = app
        .session
        .mailbox
        .account_rows()
        .into_iter()
        .filter(|a| a.kind != AccountKind::Unknown && (!a.writing.new_mail.is_empty() || a.writing.picture.is_some() || styled == Some(a.id)))
        .map(|a| (a.id, a.writing.font.clone(), a.display_name.trim().to_string(), a.writing.picture.as_ref().map(|p| p.drawn.clone())))
        .collect();
    let drawing = state(ctx);
    let mut drawing = drawing.lock().unwrap_or_else(|e| e.into_inner());
    // What has come back since the last frame.
    while let Ok((account, drawn, png)) = drawing.done.try_recv() {
        // A drawing overtaken by another change waits for the newer one.
        if drawing.asked.get(&account) != Some(&drawn) {
            continue;
        }
        let data = png.map_or(Value::Null, |png| Value::String(mailcraft_charset::base64::STANDARD.encode(png)));
        if let Err(e) = app.run("account.handwriting", json!({"account": account, "data": data, "drawn": drawn})) {
            log::warn!("couldn't keep the handwritten signature: {e}");
        }
    }
    if wants.is_empty() {
        return;
    }
    let Some(index) = crate::fonts::index(ctx) else {
        crate::fonts::ask(ctx);
        return;
    };
    for (account, font, name, stored) in wants {
        let font = chosen_font(&index, &font).unwrap_or_default();
        let key = drawn_key(&font, &name);
        if stored.as_deref() == Some(key.as_str()) || drawing.asked.get(&account) == Some(&key) {
            continue;
        }
        drawing.asked.insert(account, key.clone());
        let send = drawing.send.clone();
        let index = index.clone();
        let job = move || {
            let png = if font.is_empty() { None } else { drawer(&index, &font, &name) };
            let _ = send.send((account, key, png));
        };
        if threaded {
            let ctx = ctx.clone();
            let started = std::thread::Builder::new().name("handwriting".into()).spawn(move || {
                job();
                ctx.request_repaint();
            });
            if let Err(e) = started {
                log::warn!("couldn't start drawing the handwritten signature: {e}");
            }
        } else {
            job();
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
#[path = "handwriting_tests.rs"]
mod handwriting_tests;
