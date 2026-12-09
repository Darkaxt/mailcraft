// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The composer's table read (`parse_text_with_tables`) gives its grid only where it shows
//! nothing the reading pane's read leaves out.

use super::*;

fn own(link: &str) -> Option<String> {
    Some(link.to_string())
}

/// The paste and the draft of `html` (its tables marked as a draft's own), each with the pane's
/// read of it.
fn reads(html: &str) -> [(Vec<Block>, Vec<Block>, &'static str); 2] {
    let draft = html.replace("<table", "<table data-mailcraft-grid=\"1\"");
    [
        (parse_text_with_tables(html, None), parse_text(html), "a paste"),
        (parse_text_with_tables(&draft, Some(own)), parse_text_own(&draft, own), "a draft"),
    ]
}

#[test]
fn what_the_pane_hides_in_a_table_is_neither_shown_nor_linked_in_the_composer() {
    let inputs = [
        // A row group's tag in a cell's hidden element.
        "<table><tr><td>shown <div hidden></tbody>SECRET</div> after</td></tr></table>",
        // A picture's description under a row's tiny font, the row ended at a row group's tag.
        "<table><tr style=\"font-size:0\"><td></tbody><img alt=\"SECRET\"></td></tr></table>",
        // A link the pane doesn't give the word.
        "<table><td><table></table><tbody><a href=\"https://example.org/SECRET\"><tr>word",
    ];
    for html in inputs {
        for (read, pane, name) in reads(html) {
            assert!(!format!("{pane:?}").contains("SECRET"), "the pane hides it: {html}");
            assert!(!format!("{read:?}").contains("SECRET"), "{name} of {html}: {read:?}");
        }
    }
}

#[test]
fn a_table_that_shows_nothing_gives_the_composer_no_table() {
    for html in [
        "<p>hi</p><table hidden style=\"border:2px solid #A10005\" cellpadding=\"9\"><tr><td>s1</td><td>s2</td></tr><tr><td>s3</td></tr></table>",
        "<p>hi</p><div style=\"display:none\"><table border=\"1\"><tr><td>s</td><td>t</td></tr></table></div>",
        "<p>hi</p><table style=\"visibility:hidden\"><tr><td>x</td></tr></table>",
        "<p>hi</p><table><tr><td style=\"font-size:0\">a</td><td style=\"font-size:0\">b</td></tr></table>",
    ] {
        for (read, pane, name) in reads(html) {
            assert!(!pane.iter().any(|b| matches!(b.kind, BlockKind::Table(_))), "the pane shows no table: {html}");
            assert!(!read.iter().any(|b| matches!(b.kind, BlockKind::Table(_))), "{name} of {html}: {read:?}");
            assert!(!format!("{read:?}").contains("Rgb(161, 0, 5)"), "{name} of {html}: {read:?}");
        }
    }
}

/// Every id (`zt1z` a text, `za1z` a picture's description, `zl1z` a link's address) in `blocks`.
fn ids(blocks: &[Block]) -> std::collections::BTreeSet<String> {
    let all = format!("{blocks:?}");
    let mut out = std::collections::BTreeSet::new();
    for (at, _) in all.match_indices('z') {
        let rest = all.get(at.saturating_add(1)..).unwrap_or_default();
        let digits = rest.get(1..).unwrap_or_default().chars().take_while(char::is_ascii_digit).count();
        let id = rest.get(..1 + digits).unwrap_or_default();
        if digits > 0 && id.starts_with(['t', 'a', 'l']) && rest.get(1 + digits..).is_some_and(|r| r.starts_with('z')) {
            out.insert(format!("z{id}z"));
        }
    }
    out
}

// (Row groups, rows and hidden elements more often: the grid ends rows at them.)
const NAMES: &[&str] = &[
    "tbody", "thead", "tfoot", "tbody", "table", "tr", "tr", "td", "th", "tbody", "thead", "tfoot", "caption", "div", "span", "p", "ul", "ol", "li",
    "font", "b", "a",
];
const ATTRS: &[&str] = &[
    "",
    " hidden",
    " hidden",
    " style=\"font-size:0\"",
    " style=\"display:none\"",
    " style=\"font-size:0\"",
    " style=\"font-size:10px\"",
    " style=\"font-size:20%\"",
    " style=\"display:table-row\"",
    " style=\"display:table-cell\"",
    " style=\"mso-list:l0 level1 lfo1\"",
    " style=\"mso-list:Ignore\"",
    " style=\"list-style-type:'zt#z'\"",
    " style=\"visibility:hidden\"",
    " bgcolor=\"#123456\"",
    " rowspan=\"3\"",
    " colspan=\"2\"",
];

/// HTML from `pieces`, each text, description and link with an id of its own.
fn render(pieces: &[(u8, u8, u8)]) -> String {
    let mut out = String::new();
    for (n, &(name, attr, how)) in pieces.iter().enumerate() {
        let name = NAMES.get(usize::from(name) % NAMES.len()).copied().unwrap_or("div");
        let attr = ATTRS.get(usize::from(attr) % ATTRS.len()).copied().unwrap_or("").replace('#', &n.to_string());
        match how % 6 {
            0 | 1 => out.push_str(&format!("<{name}{attr}>")),
            2 => out.push_str(&format!("</{name}>")),
            3 => out.push_str(&format!("zt{n}z ")),
            4 => out.push_str(&format!("<img alt=\"za{n}z\"{attr}>")),
            _ => out.push_str(&format!("<a href=\"https://example.org/zl{n}z\"{attr}>")),
        }
    }
    out
}

proptest::proptest! {
    /// Nothing the pane's read leaves out (a text, a picture's description, a link's address)
    /// reaches what the composer's table read gives, for a paste and for a draft.
    #[test]
    fn the_composers_table_read_shows_no_id_the_pane_leaves_out(
        pieces in proptest::collection::vec((0u8..=255, 0u8..=255, 0u8..=255), 8..64)
    ) {
        let html = format!("<table><tr><td>{}", render(&pieces));
        for (read, pane, name) in reads(&html) {
            let (read, pane) = (ids(&read), ids(&pane));
            proptest::prop_assert!(read.is_subset(&pane), "{} of {} shows {:?}", name, html, read.difference(&pane).collect::<Vec<_>>());
        }
    }
}
