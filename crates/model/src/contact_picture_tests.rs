// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A contact's picture: only a picture's bytes within the cap are kept, and a mailbox file's is
//! read leniently, so that what isn't one leaves the contact as it was.

use super::{Contact, ContactPicture};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF";

#[test]
fn only_pictures_within_the_cap_are_kept() {
    assert_eq!(ContactPicture::new(PNG.to_vec()).map(|p| p.mime), Some("image/png".to_string()));
    assert_eq!(ContactPicture::new(JPEG.to_vec()).map(|p| p.mime), Some("image/jpeg".to_string()));
    assert_eq!(ContactPicture::new(b"GIF89a....".to_vec()).map(|p| p.vcard_type()), Some("GIF"));
    // Another kind, a damaged start, nothing at all.
    for junk in [&b""[..], b"\x89PN", b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>", b"PK\x03\x04", b"RIFF\0\0\0\0WEBPVP8 ", b"BM\0\0"] {
        assert!(ContactPicture::new(junk.to_vec()).is_none(), "{junk:?}");
    }
    // One byte past the cap.
    let mut large = PNG.to_vec();
    large.resize(ContactPicture::MAX_BYTES, 0);
    assert!(ContactPicture::new(large.clone()).is_some());
    large.push(0);
    assert!(ContactPicture::new(large).is_none());
}

#[test]
fn what_a_file_holds_in_its_place_that_is_no_picture_is_left_out() {
    let base64 = |bytes: &[u8]| mailcraft_charset::base64::STANDARD.encode(bytes);
    let too_large = base64(&[PNG, &vec![0u8; ContactPicture::MAX_BYTES]].concat());
    for picture in [
        "null".to_string(),
        "7".to_string(),
        r#""a string""#.to_string(),
        "[1,2,3]".to_string(),
        "{}".to_string(),
        r#"{"mime":"image/png"}"#.to_string(),
        r#"{"data":17}"#.to_string(),
        r#"{"data":"not base64 at all!"}"#.to_string(),
        format!(r#"{{"mime":"image/png","data":"{}"}}"#, base64(b"<svg/>")),
        format!(r#"{{"mime":"image/png","data":"{too_large}"}}"#),
    ] {
        let json = format!(r#"{{"id":3,"displayName":"Ada","picture":{picture},"title":"After"}}"#);
        let c: Contact = serde_json::from_str(&json).unwrap_or_else(|e| panic!("{picture}: {e}"));
        assert_eq!((c.picture, c.display_name.as_str(), c.title.as_str()), (None, "Ada", "After"), "{picture}");
    }
}
