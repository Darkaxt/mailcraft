// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use mailcraft_ui_egui::MAX_PICTURE_SIDE as MAX_SIDE;

#[test]
fn a_picture_on_the_clipboard_is_kept_as_png() {
    let png = png(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert_eq!(super::png(2, 2, &[0; 8]), None);
    assert_eq!(super::png(0, 0, &[]), None);
    assert_eq!(super::png(MAX_SIDE + 1, 1, &[0; 4 * (MAX_SIDE + 1)]), None);
}

#[test]
fn fallback_html_is_reused_only_for_matching_text_and_cleared_on_mismatch() {
    let cached = FallbackHtml::default();
    cached.remember("A", "<b>A</b>");
    assert_eq!(cached.matching("A").as_deref(), Some("<b>A</b>"));
    assert_eq!(cached.matching("B"), None);
    assert_eq!(cached.matching("A"), None);
}

#[test]
fn native_html_offer_clears_cached_fallback_before_the_next_plain_text_match() {
    let cached = FallbackHtml::default();
    cached.remember("A", "<a href=\"https://old.example\"><b>A</b></a>");

    // Model observing a native HTML offer: it must invalidate the fallback, not merely
    // return the newly read HTML while leaving the old fallback available afterward.
    cached.clear();
    assert_eq!(cached.matching("A"), None);
}

#[test]
fn replacing_cached_fallback_html_replaces_the_old_offer() {
    let cached = FallbackHtml::default();
    cached.remember("A", "<b>A</b>");
    cached.remember("B", "<i>B</i>");
    assert_eq!(cached.matching("B").as_deref(), Some("<i>B</i>"));
    assert_eq!(cached.matching("A"), None);
}

/// The real clipboard of the machine the test runs on: HTML put there comes back, and its
/// text is there for programs that take text. Run by hand, in each kind of session
/// (`WAYLAND_DISPLAY` unset for X11): `cargo test -p mailcraft clipboard -- --ignored`.
#[test]
#[ignore = "uses the system's clipboard"]
fn html_goes_on_the_system_clipboard_and_comes_back() {
    let board = Board::default();
    board.put("<ul><li>one<ul><li>two</li></ul></li></ul>", "- one\n   - two").unwrap();
    // Another clipboard of this program reads it through the system.
    let other = Board::default();
    assert_eq!(other.html().as_deref(), Some("<ul><li>one<ul><li>two</li></ul></li></ul>"));
    let text = arboard::Clipboard::new().unwrap().get_text().unwrap();
    assert_eq!(text, "- one\n   - two");
    // Text alone on the clipboard: no HTML to paste.
    arboard::Clipboard::new().unwrap().set_text("plain").unwrap();
    assert_eq!(other.html(), None);
}
