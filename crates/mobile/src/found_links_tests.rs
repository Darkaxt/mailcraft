// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Addresses an HTML message has as ordinary text are links on the phone too (#3259). The people
//! and addresses are invented.

use crate::blocks::{BlockKindView, BlockView, MAX_NODES, Pictures, SpanView, views};

fn spans(blocks: &[BlockView]) -> Vec<&SpanView> {
    let mut out = Vec::new();
    for b in blocks {
        out.extend(&b.spans);
        if let BlockKindView::Table { table } = &b.kind {
            out.extend(table.rows.iter().flat_map(|r| &r.cells).flat_map(|c| spans(&c.blocks)));
        }
    }
    out
}

/// The spans that links add take no room of the words of a message at the phone's limit.
#[test]
fn links_leave_no_words_out_of_a_very_large_message() {
    // A block and a span each.
    let html = "<p>a <b>b</b> <i>c</i> <u>d</u> at a@example.org now</p>".repeat(MAX_NODES / 7);
    let mut blocks = mailcraft_html::parse(&html);
    let pictures = Pictures { has_part: &|_| false, width: 400, dark: false };
    let text = |views: &[BlockView]| spans(views).iter().map(|s| s.text.as_str()).collect::<String>();
    let before = text(&views(&blocks, &pictures));
    assert!(mailcraft_html::link_addresses(&mut blocks) > 0);
    let after = text(&views(&blocks, &pictures));
    assert!(after == before, "{} characters, {} before", after.len(), before.len());
}
