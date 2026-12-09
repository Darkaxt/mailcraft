// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The system's fallback faces behind the interface's fonts (#217, #452).

use std::path::PathBuf;

use egui::FontFamily;

use super::{SystemFont, font_definitions_with, is_font};

/// A font that is certainly one: the bundled Inter, standing in for a system's face.
const A_FONT: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

/// Text in the scripts the bundled fonts lack: Chinese and Hebrew.
const OTHER_SCRIPTS: &str = "Inbox 斯洛文尼亚发票 שלום";

/// A folder to stand in for a system's fonts folders, removed when dropped.
struct FontsDir(PathBuf);

impl FontsDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mailcraft-fallback-fonts-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        FontsDir(dir)
    }
    fn put(&self, file: &str, bytes: &[u8]) {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    fn dirs(&self) -> Vec<PathBuf> {
        vec![self.0.clone()]
    }
}

impl Drop for FontsDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `face` as the one face of a collection (`ttcf`): the collection's header, then the face with
/// its tables' offsets counted from the start of the collection.
fn collection(face: &[u8]) -> Vec<u8> {
    let mut out = b"ttcf".to_vec();
    out.extend(0x0001_0000u32.to_be_bytes());
    out.extend(1u32.to_be_bytes());
    out.extend(16u32.to_be_bytes());
    let mut face = face.to_vec();
    let tables = usize::from(u16::from_be_bytes([face[4], face[5]]));
    for i in 0..tables {
        let at = 12 + i * 16 + 8;
        let offset = u32::from_be_bytes(face[at..at + 4].try_into().unwrap()) + 16;
        face[at..at + 4].copy_from_slice(&offset.to_be_bytes());
    }
    out.extend(face);
    out
}

/// A context with `fonts` and the fallback faces of `system`, as the window has them.
fn context(fonts: egui::FontDefinitions, system: &SystemFont) -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_fonts(fonts);
    ctx.set_font_providers(super::fallback_providers(system));
    ctx
}

/// Lay out text of other scripts in every family `fonts` has, with the fallback faces of `system`:
/// egui panics on font data it cannot open.
fn draws(fonts: egui::FontDefinitions, system: &SystemFont) {
    let families: Vec<FontFamily> = fonts.families.keys().cloned().collect();
    let ctx = context(fonts, system);
    ctx.run_ui(egui::RawInput::default(), |_| {}).drop_without_applying_deltas();
    ctx.run_ui(egui::RawInput::default(), |ui| {
        for family in &families {
            let font = egui::FontId::new(12.0, family.clone());
            let width = ui.painter().layout_no_wrap(OTHER_SCRIPTS.to_string(), font, egui::Color32::WHITE).size().x;
            assert!(width > 20.0);
        }
    })
    .drop_without_applying_deltas();
}

/// A fallback face found in a fonts folder, however deep and however its name is cased, changes
/// none of the families: it is read only when text needs a letter no other font has, and egui
/// puts it behind every other font then, so that what those draw doesn't change.
#[test]
fn a_fallback_face_is_read_only_when_a_letter_needs_it() {
    let dir = FontsDir::new("behind");
    dir.put("noto/georgian/Georgian-Face.TTF", NOTO_GEORGIAN);
    let system = SystemFont::none().with_fallbacks_from(&dir.dirs(), &[&["missing.ttf", "georgian-face.ttf"]]);
    assert_eq!(system.fallback_count(), 1);
    assert!(!system.is_present(), "a fallback face is not the interface's own font");
    let fonts = font_definitions_with(&system);
    assert_eq!(fonts.families, font_definitions_with(&SystemFont::none()).families);
    assert!(!fonts.font_data.keys().any(|name| name.starts_with("SystemFallback")));
    // Text the other fonts draw leaves it on the disk.
    let ctx = context(fonts.clone(), &system);
    ctx.run_ui(egui::RawInput::default(), |ui| {
        let _ = ui.painter().layout_no_wrap("Inbox 3 Ελλάδα".into(), egui::FontId::proportional(12.0), egui::Color32::WHITE);
    })
    .drop_without_applying_deltas();
    assert_eq!(system.fallbacks_in_memory(), 0);
    // A letter only it has reads it, and every family draws that letter.
    assert!(has_glyphs(fonts, &system, &GEORGIAN));
    assert_eq!(system.fallbacks_in_memory(), 1);
}

/// Only what a face covers is kept from the start: the letters, as ranges, and none it lacks.
#[test]
fn a_fallback_face_knows_its_letters() {
    let ranges = super::coverage(NOTO_GEORGIAN);
    assert!(ranges.windows(2).all(|w| w[0].1 < w[1].0), "in order, apart: {ranges:?}");
    let face = super::LazyFace::new(PathBuf::from("unused.ttf"), 0, NOTO_GEORGIAN);
    assert!(GEORGIAN.iter().chain(&MTAVRULI).all(|c| face.covers(*c)));
    assert!(!face.covers('斯'));
    assert!(!face.covers('\u{10ffff}'));
    assert!(super::coverage(b"not a font").is_empty());
}

/// A face too big, or a file that isn't a font, is passed over for the next face of its script,
/// and with none left the fonts are as they are without a fallback; never a panic.
#[test]
fn a_face_too_big_or_not_a_font_is_passed_over() {
    let dir = FontsDir::new("passed-over");
    dir.put("text.ttf", b"This is not a font, whatever it is called.");
    dir.put("empty.ttf", b"");
    dir.put("big.ttc", &collection(A_FONT));
    dir.put("good.ttf", A_FONT);
    std::fs::create_dir_all(dir.0.join("folder.ttf")).unwrap();
    let cap = A_FONT.len() as u64;
    let group: &[&str] = &["folder.ttf", "text.ttf", "empty.ttf", "big.ttc", "good.ttf"];
    let system = SystemFont::none().with_fallbacks_capped(&dir.dirs(), &[group], cap);
    assert_eq!(system.fallback_count(), 1);
    draws(font_definitions_with(&system), &system);

    let none_good: &[&str] = &["folder.ttf", "text.ttf", "empty.ttf", "big.ttc"];
    let system = SystemFont::none().with_fallbacks_capped(&dir.dirs(), &[none_good], cap);
    assert_eq!(system.fallback_count(), 0);
    assert!(super::fallback_providers(&system).is_empty());
    draws(font_definitions_with(&system), &system);

    // Folders that aren't there.
    let missing = vec![dir.0.join("no-such-folder"), PathBuf::new()];
    assert_eq!(SystemFont::none().with_fallbacks_from(&missing, &[group]).fallback_count(), 0);
}

/// Whether every family of `fonts`, with the fallback faces of `system`, has a glyph (not an empty
/// box) for each of `chars`.
fn has_glyphs(fonts: egui::FontDefinitions, system: &SystemFont, chars: &[char]) -> bool {
    let families: Vec<FontFamily> = fonts.families.keys().cloned().collect();
    let ctx = context(fonts, system);
    ctx.run_ui(egui::RawInput::default(), |_| {}).drop_without_applying_deltas();
    let mut all = true;
    ctx.run_ui(egui::RawInput::default(), |ui| {
        for family in &families {
            let font = egui::FontId::new(12.0, family.clone());
            all &= chars.iter().all(|c| ui.fonts_mut(|f| f.has_glyph(&font, *c)));
        }
    })
    .drop_without_applying_deltas();
    all
}

/// Noto Sans Georgian, which the browser build fetches (#1010): Mkhedruli and Mtavruli.
const NOTO_GEORGIAN: &[u8] = include_bytes!("../../../assets/fonts/NotoSansGeorgian-Regular.ttf");

/// "Georgia" in lower case and in capitals (Mtavruli, as the Launcher writes a heading).
const GEORGIAN: [char; 6] = ['ს', 'ა', 'ქ', 'ა', 'რ', 'თ'];
const MTAVRULI: [char; 4] = ['Ს', 'Ა', 'Ქ', 'Რ'];

/// A collection that says it holds more faces than the file has room for is refused: egui's font
/// reader finds no first face in it and egui panicked on it at every start (#217, review).
#[test]
fn a_collection_with_too_many_faces_is_refused() {
    let ttc = collection(A_FONT);
    let too_many = [&ttc[..8], &1_000_000u32.to_be_bytes(), &ttc[12..]].concat();
    assert!(!is_font(&too_many));
    // Room for the places of two faces, and only one there.
    let two = [&ttc[..8], &2u32.to_be_bytes(), &ttc[12..16]].concat();
    assert!(!is_font(&two));
    assert!(!is_font(&ttc[..20]), "cut off after its header");
    // A single face whose table directory runs past the end of the file.
    let mut directory_too_long = A_FONT.to_vec();
    directory_too_long[4..6].copy_from_slice(&u16::MAX.to_be_bytes());
    assert!(!is_font(&directory_too_long));
    assert!(!is_font(&A_FONT[..12]));

    // In the system's fonts folder, under the name of the face wanted: left out, never a panic.
    let dir = FontsDir::new("too-many");
    dir.put("NotoSansCJK-Regular.ttc", &too_many);
    dir.put("NotoSansHebrew-Regular.ttf", &directory_too_long);
    let groups: &[&[&str]] = &[&["NotoSansCJK-Regular.ttc"], &["NotoSansHebrew-Regular.ttf"]];
    let system = SystemFont::none().with_fallbacks_from(&dir.dirs(), groups);
    assert_eq!(system.fallback_count(), 0);
    draws(font_definitions_with(&system), &system);
    // Nor as the system's own interface font.
    dir.put("segoeui.ttf", &too_many);
    let system = SystemFont::from_dir(&dir.0);
    assert!(!system.is_present());
    draws(font_definitions_with(&system), &system);
}

/// #1870: with the interface in Japanese, the Japanese face goes in front of the system's fallback
/// faces in every family (the first of which may be a Chinese face), after everything else; out of
/// Japanese it is taken out again, and the fonts are as they were. Faces given after the first
/// frame (a message's fonts) stay.
#[test]
fn the_japanese_face_goes_in_front_of_the_fallbacks_only_in_japanese() {
    let dir = FontsDir::new("japanese-order");
    dir.put("chinese.ttc", &collection(A_FONT));
    let system = SystemFont::none().with_fallbacks_from(&dir.dirs(), &[&["chinese.ttc"]]);
    let mut fonts = font_definitions_with(&system);
    fonts.font_data.insert("AMessage".into(), std::sync::Arc::new(egui::FontData::from_static(A_FONT)));
    fonts.families.insert(FontFamily::Name("font-a-message".into()), vec!["AMessage".into(), "SystemFallback0".into()]);
    // (The fork's provider gives egui a fallback's data when it is first needed: here, at once.)
    fonts.font_data.insert("SystemFallback0".into(), std::sync::Arc::new(egui::FontData::from_static(A_FONT)));
    let before = fonts.clone();
    let face = std::sync::Arc::new(egui::FontData::from_static(A_FONT));
    assert!(super::prefer_japanese(&mut fonts, Some(&face), true));
    assert!(fonts.font_data.contains_key(super::JAPANESE_FACE));
    for (family, faces) in &fonts.families {
        let japanese = faces.iter().position(|n| n == super::JAPANESE_FACE).expect("the Japanese face");
        // The fork's fallbacks come from a font provider, behind every family's own faces: a family
        // that names none yet takes the Japanese face last, in front of where they will go.
        let chinese = faces.iter().position(|n| n == "SystemFallback0").unwrap_or(faces.len());
        assert_eq!(japanese + 1, chinese, "{family:?}");
        assert_eq!(faces.iter().filter(|n| *n == super::JAPANESE_FACE).count(), 1, "{family:?}");
    }
    // Asked again, nothing changes and it is not put in twice.
    assert!(!super::prefer_japanese(&mut fonts, Some(&face), true));
    assert!(fonts.families.values().all(|faces| faces.iter().filter(|n| *n == super::JAPANESE_FACE).count() == 1));
    draws(fonts.clone(), &system);
    // Out of Japanese, the fonts are as they were, the face gone too.
    assert!(super::prefer_japanese(&mut fonts, Some(&face), false));
    assert_eq!(fonts.families, before.families);
    assert!(!fonts.font_data.contains_key(super::JAPANESE_FACE));
    assert_eq!(fonts.font_data.keys().collect::<Vec<_>>(), before.font_data.keys().collect::<Vec<_>>());
    assert!(!super::prefer_japanese(&mut fonts, None, false), "nothing to take out");
    // Where the system has no Japanese face, nothing changes.
    assert!(!super::prefer_japanese(&mut fonts, None, true));
    assert_eq!(fonts.families, before.families);
}
