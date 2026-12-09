// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A text block is sent in pieces the phone can draw: no piece past [`MAX_BLOCK_CHARS`], every
//! character kept in order (#1966).

use mailcraft_html::{Block, BlockKind, Span};

use crate::blocks::{BlockView, MAX_BLOCK_CHARS, Pictures, views};

fn of(blocks: &[Block]) -> Vec<BlockView> {
    views(blocks, &Pictures { has_part: &|_| false, width: 400, dark: false })
}

fn paragraph(text: &str) -> Block {
    Block::new(BlockKind::Paragraph, vec![Span::plain(text)])
}

fn chars(v: &BlockView) -> usize {
    v.spans.iter().map(|s| s.text.chars().count()).sum()
}

/// What is left of the text when every space and line break is taken out: what must survive.
fn ink(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn ink_of(views: &[BlockView]) -> String {
    views.iter().flat_map(|v| &v.spans).map(|s| ink(&s.text)).collect()
}

#[test]
fn a_block_of_the_most_characters_goes_whole_and_one_more_goes_in_two() {
    let whole = "a".repeat(MAX_BLOCK_CHARS);
    assert_eq!(of(&[paragraph(&whole)]).len(), 1);
    let more = format!("{whole}b");
    let views = of(&[paragraph(&more)]);
    assert_eq!(views.len(), 2);
    assert_eq!(ink_of(&views), more);
}

#[test]
fn a_hostile_body_of_a_million_characters_is_sent_whole_in_as_few_blocks_as_it_needs() {
    let text = "w".repeat(1_000_000);
    let views = of(&[paragraph(&text)]);
    // Counted, not timed: each piece is as full as it may be, so the work is one pass.
    assert_eq!(views.len(), 1_000_000 / MAX_BLOCK_CHARS);
    assert!(views.iter().all(|v| chars(v) <= MAX_BLOCK_CHARS));
    assert_eq!(ink_of(&views).len(), text.len());
}

/// The text of each block of [`of`] `text` once its first `before` characters are `a`s.
fn cut_after(before: usize, rest: &str) -> Vec<String> {
    let text = format!("{}{rest}", "a".repeat(before));
    of(&[paragraph(&text)]).iter().map(|v| v.spans.iter().map(|s| s.text.as_str()).collect()).collect()
}

#[test]
fn a_cut_between_characters_keeps_each_letter_whole() {
    // Each cut would fall inside the letter after 3,999 `a`s: a family joined by ZWJs, an `e` with
    // its accent, a heart with its emoji selector, a flag of two regional indicators, a skin tone.
    for letter in ["👨\u{200D}👩\u{200D}👧", "e\u{301}", "❤\u{FE0F}", "🇬🇧", "👋🏽", "ש\u{5B8}"] {
        let texts = cut_after(MAX_BLOCK_CHARS - 1, &format!("{letter}{}", "b".repeat(10)));
        assert_eq!(texts.len(), 2, "{letter:?}");
        assert!(
            texts.get(1).is_some_and(|t| t.starts_with(letter)),
            "{letter:?} was cut: {:?}",
            texts.get(1).map(|t| t.chars().take(4).collect::<String>())
        );
    }
    // Two flags side by side: the cut may fall between them, never inside one.
    let texts = cut_after(MAX_BLOCK_CHARS - 2, "🇬🇧🇫🇷bbbb");
    assert!(texts.get(1).is_some_and(|t| t.starts_with("🇫🇷")), "{:?}", texts.get(1));
}

fn texts(views: &[BlockView]) -> Vec<String> {
    views.iter().map(|v| v.spans.iter().map(|s| s.text.as_str()).collect()).collect()
}
