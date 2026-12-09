// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #565: SVG pictures written into a message (`data:image/svg+xml,…`): taken as the drawing's
//! own bytes, base64 or percent-encoded, within the same caps as the others. Drawing it, with
//! nothing it refers to ever loaded, is the reading pane's (`ui-egui/src/reading/svg.rs`).

use crate::data_tests::{b64, img, pictures};
use crate::{BlockKind, images, parse};

const SVG: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='10'><rect width='20' height='10' fill='#2e8b57'/></svg>";

/// `text` with every byte that isn't a letter or a digit written as `%xx`, as mail programs write
/// an SVG into an address.
fn percent(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

#[test]
fn what_is_said_to_be_an_svg_must_be_one_and_the_other_way_round() {
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    for src in [
        // A drawing's type on bytes that are no drawing.
        format!("data:image/svg+xml;base64,{}", b64(png)),
        format!("data:image/svg+xml,{}", percent("<html><body><svg></svg></body></html>")),
        format!("data:image/svg+xml,{}", percent("just some words")),
        format!("data:image/svg+xml,{}", percent("<svgx/>")),
        "data:image/svg+xml,".to_string(),
        // Bad base64 or percent-encoding is no drawing either.
        "data:image/svg+xml;base64,PHN2Zy*+".to_string(),
        // A picture's type on a drawing.
        format!("data:image/png;base64,{}", b64(SVG.as_bytes())),
        format!("data:image/gif,{}", percent(SVG)),
        // Anything else that is text.
        format!("data:image/svg;base64,{}", b64(SVG.as_bytes())),
        format!("data:text/xml;base64,{}", b64(SVG.as_bytes())),
    ] {
        let shown = pictures(&img(&src));
        assert_eq!(shown.len(), 1, "{src}: a placeholder stands for it");
        assert!(shown[0].1.is_none(), "{src}");
    }
}

#[test]
fn a_drawing_in_the_html_itself_is_still_not_drawn() {
    // Only an `<img>` of a drawing is a picture: an `<svg>` element in the message is not drawn
    // (its words are read as they were before #565).
    let blocks = parse(&format!("<p>Before</p>{SVG}<svg><text>Drawn words</text></svg><p>After</p>"));
    assert!(images(&blocks).is_empty());
    assert!(blocks.iter().all(|b| !matches!(b.kind, BlockKind::Image { .. })));
}
