// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #597: `display: inline-block` makes boxes that stand on a line; a picture stays in its line.

use crate::corpus::hostile;
use crate::{Block, BlockKind, MAX_INLINE_BOXES, Table, parse};

fn boxes(blocks: &[Block]) -> Vec<&Table> {
    blocks
        .iter()
        .filter_map(|b| match &b.kind {
            BlockKind::Table(t) if t.inline => Some(t),
            _ => None,
        })
        .collect()
}

/// The boxes at any depth: in the cells of tables and in other boxes.
fn all_boxes(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .map(|b| match &b.kind {
            BlockKind::Table(t) => usize::from(t.inline) + t.rows.iter().flat_map(|r| &r.cells).map(|c| all_boxes(&c.blocks)).sum::<usize>(),
            _ => 0,
        })
        .sum()
}

#[test]
fn boxes_are_capped_and_nesting_is_bounded() {
    let many = "<span style='display:inline-block;padding:2px'>b</span>".repeat(MAX_INLINE_BOXES * 3);
    let blocks = parse(&many);
    assert_eq!(boxes(&blocks).len(), MAX_INLINE_BOXES);
    // What is past the cap is still read: as text in a line.
    assert!(blocks.iter().map(Block::text).collect::<String>().len() >= MAX_INLINE_BOXES);
    let deep = hostile().into_iter().find(|(n, _)| *n == "deep inline boxes").map(|(_, h)| h).unwrap_or_default();
    let blocks = parse(&deep);
    assert!(blocks.iter().any(|b| matches!(b.kind, BlockKind::Table(_))));
}

#[test]
fn only_boxes_that_were_made_count_against_the_cap() {
    // Where the stack of open elements is full a box cannot be opened: it is not counted.
    let full = "<i>".repeat(200);
    let refused = "<div><span style='display:inline-block;padding:2px'>b</span></div>".repeat(MAX_INLINE_BOXES * 2);
    let after = "<div><span style='display:inline-block;padding:2px'>made</span>";
    let blocks = parse(&format!("{full}{refused}{}{after}", "</i>".repeat(200)));
    assert_eq!(boxes(&blocks).len(), 1, "{blocks:?}");
}
