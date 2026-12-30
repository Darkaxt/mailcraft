// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Addresses written as ordinary text in an HTML message are links while it is read (#3259). The
//! people and addresses are invented.

use super::{Block, BlockKind, Span, link_addresses, parse};

/// The blocks of `html` as the reading pane has them.
fn read(html: &str) -> Vec<Block> {
    let mut blocks = parse(html);
    link_addresses(&mut blocks);
    blocks
}

/// Every span, in reading order, looking inside tables.
fn spans(blocks: &[Block]) -> Vec<&Span> {
    let mut out = Vec::new();
    for block in blocks {
        out.extend(&block.spans);
        if let BlockKind::Table(table) = &block.kind {
            for cell in table.rows.iter().flat_map(|r| &r.cells) {
                out.extend(spans(&cell.blocks));
            }
        }
    }
    out
}

/// Each link as its text (the spans side by side that lead to one place), its address and whether
/// MailCraft made it.
fn links(blocks: &[Block]) -> Vec<(String, String, bool)> {
    let mut out: Vec<(String, String, bool)> = Vec::new();
    let mut open = false;
    for span in spans(blocks) {
        match &span.link {
            Some(url) if open && out.last().is_some_and(|(_, to, found)| **to == **url && *found == span.found) => {
                if let Some((text, ..)) = out.last_mut() {
                    text.push_str(&span.text);
                }
            }
            Some(url) => out.push((span.text.clone(), url.to_string(), span.found)),
            None => {}
        }
        open = span.link.is_some();
    }
    out
}

/// The links MailCraft made in `html`: text and address.
fn found(html: &str) -> Vec<(String, String)> {
    links(&read(html)).into_iter().filter(|(.., found)| *found).map(|(text, url, _)| (text, url)).collect()
}

fn pair(text: &str, url: &str) -> (String, String) {
    (text.to_string(), url.to_string())
}

const ADA: &str = "mailto:ada.lovelace@example.org";

#[test]
fn hidden_text_neither_shows_nor_helps() {
    for (html, links) in [
        // The address is hidden, or a part of it that what is shown can't do without.
        ("<p>Hello<span style=\"display:none\">ada.lovelace@example.org</span></p>", vec![]),
        ("<p>ada.lovelace<span style=\"display:none\">@example.org</span> is away</p>", vec![]),
        ("<p>ada.lovelace@<span style=\"font-size:0\">example.org</span></p>", vec![]),
        ("<table border=1><tr><td>a</td><td style=\"visibility:hidden\">ada.lovelace@example.org</td></tr></table>", vec![]),
        // What is shown is what the link goes to, not what is hidden in it.
        (
            "<p>ada.lovelace@example.co<span style=\"display:none\"> , </span>m</p>",
            vec![pair("ada.lovelace@example.com", "mailto:ada.lovelace@example.com")],
        ),
        ("<p>https://example.org/<span hidden>parcel</span>a</p>", vec![pair("https://example.org/a", "https://example.org/a")]),
    ] {
        let blocks = read(html);
        assert_eq!(blocks.iter().map(Block::text).collect::<Vec<_>>(), parse(html).iter().map(Block::text).collect::<Vec<_>>());
        assert_eq!(found(html), links, "{html}");
    }
}

#[test]
fn only_what_the_safety_check_accepts_is_a_link() {
    for text in ["javascript:alert(1)", "file:///etc/passwd", "ftp://example.org", "https://", "www.a@.", "example.org", "\\\\server\\share", "ada@"]
    {
        assert!(found(&format!("<p>{text}</p>")).is_empty(), "{text}");
    }
}

/// An address that every letter gives another look names itself once a letter: what that repeats
/// stays a small multiple of the text.
#[test]
fn an_address_in_very_many_spans_does_not_multiply() {
    let address = format!("https://example.org/{}", "ab".repeat(1_000));
    let cut: String = address.chars().enumerate().map(|(i, c)| if i % 2 == 0 { format!("<b>{c}</b>") } else { c.to_string() }).collect();
    let html = format!("<p>{}</p>", format!("{cut} ").repeat(40));
    let mut blocks = parse(&html);
    link_addresses(&mut blocks);
    let repeated: usize = blocks[0].spans.iter().filter_map(|s| s.link.as_deref()).map(str::len).sum();
    assert!(repeated <= 2 * html.len() + 16 * 1024, "{repeated} from {}", html.len());
    // An ordinary address after them is still a link.
    assert_eq!(found(&format!("{html}<p>ada.lovelace@example.org</p>")).last(), Some(&pair("ada.lovelace@example.org", ADA)));
}

/// A sender's link whose text reads as an address, and whose own address is read as another, says
/// where it goes where links are written out.
#[test]
fn text_says_where_a_link_goes_when_its_text_does_not() {
    for (html, text) in [
        ("<a href=\"mailto:ada%41b@example.org\">ada%41b@example.org</a>", "ada%41b@example.org <mailto:ada%41b@example.org>"),
        ("<a href=\"mailto:ada#b@example.org\">ada#b@example.org</a>", "ada#b@example.org <mailto:ada#b@example.org>"),
        ("<a href=\"mailto:ada%2541b@example.org\">ada%41b@example.org</a>", "ada%41b@example.org"),
        ("<a href=\"mailto:o'brien@example.org\">o'brien@example.org</a>", "o'brien@example.org"),
        ("<a href=\"mailto:r&amp;d@example.org\">r&amp;d@example.org</a>", "r&d@example.org"),
        ("<a href=\"https://example.org/a%41\">https://example.org/a%41</a>", "https://example.org/a%41"),
    ] {
        assert_eq!(super::to_text(html), text);
    }
}
