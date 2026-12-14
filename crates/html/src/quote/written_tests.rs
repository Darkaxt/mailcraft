// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #602: the pictures written into a message (`data:`) under a reply or forward. Each one the
//! reading pane would show is handed over to be sent as a part of its own and is referred to by
//! its Content-ID; anything else is left out, as before. The pictures are invented.

use super::*;
use crate::{MAX_DATA_PICTURES, Picture};

// The test PNG and base64 are the ones the `data:` tests use.
use crate::data_tests::{PNG, b64};

fn png() -> String {
    format!("data:image/png;base64,{}", b64(&PNG))
}

/// `html` quoted, each picture handed over named `p<n>`; the pictures as they were handed over.
fn quoted(html: &str) -> (String, Vec<(String, Picture)>) {
    let mut handed = Vec::new();
    let out = quotable_with_pictures(
        html,
        &mut |mime: &str, picture: &Picture| {
            handed.push((mime.to_string(), picture.clone()));
            Some(format!("p{}@mailcraft.invalid", handed.len()))
        },
        &[Env::default()],
    );
    (out, handed)
}

#[test]
fn signature_descriptions_survive_cleaning_without_changing_quoted_mail() {
    let html = format!("<img src=\"{}\" alt=\"Studio &amp; partners\"><div hidden><img src=\"{}\" alt=\"Hidden description\"></div>", png(), png());
    let mut carried = 0;
    let clean = signature_html(
        &html,
        Some(&mut |_, _| {
            carried += 1;
            Some("logo@signature.example".to_string())
        }),
    );
    assert_eq!(carried, 1);
    assert_eq!(clean, "<img src=\"cid:logo@signature.example\" alt=\"Studio &amp; partners\">");
    assert_eq!(signature_html(&clean, None), clean);
    assert_eq!(signature_html(&format!("<html><head><title>Ignored</title></head><body>{clean}</body></html>"), None), clean);
    assert_eq!(crate::to_text(&clean).trim(), "[Studio & partners]");
    assert!(!quotable(&clean).contains("Studio"));
    assert!(!quoted(&html).0.contains("Studio"));
}

#[test]
fn a_picture_written_into_the_message_is_carried_as_a_part_of_its_own() {
    let (out, handed) = quoted(&format!("<p>Before</p><img src=\"{}\" alt=\"Chart\" width=\"40\"><p>After</p>", png()));
    assert_eq!(out, "<p>Before</p><img src=\"cid:p1@mailcraft.invalid\" width=\"40\"><p>After</p>");
    assert_eq!(handed.len(), 1);
    assert_eq!((handed[0].0.as_str(), handed[0].1.to_vec()), ("image/png", PNG.to_vec()));
    // Its type is read from the address in any letter case, with the breaks a program puts in it.
    let (out, handed) = quoted(&format!("<img src=\"DATA:Image/PNG;Base64,\r\n{}\">", b64(&PNG)));
    assert_eq!((out.as_str(), handed.len()), ("<img src=\"cid:p1@mailcraft.invalid\">", 1));
    // Each of the four kinds, by its own bytes.
    for (kind, bytes) in [
        ("image/jpeg", vec![0xff, 0xd8, 0xff, 0xe0, 0, 0]),
        ("image/gif", b"GIF89a\x01\x00".to_vec()),
        ("image/webp", b"RIFF\x00\x00\x00\x00WEBPVP8 ".to_vec()),
    ] {
        let (out, handed) = quoted(&format!("<img src=\"data:{kind};base64,{}\">", b64(&bytes)));
        assert_eq!(out, "<img src=\"cid:p1@mailcraft.invalid\">", "{kind}");
        assert_eq!((handed[0].0.as_str(), handed[0].1.to_vec()), (kind, bytes), "{kind}");
    }
}

#[test]
fn what_is_not_a_picture_or_was_hidden_is_left_out_and_never_handed_over() {
    let not_png = format!("data:image/png;base64,{}", b64(b"<html><script>x()</script></html>"));
    let svg = format!("data:image/svg+xml;base64,{}", b64(b"<svg onload=\"x()\"/>"));
    for gone in [
        format!("<img src=\"{not_png}\">"),
        format!("<img src=\"{svg}\">"),
        "<img src=\"data:text/html,<script>x()</script>\">".to_string(),
        "<img src=\"data:image/png,%89PNG\">".to_string(),
        "<img src=\"data:image/png;base64,***\">".to_string(),
        "<img src=\"data:\">".to_string(),
        format!("<img src=\"{}\" style=\"display:none\">", png()),
        format!("<img src=\"{}\" hidden>", png()),
        format!("<div style=\"display:none\"><img src=\"{}\"></div>", png()),
        format!("<style>.x{{display:none}}</style><img class=\"x\" src=\"{}\">", png()),
        format!("<script><img src=\"{}\"></script>", png()),
    ] {
        let (out, handed) = quoted(&gone);
        assert!(!out.contains("<img") && !out.to_ascii_lowercase().contains("data:"), "{gone}: {out}");
        assert!(handed.is_empty(), "{gone}");
    }
    // Nor anywhere but a picture's address: a link or a background is no picture.
    let (out, handed) = quoted(&format!("<a href=\"{0}\">x</a><td background=\"{0}\">y</td><p style=\"background:url({0})\">z</p>", png()));
    assert!(!out.contains("data:") && handed.is_empty(), "{out}");
}

#[test]
fn hostile_input_never_panics() {
    for html in [
        "<img src=\"data:image/png;base64,",
        "<img src=data:image/png;base64,iVBORw0KGgo",
        "<img src=\"data:image/png;base64,iVBORw0KGgo=====AAAA\">",
        "<img src=\"data:image/png;;;;base64,\u{0}\">",
        "<img src=\"data:image/pngé;base64,é\">",
        "<img\u{0} src=\"data:image/gif;base64,R0lGODlh\">",
        "<body><img src=\"data:image/gif;base64,R0lGODlh\"></body><img src=\"data:image/gif;base64,R0lGODlh\">",
    ] {
        let _ = quoted(html);
    }
}

proptest::proptest! {
    #[test]
    fn any_input_is_quoted_without_panicking(html in "(<img src=\"data:image/(png|gif);base64,[A-Za-z0-9+/=\r\n]{0,40}\">|<[a-z]{1,4}>|[a-z <>\"=]{0,10}){0,12}") {
        let (out, handed) = quoted(&html);
        proptest::prop_assert!(!out.to_ascii_lowercase().contains("src=\"data:"));
        proptest::prop_assert!(handed.len() <= MAX_DATA_PICTURES);
    }
}

#[test]
fn an_svg_drawing_is_shown_in_the_reading_pane_but_never_handed_over() {
    // #565: the reading pane draws a drawing written into the message, but a reply hands over
    // only the four kinds of pixels, whichever way the drawing is written.
    let drawing = b"<?xml version='1.0'?><svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'><rect width='8' height='8'/></svg>";
    let escaped: String = drawing.iter().map(|b| format!("%{b:02X}")).collect();
    for svg in [
        format!("data:image/svg+xml;base64,{}", b64(drawing)),
        format!("data:image/svg+xml;charset=utf-8;base64,{}", b64(drawing)),
        format!("data:image/svg+xml,{escaped}"),
        "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'/>".to_string(),
    ] {
        let (out, handed) = quoted(&format!("<p>Before</p><img src=\"{svg}\" alt=\"Chart\"><p>After</p>"));
        assert_eq!(out, "<p>Before</p><p>After</p>", "{svg}");
        assert!(handed.is_empty(), "{svg}");
        // Next to a PNG, only the PNG goes.
        let (out, handed) = quoted(&format!("<img src=\"{svg}\"><img src=\"{}\">", png()));
        assert_eq!(out, "<img src=\"cid:p1@mailcraft.invalid\">", "{svg}");
        assert_eq!((handed.len(), handed[0].0.as_str()), (1, "image/png"), "{svg}");
    }
}
