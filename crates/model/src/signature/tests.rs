// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use proptest::prelude::*;

use super::*;
use crate::rich::{Built, Format, OBJECT};

/// The smallest PNG signature there is, and some bytes after it.
fn png(extra: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.resize(8 + extra, 7);
    bytes
}

#[test]
fn a_plain_signature_of_an_earlier_version_opens_as_rich_text() {
    let sig: Signature = serde_json::from_str(r#"{"name": "Standard", "text": "Avery Quinn\nLumen Studio"}"#).unwrap();
    assert_eq!((sig.name.as_str(), sig.plain().as_str(), sig.pictures().len()), ("Standard", "Avery Quinn\nLumen Studio", 0));
    assert!(!sig.body().has_formatting());
}

#[test]
fn a_rich_signature_with_pictures_round_trips_and_keeps_its_words_for_earlier_versions() {
    let mut sig = Signature::plain_text("Work", "Avery Quinn\nLumen Studio");
    let mut body = sig.body().clone();
    body.format(0, 11, &Format::Color(Some("#1F6FEB".into()))).unwrap();
    body.format(0, 11, &Format::Font(Some(Built::Georgia.font()))).unwrap();
    sig.set_body(body).unwrap();
    let logo = sig.add_picture("lumen-logo.png", png(100), None, Some(0)).unwrap();
    let badge = sig.add_picture("badge.gif", b"GIF89a....".to_vec(), Some("Certified"), None).unwrap();
    sig.set_picture(logo, Some(Some(900)), None).unwrap();
    sig.layout = Layout::PictureLeft;
    let json = serde_json::to_value(&sig).unwrap();
    // An earlier version reads `name` and `text`, and finds the words there.
    assert_eq!(json["text"], "[lumen logo]Avery Quinn\nLumen Studio[Certified]");
    let back: Signature = serde_json::from_value(json).unwrap();
    assert_eq!(back, sig);
    let p = back.picture(logo).unwrap();
    assert_eq!((p.mime.as_str(), p.width, p.alt.as_str()), ("image/png", Some(MAX_WIDTH), "lumen logo"));
    assert_eq!(back.picture(badge).unwrap().mime, "image/gif");
    assert_eq!(back.body().text().chars().filter(|c| *c == OBJECT).count(), 2);
    assert_eq!(back.body().style_at(3).color.as_deref(), Some("#1f6feb"));
}

#[test]
fn only_pictures_by_their_own_bytes_and_within_the_caps_are_taken() {
    let mut sig = Signature::plain_text("S", "x");
    // WebP, and something calling itself a PNG.
    for bytes in [b"RIFF\x04\0\0\0WEBPVP8 ".to_vec(), b"not a picture.png".to_vec()] {
        assert!(sig.add_picture("a.png", bytes, None, None).unwrap_err().to_string().contains("PNG, JPEG or GIF"));
    }
    assert!(sig.add_picture("big.png", png(MAX_PICTURE_BYTES), None, None).unwrap_err().to_string().contains("256 KB"));
    sig.add_picture("a.png", png(MAX_PICTURE_BYTES - 8), None, None).unwrap();
    sig.add_picture("b.png", png(MAX_PICTURE_BYTES - 8), None, None).unwrap();
    assert!(sig.add_picture("c.png", png(1), None, None).unwrap_err().to_string().contains("512 KB together"));
    let mut many = Signature::plain_text("M", "x");
    for n in 0..MAX_PICTURES {
        many.add_picture(&format!("{n}.png"), png(10), None, None).unwrap();
    }
    assert!(many.add_picture("one-more.png", png(10), None, None).unwrap_err().to_string().contains("at most 10"));
    assert!(sig.add_picture("ok.png", png(1), None, None).is_err() && sig.pictures().len() == 2);
}

#[test]
fn junk_in_a_signature_never_stops_the_mailbox_opening() {
    for json in [
        r#"{"name": 5}"#,
        r#"{"name": "S", "body": "nonsense", "pictures": 7, "layout": "sideways", "details": []}"#,
        r#"{"name": "S", "pictures": [{"id": 1, "data": "!!!"}, 4, null]}"#,
    ] {
        // Either it opens (cleaned) or the field is refused; never a panic.
        let _ = serde_json::from_str::<Signature>(json);
    }
    let sig: Signature = serde_json::from_str(r#"{"name": "S", "body": "nonsense", "layout": "sideways", "details": []}"#).unwrap();
    assert_eq!((sig.layout, sig.plain().as_str()), (Layout::Inline, ""));
}

#[test]
fn an_html_signature_keeps_its_html_as_written_and_its_words_for_earlier_versions() {
    let mut sig = Signature::plain_text("Work", "Avery Quinn");
    let html = r#"<table><tr><td><img src="https://logo.example/l.png" alt="Lumen"></td><td><b>Avery Quinn</b></td></tr></table>"#;
    sig.set_html(Some(html.to_string())).unwrap();
    let json = serde_json::to_value(&sig).unwrap();
    assert_eq!((json["html"].as_str(), json["text"].as_str()), (Some(html), Some("Avery Quinn")));
    let back: Signature = serde_json::from_value(json).unwrap();
    assert_eq!(back, sig);
    // A rich one again keeps its text; a rich one writes no `html`.
    sig.set_html(None).unwrap();
    assert!(serde_json::to_value(&sig).unwrap().get("html").is_none());
    assert_eq!(sig.plain(), "Avery Quinn");
}

proptest! {}
