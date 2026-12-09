// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Reading a draft's HTML back with its pictures takes time linear in the HTML (AU3-22): a
//! picture tag that never closes is looked through once, not again from every `<img` after it.

use std::time::{Duration, Instant};

use mailcraft_mime_model::rich::{from_html, from_html_with_pictures};
use proptest::prelude::*;

fn time_of(read: impl Fn()) -> Duration {
    let start = Instant::now();
    read();
    start.elapsed()
}

#[test]
fn unclosed_picture_tags_read_in_linear_time() {
    let html = "<img \"".repeat(2 * 1024 * 1024 / 6);
    let best = |read: &dyn Fn()| (0..3).map(|_| time_of(read)).min().unwrap_or_default();
    let base = best(&|| {
        let _ = from_html(&html);
    });
    let pictures = best(&|| {
        let _ = from_html_with_pictures(&html, &mut |_| Some(1));
    });
    let floor = Duration::from_millis(100);
    assert!(pictures <= base.max(floor) * 10, "with pictures {pictures:?}, without {base:?}: not linear");
}
