// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the reading pane doesn't show is never quoted: the quote and the pane agree on where
//! what is left out starts and ends, however the elements that leave it out nest.

use super::*;
use crate::{blocks_to_text, parse, parse_in, quote_to_text};

/// The capital letters of `text`, in order. The words these tests write are capitals; a list's
/// markers, a table's bars and the white space the two readers lay out differently are not.
fn caps(text: &str) -> String {
    text.chars().filter(char::is_ascii_uppercase).collect()
}

fn shown(html: &str) -> String {
    caps(&blocks_to_text(&parse(html)))
}

/// What a pane of the width and theme `env` shows.
fn shown_in(html: &str, env: &Env) -> String {
    caps(&blocks_to_text(&parse_in(html, env).blocks))
}

/// What each form of the quote reads: its HTML as the compose window and a recipient read it,
/// and its plain text, without and with the pictures written into the message carried.
fn quoted(html: &str) -> [String; 4] {
    let plain = quotable(html);
    let carried = quotable_with_pictures(html, &mut |_, _| Some("p@example.org".into()), &[Env::default()]);
    [shown(&plain), caps(&quote_to_text(&plain)), shown(&carried), caps(&quote_to_text(&carried))]
}

/// The quote of a message read in a pane of the width and theme `env`, as HTML and as text.
fn quoted_in(html: &str, env: &Env) -> [String; 2] {
    let carried = quotable_with_pictures(html, &mut |_, _| Some("p@example.org".into()), &[*env]);
    [shown(&carried), caps(&quote_to_text(&carried))]
}

/// Whether `small` is `big` with letters left out.
fn within(small: &str, big: &str) -> bool {
    let mut big = big.chars();
    small.chars().all(|c| big.any(|b| b == c))
}

/// Every way an element is left out with what is inside it, as a start tag and an end tag: every
/// element the quote leaves out whole, and every element it carries, hidden by its `hidden`
/// attribute and by its style, and Outlook's written-out list marker.
fn left_out() -> Vec<(String, String)> {
    let mut kinds: Vec<(String, String)> = DROPPED.iter().map(|n| (format!("<{n}>"), format!("</{n}>"))).collect();
    for n in KEPT {
        kinds.push((format!("<{n} hidden>"), format!("</{n}>")));
        kinds.push((format!("<{n} style=\"display:none\">"), format!("</{n}>")));
    }
    kinds.push(("<span style=\"visibility:hidden\">".into(), "</span>".into()));
    kinds.push(("<span style=\"mso-list:Ignore\">".into(), "</span>".into()));
    kinds
}

/// The widths a pane is read at around the ones messages test, in both themes.
fn envs() -> Vec<Env> {
    [400.0, 600.0, 601.0, 800.0, 1279.0, 1280.0, 1920.0].into_iter().flat_map(|w| [Env::for_pane(w, false), Env::for_pane(w, true)]).collect()
}

/// What a message's `@media` hides in the pane it was read in is not quoted: the quote reads
/// it at that pane's width and in its theme.
#[test]
fn what_media_hid_in_the_pane_read_in_is_not_quoted() {
    for rule in [
        "@media (max-width:1279px){.x{display:none}}",
        "@media (min-width:1280px){.x{display:none}}",
        "@media (max-width:600px){.x{display:none}}",
        "@media screen and (min-width:601px){.x{visibility:hidden}}",
        "@media (prefers-color-scheme:dark){.x{display:none}}",
        "@media (prefers-color-scheme:light){.x{display:none}}",
        "@media (prefers-color-scheme:dark) and (max-width:800px){.x{display:none}}",
    ] {
        let html = format!("<style>{rule}</style><p>A</p><p class=x>BBB</p><template class=x></template><p>C</p>");
        for env in envs() {
            let seen = shown_in(&html, &env);
            for q in quoted_in(&html, &env) {
                assert!(within(&q, &seen), "{html:?} {env:?}: shown {seen:?}, quoted {q:?}");
                assert_eq!(q.contains("BBB"), seen.contains("BBB"), "{html:?} {env:?}: shown {seen:?}, quoted {q:?}");
            }
        }
    }
}

/// A message whose `@media` hides words at every real width, written so that a second reading of
/// the lists might miss it (comments in the features), read nowhere: the words are not quoted.
#[test]
fn what_every_real_pane_hides_is_not_quoted_however_its_media_is_written() {
    let html = "<style>@media (min-width:/**/200px) and (max-width:/**/1279px){.x{display:none}}@media (min-width:/**/1281px){.x{display:none}}</style>\
                <p>A</p><p class=x>XXX</p><p>C</p>";
    for width in [320.0, 800.0, 1000.0, 1600.0, 1920.0] {
        for dark in [false, true] {
            assert_eq!(shown_in(html, &Env::for_pane(width, dark)), "AC", "{width}");
        }
    }
    let carried = quotable_with_pictures(html, &mut |_, _| None, &[]);
    assert!(!carried.contains("XXX"), "{carried}");
}

fn png() -> String {
    format!("data:image/png;base64,{}", crate::data_tests::b64(&crate::data_tests::PNG))
}

/// The pictures of `blocks` the pane draws, in order: a web picture by its address, one written
/// into the message (decoded) or attached to it as "in the message".
fn drawn(blocks: &[crate::Block]) -> Vec<String> {
    crate::images(blocks)
        .into_iter()
        .filter_map(|b| match &b.kind {
            crate::BlockKind::Image { src, data, .. } if crate::is_embedded(src) => {
                (!src.starts_with("data:") || data.is_some()).then(|| "in the message".to_string())
            }
            crate::BlockKind::Image { src, .. } => Some(src.clone()),
            _ => None,
        })
        .collect()
}

/// The pictures a quote carries are pictures the pane drew, in order, and its words (a picture's
/// description too) are words the pane showed.
fn assert_pictures_within(html: &str, envs: &[Env]) {
    let views: Vec<Env> = if envs.is_empty() { crate::media_envs(&crate::media_lists(html)).0 } else { envs.to_vec() };
    let carried = quotable_with_pictures(html, &mut |_, _| Some("p@example.org".into()), envs);
    let quoted = drawn(&parse(&carried));
    for env in views {
        let read = parse_in(html, &env).blocks;
        let pane = drawn(&read);
        let mut left = pane.iter();
        assert!(quoted.iter().all(|q| left.any(|p| p == q)), "{html:?} {env:?}: drawn {pane:?}, quoted {quoted:?}");
        let seen = caps(&blocks_to_text(&read));
        for q in [shown(&carried), caps(&quote_to_text(&carried))] {
            assert!(within(&q, &seen), "{html:?} {env:?}: shown {seen:?}, quoted {q:?}");
        }
    }
}

/// A picture the pane doesn't draw is not carried, nor its description: one a style sheet makes
/// too small to see, one past the pictures written into a message that are decoded (those inside
/// a button count), one past the blocks the pane reads, one some look of the message hides.
#[test]
fn only_the_pictures_the_pane_drew_are_carried() {
    for html in [
        "<style>img.t{width:1px}</style><p>HELLO</p><img class=t src=\"https://img.example/x.png\" alt=\"SECRET\">",
        "<style>img.t{height:0}</style><p>HELLO</p><img class=t src=\"https://img.example/x.png\" alt=\"SECRET\">",
        "<style>img.t{width:2px;height:40px}</style><p>HELLO</p><img class=t src=\"https://img.example/x.png\" alt=\"SECRET\">",
    ] {
        let carried = quotable_with_pictures(html, &mut |_, _| Some("p@example.org".into()), &[Env::default()]);
        assert!(!carried.contains("img.example") && !carried.contains("SECRET"), "{carried}");
        assert_eq!(caps(&quote_to_text(&carried)), "HELLO");
        assert_pictures_within(html, &[Env::default()]);
    }
    // 32 decoded in buttons; the 33rd is past what is decoded, and drawn without its picture.
    let buttons: String = (0..crate::MAX_DATA_PICTURES).map(|_| format!("<button><img src=\"{}\"></button>", png())).collect();
    let html = format!("{buttons}<p>HELLO</p><img src=\"{}\" alt=\"ZED\">", png());
    let mut handed = 0;
    let carried = quotable_with_pictures(
        &html,
        &mut |_, _| {
            handed += 1;
            Some("p@example.org".into())
        },
        &[Env::default()],
    );
    assert_eq!(handed, 0, "{carried}");
    assert!(!carried.contains("cid:") && !carried.contains("ZED"), "{carried}");
    // Past the blocks the pane reads.
    let html = format!("{}B<img src=\"https://img.example/x.png\" alt=\"SECRET\">", "<p>A</p>".repeat(crate::MAX_BLOCKS - 1));
    let carried = quotable_with_pictures(&html, &mut |_, _| None, &[Env::default()]);
    assert!(!carried.contains("img.example") && !carried.contains("SECRET"));
    // Shown in some looks only: not in a quote of every look, whichever order they are in.
    let html = "<style>@media (max-width:600px){img.n{display:none}} @media (prefers-color-scheme:dark){img.d{display:none}}</style>\
                <p>HELLO</p><img class=n src=\"https://img.example/n.png\" alt=NARROW><img class=d src=\"https://img.example/d.png\" alt=DARK>";
    let narrow_dark = Env::for_pane(400.0, true);
    for envs in [&[][..], &[narrow_dark, Env::default()][..], &[Env::default(), narrow_dark][..]] {
        let carried = quotable_with_pictures(html, &mut |_, _| None, envs);
        assert!(!carried.contains("img.example") && !carried.contains("NARROW") && !carried.contains("DARK"), "{envs:?}: {carried}");
        assert_pictures_within(html, envs);
    }
    // Drawn: carried, and the description of one in the message is not (it isn't shown).
    let html = format!("<p>HELLO</p><img src=\"{}\" alt=\"ZED\"><img src=\"https://img.example/w.png\" alt=\"WEB\">", png());
    let carried = quotable_with_pictures(&html, &mut |_, _| Some("p@example.org".into()), &[Env::default()]);
    assert!(carried.contains("cid:p@example.org") && !carried.contains("ZED") && carried.contains("alt=\"WEB\""), "{carried}");
    // No tooltips of any kind.
    let carried = quotable("<table summary=SUMMARY><tr><td abbr=ABBR>A</td></tr></table>");
    assert!(!carried.contains("SUMMARY") && !carried.contains("ABBR"), "{carried}");
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(512))]

    /// With pictures in it, on the web or written into the message, sized by a style sheet, in
    /// buttons: the quote carries only pictures the pane drew, and no words it didn't show.
    #[test]
    fn a_quote_carries_only_pictures_the_pane_drew(
        parts in proptest::collection::vec(
            proptest::prop_oneof![2 => proptest::sample::select(pictures()), 1 => proptest::sample::select(soup())],
            0..40,
        ),
        width in 1.0f32..2400.0,
        dark in proptest::prelude::any::<bool>(),
        read in 0usize..3,
    ) {
        let html: String = parts.concat();
        let envs = match read {
            0 => vec![],
            1 => vec![Env::for_pane(width, dark)],
            _ => vec![Env::for_pane(width, dark), Env::default()],
        };
        assert_pictures_within(&html, &envs);
    }

    /// Whatever the HTML, the quote and its plain text say nothing the reading pane doesn't show.
    #[test]
    fn tag_soup_quotes_nothing_the_pane_hides(parts in proptest::collection::vec(proptest::sample::select(soup()), 0..48)) {
        let html: String = parts.concat();
        let seen = shown(&html);
        for q in quoted(&html) {
            proptest::prop_assert!(within(&q, &seen), "{:?}: shown {:?}, quoted {:?}", html, seen, q);
        }
    }

    /// The same for any string made of the characters markup is made of.
    #[test]
    fn any_input_quotes_nothing_the_pane_hides(s in "[<>/ =\"a-z:;ABC]{0,160}") {
        let seen = shown(&s);
        for q in quoted(&s) {
            proptest::prop_assert!(within(&q, &seen), "{:?}: shown {:?}, quoted {:?}", s, seen, q);
        }
    }
}

/// The pieces the tag soup is made of: every kind left out, open and closed, the elements whose
/// ends end others, and words.
fn soup() -> Vec<String> {
    let mut parts = Vec::new();
    for (open, close) in left_out() {
        parts.push(open);
        parts.push(close);
    }
    for tag in ["template", "p", "div", "td", "tr", "table", "li", "ul", "body", "xmp", "textarea", "pre", "span", "b"] {
        parts.push(format!("<{tag}>"));
        parts.push(format!("</{tag}>"));
    }
    parts.extend(
        [
            "A",
            "B",
            "C",
            "D",
            " ",
            "<style>.h{display:none}</style>",
            "<p class=h>",
            "<br>",
            "<style>@media (max-width:800px){.n{display:none}}@media (prefers-color-scheme:dark){.d{display:none}}</style>",
            "<div class=n>",
            "<span class=d>",
            "<p class=MsoListParagraph style=\"mso-list:l0 level1 lfo1\">",
            "<span style=\"mso-list:Ignore\">",
            "1.",
        ]
        .map(String::from),
    );
    parts
}

/// Pictures for [`soup`]: on the web and written into the message, each with a description, a
/// style sheet that sizes some to nothing, buttons around them, words.
fn pictures() -> Vec<String> {
    let mut parts = Vec::new();
    parts.extend([
        "A".to_string(),
        "<p>".to_string(),
        "<style>@media (max-width:800px){img.n{display:none}}</style>".to_string(),
        "<img src=\"https://p.example/e.png\" alt=\"E\">".to_string(),
        "<img class=t src=\"https://p.example/f.png\" alt=\"F\">".to_string(),
        "<img class=z src=\"https://p.example/g.png\" alt=\"G\">".to_string(),
        "<img class=n src=\"https://p.example/n.png\" alt=\"N\">".to_string(),
        format!("<img src=\"{}\" alt=\"H\">", png()),
        format!("<img class=t src=\"{}\" alt=\"J\">", png()),
        "<style>img.t{width:1px}</style>".to_string(),
        "<style>img.z{height:0}</style>".to_string(),
        "<button>".to_string(),
        "</button>".to_string(),
        "<img src=\"data:image/png;base64,AAAA\" alt=\"K\">".to_string(),
        "<div style=\"background-image:url(data:image/png;base64,AAAA)\">".to_string(),
        format!("<div style=\"background-image:url({})\">", png()),
        "</div>".to_string(),
    ]);
    parts
}
