// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #601: pictures behind a box (`background="…"`, `background-image` and the rest).

use crate::bg::BgCss;
use crate::style::Css;
use crate::{BgPicture, BlockKind, bg_pictures, parse, quotable};

/// The pictures behind the boxes of `html`, in reading order.
fn backs(html: &str) -> Vec<BgPicture> {
    bg_pictures(&parse(html)).into_iter().cloned().collect()
}

fn srcs(html: &str) -> Vec<String> {
    backs(html).into_iter().map(|b| b.src).collect()
}

fn bg(style: &str) -> BgCss {
    Css::parse(style).bg
}

/// Every way a box can be given a picture from the web, on a table, a cell, a block and the body.
const WEB: [&str; 14] = [
    "<table background=\"https://t.example/a.png\"><tr><td>x</td><td>y</td></tr></table>",
    "<table style=\"background-image:url(http://t.example/a.png)\"><tr><td>x</td><td>y</td></tr></table>",
    "<table><tr><td background=\"http://t.example/a.png\">x</td><td>y</td></tr></table>",
    "<table><tr><td style=\"background:#fff url('https://t.example/a.png') repeat-x\">x</td><td>y</td></tr></table>",
    "<table><tr><td background=\"//t.example/a.png\">x</td><td>y</td></tr></table>",
    "<table><tr><td background=\"HTTPS://t.example/a.png\">x</td></tr></table>",
    "<table><tr><td background=\"https://t.example/a.png\"></td></tr></table>",
    "<table><tr><td style=\"background-image:url(https://t.example/a.png)\" width=600 height=300>&nbsp;</td></tr></table>",
    "<table border=1><tr><td background=\"https://t.example/a.png\"></td><td></td></tr></table>",
    "<div style=\"background-image:url(https://t.example/a.png);padding:8px\">Inside</div>",
    "<div style=\"background:url(https://t.example/a.png)\">Inside</div>",
    "<body background=\"https://t.example/a.png\"><p>Inside</p></body>",
    "<body style=\"background-image:url(https://t.example/a.png)\"><p>Inside</p></body>",
    "<style>.m{background:#003 url(https://t.example/a.png) no-repeat}</style><table><tr><td class=\"m\">x</td><td>y</td></tr></table><div class=\"m\">z</div>",
];

#[test]
fn a_picture_on_the_web_is_never_kept_behind_a_box() {
    for html in WEB {
        let blocks = parse(html);
        assert!(bg_pictures(&blocks).is_empty(), "{html}");
        // (Nothing of the address is anywhere in the result.)
        assert!(!format!("{blocks:?}").contains("t.example"), "{html}");
    }
    // The attribute does not fall back to the web when the style names none, and a picture in
    // the message beside one on the web is the only one kept.
    assert!(srcs("<table><tr><td background=\"https://t.example/a.png\" style=\"background-image:none\">x</td><td>y</td></tr></table>").is_empty());
    assert_eq!(
        srcs(
            "<table background=\"https://t.example/a.png\"><tr><td background=\"cid:a\">x</td><td background=\"https://t.example/b.png\">y</td></tr></table>"
        ),
        ["cid:a"]
    );
    // A block with only such a picture is no box: it is as it would be without.
    let blocks = parse("<div style=\"background-image:url(https://t.example/a.png)\">Inside</div>");
    assert!(blocks.iter().all(|b| !matches!(b.kind, BlockKind::Table(_))), "{blocks:?}");
}

#[test]
fn only_a_picture_that_may_be_shown_is_kept() {
    for bad in ["javascript:alert(1)", "file:///etc/passwd", "x.png", "/images/x.png", "mailto:a@example.org", "about:blank", "java\nscript:x"] {
        let attribute = format!("<table><tr><td background=\"{bad}\">x</td><td>y</td></tr></table>");
        let style = format!("<table><tr><td style=\"background-image:url('{bad}')\">x</td><td>y</td></tr></table>");
        assert!(srcs(&attribute).is_empty() && srcs(&style).is_empty(), "{bad}");
    }
    // Not on a paragraph, a row or a picture, which have no such attribute.
    assert!(srcs("<p background=\"cid:a\">x</p><table><tr background=\"cid:b\"><td>x</td><td>y</td></tr></table>").is_empty());
}

#[test]
fn a_reply_carries_no_picture_behind_a_box() {
    let quoted = quotable("<table background=\"cid:a@t.example\"><tr><td style=\"background-image:url(cid:b@t.example)\">x</td></tr></table>");
    assert!(!quoted.contains("t.example"), "{quoted}");
}

#[test]
fn a_picture_that_may_not_be_shown_makes_no_box_on_a_line() {
    for bad in ["x.png", "javascript:alert(1)"] {
        let html = format!(
            "<div><span style=\"display:inline-block;background-image:url({bad})\">A</span> <span style=\"display:inline-block\">B</span></div>"
        );
        let blocks = parse(&html);
        assert!(!blocks.iter().any(|b| matches!(&b.kind, BlockKind::Table(t) if t.inline)), "{bad}: {blocks:?}");
    }
}
