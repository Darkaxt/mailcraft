// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Superscript and subscript: how far text is raised or lowered, and that its words stay words.

use crate::{MAX_RISE, parse};

/// The text, rise and size of every span of a message.
fn spans(html: &str) -> Vec<(String, i8, Option<u8>)> {
    parse(html).iter().flat_map(|b| &b.spans).map(|s| (s.text.clone(), s.rise, s.size)).collect()
}

fn rise(html: &str) -> i8 {
    parse(html).iter().flat_map(|b| &b.spans).last().map_or(0, |s| s.rise)
}

#[test]
fn nested_and_hostile_rises_are_bounded() {
    // The second is a share of the smaller text it stands in (10 pixels in a line of 13).
    assert_eq!(rise("a<sup>b<sup>c</sup></sup>"), 58);
    assert_eq!(rise("a<sup>b<sub>c</sub></sup>"), 18);
    assert_eq!(rise(&format!("a{}b", "<sup>".repeat(200))), MAX_RISE);
    assert_eq!(rise(&format!("a{}b", "<sub>".repeat(200))), -MAX_RISE);
    for value in ["99999px", "99999em", "99999%"] {
        assert_eq!(rise(&format!("a<span style='vertical-align:{value}'>b</span>")), MAX_RISE, "{value}");
        assert_eq!(rise(&format!("a<span style='vertical-align:-{value}'>b</span>")), -MAX_RISE, "{value}");
    }
}
