// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A contact's picture on a card: read from every version's form when its bytes are a picture
//! within the cap, never fetched, written back as itself.

use mailcraft_model::{Contact, ContactPicture};

use crate::parse;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01\x01\0\0\x01\0\x01\0\0";

fn b64(bytes: &[u8]) -> String {
    mailcraft_charset::base64::STANDARD.encode(bytes)
}

/// The one contact of a card of `properties` in `version`.
fn card(version: &str, properties: &str) -> Contact {
    let got = parse(&format!("BEGIN:VCARD\r\nVERSION:{version}\r\nFN:Ada\r\n{properties}\r\nEND:VCARD\r\n"));
    assert_eq!(got.len(), 1, "{properties}");
    got.into_iter().next().unwrap()
}

fn picture(version: &str, properties: &str) -> Option<ContactPicture> {
    card(version, properties).picture
}

#[test]
fn an_address_is_never_fetched_nor_kept() {
    for photo in [
        "PHOTO;VALUE=uri:https://example.org/ada.jpg",
        "PHOTO;VALUE=URL;TYPE=JPEG:http://example.org/ada.jpg",
        "PHOTO:https://example.org/ada.jpg",
        "PHOTO:cid:ada@example.org",
        "PHOTO:file:///etc/passwd",
        "PHOTO:data:image/png,%89PNG%0D%0A%1A%0A",
    ] {
        let c = card("4.0", photo);
        assert_eq!((c.picture, c.display_name.as_str()), (None, "Ada"), "{photo}");
    }
}

#[test]
fn junk_and_oversized_photos_are_dropped_and_the_card_read_on() {
    let over = [PNG, &vec![0u8; ContactPicture::MAX_BYTES]].concat();
    for photo in [
        "PHOTO;ENCODING=b;TYPE=JPEG:".to_string(),
        "PHOTO;ENCODING=b;TYPE=JPEG:!!!!not base64!!!!".to_string(),
        format!("PHOTO;ENCODING=b;TYPE=JPEG:{}", b64(&JPEG[..2])),
        format!("PHOTO;ENCODING=b;TYPE=PNG:{}", b64(&over)),
        format!("PHOTO;ENCODING=b:{}", "A".repeat(3 << 20)),
        "PHOTO:data:".to_string(),
        "PHOTO:data:image/png;base64".to_string(),
        "PHOTO;ENCODING=QUOTED-PRINTABLE:=89PNG".to_string(),
    ] {
        let c = card("3.0", &format!("{photo}\r\nTITLE:After"));
        assert_eq!((c.picture.is_none(), c.title.as_str()), (true, "After"), "{}", photo.chars().take(60).collect::<String>());
    }
    // At the cap exactly, it is kept.
    let at = [PNG, &vec![0u8; ContactPicture::MAX_BYTES - PNG.len()]].concat();
    assert_eq!(picture("3.0", &format!("PHOTO;ENCODING=b;TYPE=PNG:{}", b64(&at))).map(|p| p.data.len()), Some(ContactPicture::MAX_BYTES));
}
