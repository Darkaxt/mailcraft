// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #3227: whether a GIF moves is told from its blocks, whatever a hostile file has in them.

use crate::reading::gif::moves;

/// A GIF of `frames` frames, each of one colour of its own, shown for `ms` each.
fn moving(w: u32, h: u32, frames: u8, ms: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut out);
        for n in 0..frames {
            let shade = 40 + n * 60;
            let picture = image::RgbaImage::from_pixel(w, h, image::Rgba([shade, 0, 255 - shade, 255]));
            encoder.encode_frame(image::Frame::from_parts(picture, 0, 0, image::Delay::from_numer_denom_ms(ms, 1))).unwrap();
        }
    }
    out
}

#[test]
fn a_damaged_gif_is_walked_without_harm() {
    let whole = moving(20, 10, 3, 100);
    for end in 0..whole.len() {
        let _ = moves(whole.get(..end).unwrap(), [20, 10]);
    }
    for at in 0..whole.len() {
        let mut bytes = whole.clone();
        bytes[at] ^= 0xff;
        let _ = moves(&bytes, [20, 10]);
    }
}
