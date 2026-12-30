// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The `<img>` tags a picture of the composer's text may stand for (`imgs.rs`, #2579): the ones
//! the reading of the text draws, and the ones it leaves out for their size alone, each with the
//! first `src`, `alt` and `width` and where its tag is; never one it leaves out otherwise.

use crate::text_imgs;

#[test]
fn hostile_runs_are_linear() {
    for s in [
        "<img src=\"cid:a@x\">".repeat(200_000),
        "<div hidden><img src=\"cid:a@x\">".repeat(100_000),
        "<template><img src=\"cid:a@x\">".repeat(100_000),
        "<img src=\"cid:a@x\" width=1>".repeat(150_000),
        "<img ".repeat(300_000),
        "<img src=\"".repeat(200_000),
    ] {
        let started = std::time::Instant::now();
        let imgs = text_imgs(&s);
        assert!(started.elapsed() < std::time::Duration::from_secs(10), "took {:?}", started.elapsed());
        assert!(imgs.len() <= s.len());
    }
}
