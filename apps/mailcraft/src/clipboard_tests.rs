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
    assert_eq!(cached.matching("A", false).as_deref(), Some("<b>A</b>"));
    assert_eq!(cached.matching("B", false), None);
    assert_eq!(cached.matching("A", false), None);
}

#[test]
fn native_html_offer_clears_cached_fallback_before_the_next_plain_text_match() {
    let cached = FallbackHtml::default();
    cached.remember("A", "<a href=\"https://old.example\"><b>A</b></a>");

    // Model observing a native HTML offer: it must invalidate the fallback, not merely
    // return the newly read HTML while leaving the old fallback available afterward.
    cached.clear();
    assert_eq!(cached.matching("A", false), None);
}

#[test]
fn replacing_cached_fallback_html_replaces_the_old_offer() {
    let cached = FallbackHtml::default();
    cached.remember("A", "<b>A</b>");
    cached.remember("B", "<i>B</i>");
    assert_eq!(cached.matching("B", false).as_deref(), Some("<i>B</i>"));
    assert_eq!(cached.matching("A", false), None);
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

/// #3128: the table the rows go back into is the one still open where they were copied, with its
/// columns alone: not one closed again in an earlier cell, nor a caption, nor what a comment or an
/// attribute says.
#[test]
fn copied_rows_go_into_the_table_open_around_them_without_the_rest_of_it() {
    let copied = |before: &str| {
        html_of(&format!("Version:0.9\r\n<html><body>{before}<!--StartFragment--><tr><td>picked</td><td>too</td></tr><!--EndFragment--></table>"))
            .unwrap()
    };
    let rows = "<tr><td>picked</td><td>too</td></tr></table>";
    let nested = "<table border=0><col width=64><tr><td><table><col width=9><tr><td>in</td></tr></table></td></tr>";
    assert_eq!(copied(nested), format!("<table border=0><col width=64>{rows}"));
    assert_eq!(copied("<table><!-- <tr> --><col width=5>"), format!("<table><col width=5>{rows}"));
    assert_eq!(copied("<table title=\"a > <tr>\"><col width=5>"), format!("<table title=\"a > <tr>\"><col width=5>{rows}"));
    assert_eq!(
        copied("<table><caption>Not copied</caption><colgroup><col width=5></colgroup>"),
        format!("<table><colgroup><col width=5></colgroup>{rows}")
    );
    // The text of a script or a style sheet holds no tags.
    let script = "<table><script>const sample = '<table bgcolor=red></b>';</SCRIPT ><style>/*<tr>*/</style><col width=5>";
    assert_eq!(copied(script), format!("<table><col width=5>{rows}"));
    assert!(!copied("<table bgcolor=red><script><table>").contains("script"));
    // Nor is what a template holds part of the page, however deep.
    let template = "<table bgcolor=blue><template><table bgcolor=red><template><col width=9></template><tr></template><col width=5>";
    assert_eq!(copied(template), format!("<table bgcolor=blue><col width=5>{rows}"));
    // In SVG or MathML it is no template, and hides nothing.
    let drawing = "<svg><template></svg><math><template></math><svg/><table bgcolor=blue><col width=5>";
    assert_eq!(copied(drawing), format!("<table bgcolor=blue><col width=5>{rows}"));
    assert_eq!(copied("<svg/><template><table bgcolor=red></template><table bgcolor=blue>"), format!("<table bgcolor=blue>{rows}"));
    // One that never ends: the rows in a table of their own.
    for broken in ["<table", "<table title=\"x>", "<!-- <table>", "a < b"] {
        assert!(!copied(broken).contains("Version"), "{broken}");
    }
    // A name that only begins like a row's is no row.
    for other in ["<track src=x>", "<tr-x>a</tr-x>", "<thing>a</thing>", "<colour>a</colour>"] {
        assert_eq!(html_of(other).as_deref(), Some(other));
    }
    assert_eq!(html_of("<TR\n><td>a</td><td>b</td></TR>").as_deref(), Some("<table><TR\n><td>a</td><td>b</td></TR></table>"));
    // Rows as large as is taken aren't lost for want of room for the table around them.
    let most = format!("<td><td>{}", "x".repeat(MAX_HTML - 8));
    assert_eq!(html_of(&most).as_deref(), Some(most.as_str()));
}
