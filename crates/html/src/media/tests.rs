// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::{Rgb, parse_in, text_and_hidden, to_text};

fn at(width: f32, dark: bool) -> Env {
    Env::for_pane(width, dark)
}

fn holds(list: &str, width: f32, dark: bool) -> bool {
    test(list, &at(width, dark)).holds
}

#[test]
fn the_list_and_the_query_are_capped() {
    // Nine queries: the ninth is not looked at.
    let ninth = format!("{}screen", "print,".repeat(MAX_QUERIES));
    assert!(!holds(&ninth, 700.0, false));
    let eighth = format!("{}screen", "print,".repeat(MAX_QUERIES - 1));
    assert!(holds(&eighth, 700.0, false));
    // Nine features in one query: false, however true they are.
    let eight = ["(min-width: 0)"; MAX_FEATURES].join(" and ");
    assert!(holds(&eight, 700.0, false));
    let nine = ["(min-width: 0)"; MAX_FEATURES + 1].join(" and ");
    assert!(!holds(&nine, 700.0, false));
    // A list over the byte cap is false.
    let long = format!("screen,{}", "print,".repeat(MAX_QUERY_BYTES / 6 + 1));
    assert!(!holds(&long, 700.0, false));
    let huge = format!("{}screen", "print,".repeat(100_000));
    assert!(!holds(&huge, 700.0, false));
}

#[test]
fn media_inside_media_is_read_to_a_depth() {
    let nest = |levels: usize| {
        let open = "@media screen{".repeat(levels);
        let close = "}".repeat(levels);
        format!("<style>{open}p{{color:#00f}}{close}</style><p>x</p>")
    };
    let colour = |html: &str| parse_in(html, &Env::default()).blocks[0].spans[0].color;
    for levels in 1..=MAX_NESTING {
        assert_eq!(colour(&nest(levels)), Some(Rgb(0, 0, 255)), "{levels} deep");
    }
    for levels in [MAX_NESTING + 1, MAX_NESTING + 2, 50, 5_000] {
        assert_eq!(colour(&nest(levels)), None, "{levels} deep");
    }
    // Nested conditions are both needed.
    let html = "<style>@media (max-width:600px){@media (min-width:400px){p{color:#00f}}}</style><p>x</p>";
    assert_eq!(parse_in(html, &at(500.0, false)).blocks[0].spans[0].color, Some(Rgb(0, 0, 255)));
    assert_eq!(parse_in(html, &at(300.0, false)).blocks[0].spans[0].color, None);
    assert_eq!(parse_in(html, &at(700.0, false)).blocks[0].spans[0].color, None);
}

#[test]
fn too_many_media_blocks_are_left_out_after_the_cap() {
    let blocks: String = (0..MAX_LISTS + 50).map(|i| format!("@media screen{{.c{i}{{color:#00f}}}}")).collect();
    let html = format!("<style>{blocks}</style><p class=c0>a</p><p class=c{}>b</p><p class=c{}>c</p>", MAX_LISTS - 1, MAX_LISTS + 10);
    let read = parse_in(&html, &Env::default());
    let colours: Vec<_> = read.blocks.iter().map(|b| b.spans[0].color).collect();
    assert_eq!(colours, [Some(Rgb(0, 0, 255)), Some(Rgb(0, 0, 255)), None]);
}

#[test]
fn what_the_sender_hid_is_kept_apart_from_the_text() {
    let html = "<style>.pre{display:none} .gone{visibility:hidden}</style>\
        <div class=pre>Preheader&nbsp;&zwnj;&nbsp;&zwnj; words</div>\
        <p>Shown text.</p><p class=gone>Hidden by a rule.</p>\
        <p style='font-size:0'>Tiny.</p><div style='display:none'>Hidden <b>inline</b> style</div>\
        <div hidden>Hidden attribute</div><template>Not in a template</template>";
    let (text, hidden) = text_and_hidden(html);
    assert_eq!(text, "Shown text.");
    assert_eq!(text, to_text(html));
    for word in ["Preheader words", "Hidden by a rule.", "Tiny.", "Hidden inline style", "Hidden attribute"] {
        assert!(hidden.contains(word), "{word:?} in {hidden:?}");
    }
    assert!(!hidden.contains("Shown") && !hidden.contains("template") && !hidden.contains('\u{200c}'), "{hidden:?}");
    // The reading blocks never have it.
    let shown = parse_in(html, &Env::default()).blocks.iter().map(|b| b.text()).collect::<String>();
    assert_eq!(shown, "Shown text.");
}

#[test]
fn hidden_text_is_capped() {
    let html = format!("<div style='display:none'>{}</div><p>x</p>", "word ".repeat(100_000));
    let (_, hidden) = text_and_hidden(&html);
    assert!(hidden.len() <= crate::MAX_HIDDEN_TEXT, "{}", hidden.len());
    assert!(hidden.len() > crate::MAX_HIDDEN_TEXT - 16);
    let (_, none) = text_and_hidden("<p>x</p>");
    assert_eq!(none, "");
}

proptest::proptest! {
    #[test]
    fn any_bytes_are_a_media_list(bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..700)) {
        let text = String::from_utf8_lossy(&bytes);
        for dark in [false, true] {
            let _ = test(&text, &at(480.0, dark));
        }
        let html = format!("<style>@media {text}{{p{{color:red}}}}</style><style media=\"{}\">p{{color:blue}}</style><p>x</p>", text.replace('"', ""));
        let _ = parse_in(&html, &at(600.0, true));
    }
}

proptest::proptest! {
    #[test]
    fn any_bytes_are_a_media_list(bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..700)) {
        let text = String::from_utf8_lossy(&bytes);
        for dark in [false, true] {
            let _ = test(&text, &at(480.0, dark));
        }
        let html = format!("<style>@media {text}{{p{{color:red}}}}</style><style media=\"{}\">p{{color:blue}}</style><p>x</p>", text.replace('"', ""));
        let _ = parse_in(&html, &at(600.0, true));
    }

    #[test]
    fn any_query_like_text_is_a_media_list(list in "[a-z(): ,0-9.\\-]{0,300}") {
        let verdict = test(&list, &at(500.0, true));
        // A list that holds is one of the queries, which hold alone.
        if verdict.holds && !list.contains(',') {
            proptest::prop_assert!(test(&list, &at(500.0, true)).holds);
        }
        let html = format!("<style>@media {list}{{p{{color:red}}}}</style><p>x</p>");
        let _ = parse_in(&html, &at(500.0, false));
    }

    #[test]
    fn any_width_is_a_whole_number_of_pixels(w in proptest::num::f32::ANY, dark in proptest::bool::ANY) {
        let e = Env::for_pane(w, dark);
        proptest::prop_assert_eq!(e.dark(), dark);
        if (0.0..16_384.0).contains(&w) {
            proptest::prop_assert_eq!(e.width(), w as u16);
        }
    }
}
