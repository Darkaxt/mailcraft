// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The downloads and the sender-picture rules' facts, with hostile input and no network: every
//! address here is one the downloader refuses before it connects.

use crate::CoreError;
use crate::pictures::{PictureStop, fetch_picture, fetch_sender_picture, picture_accepted};

#[test]
fn a_download_refuses_what_is_not_the_public_web() {
    for url in [
        "",
        "   ",
        "ftp://example.org/x.png",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:image/png;base64,AAAA",
        "http://user:pass@93.184.216.34/x.png",
        "http://127.0.0.1:1/x.png",
        "http://localhost/x.png",
        "http://[::1]/x.png",
        "http://10.0.0.1/x.png",
        "http://192.168.1.1/x.png",
        "http://169.254.169.254/latest/meta-data",
        "http://[::ffff:127.0.0.1]/x.png",
        "https://\0/x.png",
    ] {
        assert!(fetch_picture(url.to_string(), PictureStop::new()).is_err(), "{url:?}");
    }
    let long = format!("https://93.184.216.34/{}", "a".repeat(20_000));
    assert!(matches!(fetch_picture(long, PictureStop::new()), Err(CoreError::BadRequest { .. })));
    assert!(fetch_picture("\u{202e}\u{0}é".repeat(5_000), PictureStop::new()).is_err());
}

#[test]
fn a_sender_picture_is_asked_of_the_three_places_only() {
    for url in ["", "https://example.org/avatar.png", "http://gravatar.com/avatar/x", "https://gravatar.com.evil.example/x", "http://127.0.0.1/"] {
        assert!(matches!(fetch_sender_picture(url.to_string()), Err(CoreError::BadRequest { .. })), "{url:?}");
    }
    // A place it may ask, on a private address, is refused by the downloader (no network is used).
    assert!(fetch_sender_picture("https://gravatar.com@127.0.0.1/avatar/x".to_string()).is_err());
}

#[test]
fn what_may_be_shown_is_decided_by_its_own_bytes() {
    let png = b"\x89PNG\r\n\x1a\n....".to_vec();
    let ico = b"\0\0\x01\0\x01\0....".to_vec();
    let empty_ico = b"\0\0\x01\0\0\0....".to_vec();
    assert!(picture_accepted(png.clone(), false) && picture_accepted(png, true));
    assert!(picture_accepted(vec![0xFF, 0xD8, 0xFF, 0xE0], false));
    assert!(picture_accepted(b"GIF89a..".to_vec(), false));
    assert!(picture_accepted(b"RIFF\0\0\0\0WEBPVP8 ".to_vec(), false));
    // An ICO is a sender's picture only, and only with a picture in it.
    assert!(!picture_accepted(ico.clone(), false) && picture_accepted(ico, true));
    assert!(!picture_accepted(empty_ico, true));
    for hostile in [vec![], vec![0], b"RIFF".to_vec(), b"RIFF\0\0\0\0WEB".to_vec(), b"\0\0\x01\0".to_vec(), b"<html>".to_vec()] {
        assert!(!picture_accepted(hostile.clone(), false) && !picture_accepted(hostile, true));
    }
}
