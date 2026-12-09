// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

fn png_header(width: u32, height: u32) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend_from_slice(&width.to_be_bytes());
    png.extend_from_slice(&height.to_be_bytes());
    png
}

#[test]
fn hostile_html_bytes_are_repaired_not_refused() {
    assert_eq!(decode_html(b""), "");
    assert_eq!(decode_html(b"\xFF\xFE\x3C"), "");
    assert_eq!(decode_html(b"\xFF\xFE"), "");
    assert!(decode_html(b"<p>\xFF\xFE</p>").contains('\u{FFFD}'));
}

#[test]
fn bytes_that_are_not_a_png_are_refused() {
    assert!(!png_fits(b""));
    assert!(!png_fits(b"\x89PNG\r\n\x1a\n"));
    assert!(!png_fits(b"GIF89a\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"));
    let mut wrong_chunk = png_header(2, 2);
    wrong_chunk[12..16].copy_from_slice(b"IDAT");
    assert!(!png_fits(&wrong_chunk));
    let mut huge = png_header(2, 2);
    huge.resize(MAX_PICTURE_BYTES + 1, 0);
    assert!(!png_fits(&huge));
}
