// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pictures written into pasted HTML as `data:` addresses, kept in the signature or the message they
//! are pasted into, where they stood in the text.

use serde_json::{Value, json};

use crate::{Session, sample};
use mailcraft_time::{Date, DateTime};

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn png() -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\nIHDR....".to_vec();
    v.resize(v.len() + 40, 7);
    v
}

fn data_uri(bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", mailcraft_charset::base64::STANDARD.encode(bytes))
}

/// What a copy of a logo above two lines of a signature writes.
fn copied(bytes: &[u8]) -> String {
    format!(
        "<img src=\"{}\" width=\"96\" alt=\"Lumen logo\"><br><span style=\"font-weight:bold;color:#1f6feb;\">Avery Quinn</span><br>Lumen Studio",
        data_uri(bytes)
    )
}

#[test]
fn a_logo_pasted_with_its_text_into_a_signature_is_kept_where_it_stood() {
    let mut s = session();
    run(&mut s, "signature.set", json!({"name": "Work", "text": ""}));
    run(&mut s, "signature.open", json!({"name": "Work"}));
    let out = run(&mut s, "edit.paste", json!({"html": copied(&png()), "text": "Avery Quinn\nLumen Studio"}));
    assert!(out.get("note").is_none(), "{out}");
    let e = s.signature_edit.as_ref().unwrap();
    let pictures = e.signature.pictures();
    assert_eq!(pictures.len(), 1, "{pictures:?}");
    assert_eq!((pictures[0].mime.as_str(), pictures[0].data.to_vec(), pictures[0].width), ("image/png", png(), Some(96)));
    assert_eq!(pictures[0].alt, "Lumen logo");
    // The picture is the first thing in the text, then the name, in bold and blue.
    let plain = e.body.plain();
    assert!(plain.starts_with(mailcraft_model::rich::OBJECT) && plain.contains("Avery Quinn") && plain.contains("Lumen Studio"), "{plain:?}");
    let at = plain.chars().position(|c| c == 'A').unwrap();
    let style = e.body.text().style_at(at);
    assert!(style.bold && style.color.as_deref() == Some("#1f6feb"), "{style:?}");
    // Saved, it is the signature's.
    run(&mut s, "signature.save", json!({}));
    assert_eq!(s.mailbox.signature("Work").unwrap().pictures().len(), 1);
}

#[test]
fn a_picture_that_does_not_fit_a_signature_is_left_out_and_the_text_is_pasted_and_it_is_said() {
    let mut s = session();
    run(&mut s, "signature.set", json!({"name": "Work", "text": ""}));
    run(&mut s, "signature.open", json!({"name": "Work"}));
    let mut big = png();
    big.resize(mailcraft_model::signature::MAX_PICTURE_BYTES + 1, 0);
    let out = run(&mut s, "edit.paste", json!({"html": copied(&big)}));
    assert!(out["note"].as_str().is_some_and(|n| n.contains("left out")), "{out}");
    let e = s.signature_edit.as_ref().unwrap();
    assert!(e.signature.pictures().is_empty() && e.body.plain().contains("Avery Quinn"), "{:?}", e.body.plain());
}
