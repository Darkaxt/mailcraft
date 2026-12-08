// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The handwritten signature: drawn here from the account's font and name, as a PNG within the
//! signature picture limits, and drawn again when the name changes.

use std::sync::atomic::{AtomicUsize, Ordering};

use mailcraft_engine::Session;
use mailcraft_model::signature::MAX_PICTURE_BYTES;
use serde_json::json;

use super::{DRAWN_WIDTH, chosen_font, draw, keep_drawn_with};
use crate::font_index::FontIndex;
use crate::font_index::font_index_tests::FontsDir;
use crate::{MailApp, Services};

const NOW: i64 = 1_791_993_600;
const INTER: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

fn app() -> MailApp {
    let mut a = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    a.autosave = false;
    a
}

/// The face to draw with: Inter, which comes with MailCraft, so that every computer draws the same.
fn fonts(name: &str) -> (FontsDir, FontIndex) {
    let dir = FontsDir::new(name);
    dir.put("Inter-Regular.ttf", INTER);
    let index = dir.index();
    (dir, index)
}

fn decode(png: &[u8]) -> image::RgbaImage {
    image::load_from_memory_with_format(png, image::ImageFormat::Png).unwrap().to_rgba8()
}

#[test]
fn draws_a_transparent_png_400_wide() {
    let (_dir, index) = fonts("hand-draw");
    let face = index.face("inter", false).unwrap();
    let png = draw(face, "Avery Quinn").unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(png.len() <= MAX_PICTURE_BYTES);
    let img = decode(&png);
    assert_eq!(img.width(), DRAWN_WIDTH);
    assert!(img.height() > 16 && img.height() < 400, "{}", img.height());
    assert_eq!(img.get_pixel(0, 0).0[3], 0, "the ground is transparent");
    let ink = img.pixels().filter(|p| p.0[3] == 255).collect::<Vec<_>>();
    assert!(!ink.is_empty(), "something is drawn");
    assert!(ink.iter().all(|p| p.0[..3] == [0x1F, 0x3A, 0x93]), "in the ink's blue");
    assert!(draw(face, "   ").is_none(), "nothing to draw");
}

#[test]
fn no_font_draws_nothing() {
    assert_eq!(chosen_font(&FontIndex::default(), "Ink Free"), None);
    assert_eq!(chosen_font(&FontIndex::default(), ""), None);
    let (_dir, index) = fonts("hand-choose");
    assert_eq!(chosen_font(&index, "Inter").as_deref(), Some("Inter"));
    assert_eq!(chosen_font(&index, "Ink Free"), None, "neither it nor a handwriting font is installed");
}

#[test]
fn a_long_name_stays_within_the_picture_limits() {
    let (_dir, index) = fonts("hand-long");
    let face = index.face("inter", false).unwrap();
    if let Some(png) = draw(face, &"Avery Quinn ".repeat(17)[..200]) {
        assert!(png.len() <= MAX_PICTURE_BYTES);
        assert_eq!(decode(&png).width(), DRAWN_WIDTH);
    }
}

static DRAWN: AtomicUsize = AtomicUsize::new(0);

fn fake(_: &FontIndex, font: &str, name: &str) -> Option<Vec<u8>> {
    assert_eq!(font, "Inter");
    assert!(!name.is_empty());
    DRAWN.fetch_add(1, Ordering::SeqCst);
    Some(b"\x89PNG\r\n\x1a\nIHDR....".to_vec())
}

#[test]
fn a_changed_name_is_drawn_again() {
    let mut a = app();
    let ctx = egui::Context::default();
    let (_dir, index) = fonts("hand-again");
    crate::fonts::Store::use_index(&ctx, index);
    let account = a.session.mailbox.default_account().unwrap().id;
    let drawn = |a: &MailApp| a.session.mailbox.account(account).unwrap().writing.picture.as_ref().map(|p| p.drawn.clone());

    // No style and no picture: nothing is drawn.
    keep_drawn_with(&mut a, &ctx, fake, false);
    keep_drawn_with(&mut a, &ctx, fake, false);
    assert_eq!(DRAWN.load(Ordering::SeqCst), 0);
    assert_eq!(drawn(&a), None);

    a.run("account.writingStyle", json!({"account": account, "newMail": "letter", "font": "Inter"})).unwrap();
    keep_drawn_with(&mut a, &ctx, fake, false);
    keep_drawn_with(&mut a, &ctx, fake, false);
    assert_eq!(DRAWN.load(Ordering::SeqCst), 1);
    assert_eq!(drawn(&a).as_deref(), Some("Inter\nAvery Quinn"));
    // Nothing changed: not drawn again.
    keep_drawn_with(&mut a, &ctx, fake, false);
    assert_eq!(DRAWN.load(Ordering::SeqCst), 1);

    a.session.mailbox.account_mut(account).unwrap().display_name = "Avery J. Quinn".into();
    keep_drawn_with(&mut a, &ctx, fake, false);
    keep_drawn_with(&mut a, &ctx, fake, false);
    assert_eq!(DRAWN.load(Ordering::SeqCst), 2);
    assert_eq!(drawn(&a).as_deref(), Some("Inter\nAvery J. Quinn"));
}
