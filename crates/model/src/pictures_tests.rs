// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The checks a picture in a message passes.

use std::collections::HashSet;

use crate::pictures::*;

fn png(extra: usize) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.resize(8 + extra, 0);
    v
}

#[test]
fn the_kind_is_read_from_the_bytes_and_webp_is_one() {
    assert_eq!(picture_mime(&png(4)), Some("image/png"));
    assert_eq!(picture_mime(b"\xff\xd8\xff\xe0"), Some("image/jpeg"));
    assert_eq!(picture_mime(b"GIF89a...."), Some("image/gif"));
    assert_eq!(picture_mime(b"RIFF\x00\x00\x00\x00WEBPVP8 "), Some("image/webp"));
    assert_eq!(picture_mime(b"RIFF\x00\x00\x00\x00WAVEfmt "), None);
    assert_eq!(picture_mime(b"<svg xmlns='http://www.w3.org/2000/svg'/>"), None);
    assert_eq!(picture_mime(b""), None);
}

#[test]
fn what_is_not_a_picture_or_is_too_big_or_too_many_is_refused() {
    let (mut list, mut seq, mut held) = (Vec::new(), 0, HashSet::new());
    assert!(add(&mut list, &mut seq, &held, "x.png", b"not a picture".to_vec(), None, None).is_err());
    assert!(add(&mut list, &mut seq, &held, "big.png", png(MAX_PICTURE_BYTES), None, None).is_err());
    for _ in 0..MAX_PICTURES {
        let id = add(&mut list, &mut seq, &held, "p.png", png(8), None, None).unwrap();
        held.insert(id);
    }
    assert!(add(&mut list, &mut seq, &held, "p.png", png(8), None, None).is_err(), "the count is capped");
    assert!(list.len() == MAX_PICTURES && list.iter().all(|p| p.id >= FIRST_ID));
    // Together too: four at the size cap fill the total, a fifth does not fit.
    let (mut list, mut seq, mut held) = (Vec::new(), 0, HashSet::new());
    for _ in 0..4 {
        let id = add(&mut list, &mut seq, &held, "a.png", png(MAX_PICTURE_BYTES - 8), None, None).unwrap();
        held.insert(id);
    }
    assert_eq!(list.iter().map(|p| p.data.len()).sum::<usize>(), MAX_PICTURES_BYTES);
    assert!(add(&mut list, &mut seq, &held, "c.png", png(100), None, None).is_err(), "the total is capped");
}

#[test]
fn a_picture_handed_back_is_checked_as_a_new_one() {
    let none = vec![];
    assert!(take(&none, FIRST_ID, "a.png", png(8), "", None).is_some());
    assert!(take(&none, 3, "a.png", png(8), "", None).is_none(), "not a message picture's id");
    assert!(take(&none, FIRST_ID, "a.png", b"junk".to_vec(), "", None).is_none());
    let kept = vec![take(&none, FIRST_ID, "a.png", png(8), "", None).unwrap()];
    assert!(take(&kept, FIRST_ID, "b.png", png(8), "", None).is_none(), "ids are unique");
}
