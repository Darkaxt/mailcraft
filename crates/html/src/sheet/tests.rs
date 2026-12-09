// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::{Rgb, parse, to_text};

/// The colour of the first span of the first block.
fn colour(html: &str) -> Option<Rgb> {
    parse(html).first().and_then(|b| b.spans.first()).and_then(|s| s.color)
}

fn texts(html: &str) -> Vec<String> {
    parse(html).iter().map(|b| b.text()).collect()
}

/// Per block: whether its first span is red.
fn reds(html: &str) -> Vec<bool> {
    parse(html).iter().map(|b| b.spans.first().and_then(|s| s.color) == RED).collect()
}

const RED: Option<Rgb> = Some(Rgb(255, 0, 0));
const BLUE: Option<Rgb> = Some(Rgb(0, 0, 255));

#[test]
fn a_class_id_and_tag_style_text() {
    assert_eq!(colour("<style>.a{color:#f00}</style><p class=a>x</p>"), RED);
    assert_eq!(colour("<style>#a{color:#f00}</style><p id=a>x</p>"), RED);
    assert_eq!(colour("<style>p{color:#f00}</style><p>x</p>"), RED);
    assert_eq!(colour("<style>*{color:#f00}</style><p>x</p>"), RED);
    assert_eq!(colour("<style>.a{color:#f00}</style><p class=b>x</p>"), None);
    // Letter case in names, and several classes.
    assert_eq!(colour("<STYLE>P.Big{COLOR:#F00}</STYLE><p class='x BIG y'>x</p>"), RED);
}

#[test]
fn specificity_beats_order_and_order_breaks_ties() {
    assert_eq!(colour("<style>#a{color:#f00}.a{color:#00f}</style><p id=a class=a>x</p>"), RED);
    assert_eq!(colour("<style>.a{color:#f00}p{color:#00f}</style><p class=a>x</p>"), RED);
    assert_eq!(colour("<style>.a{color:#00f}.a{color:#f00}</style><p class=a>x</p>"), RED);
    assert_eq!(colour("<style>p.a{color:#f00}.a{color:#00f}</style><p class=a>x</p>"), RED);
    assert_eq!(colour("<style>.a.b{color:#f00}.a{color:#00f}</style><p class='a b'>x</p>"), RED);
}

#[test]
fn important_beats_everything_and_inline_beats_the_rest() {
    assert_eq!(colour("<style>p{color:#f00}</style><p style='color:#00f'>x</p>"), BLUE);
    assert_eq!(colour("<style>p{color:#f00 !important}</style><p style='color:#00f'>x</p>"), RED);
    assert_eq!(colour("<style>#a{color:#00f}p{color:#f00!important}</style><p id=a>x</p>"), RED);
    assert_eq!(colour("<style>p{color:#f00 ! IMPORTANT}</style><p style='color:#00f'>x</p>"), RED);
}

#[test]
fn what_cannot_be_asked_never_matches() {
    for sel in [
        "a:visited",
        "a:hover",
        "a:focus",
        "a:active",
        "p::before",
        "p:after",
        "p::first-line",
        "a:visited:visited",
        // Not understood: dropped.
        "p:nth-child(",
        "p:is(.a)",
        "p:has(b)",
        "p:unknown",
        "svg|p",
        "p >",
        "> p",
        "",
        ",",
    ] {
        let html = format!("<style>{sel}{{color:#f00}}</style><a href=x>x</a><p>y</p>");
        assert!(reds(&html).iter().all(|red| !red), "{sel}");
    }
    // `:link` is a link with an address.
    assert_eq!(colour("<style>a:link{color:#f00}</style><a href='https://example.org'>x</a>"), RED);
    assert_eq!(colour("<style>a:link{color:#f00}</style><a name=x>x</a>"), None);
}

#[test]
fn only_the_whitelist_is_kept() {
    let blocks = parse(
        "<style>p{color:#f00;behavior:url(x.htc);content:'x';position:absolute;background-image:url(https://t.example/p.gif);\
         font-family:url(x);margin:url(a)}</style><p>x</p>",
    );
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].text(), "x");
    assert_eq!(blocks[0].spans[0].color, RED);
    assert_eq!(colour("<style>p{background:#fff url(https://t.example/p.gif)}</style><p>x</p>"), None);
}

#[test]
fn imports_and_fonts_do_nothing_and_a_media_block_for_another_pane_is_left_out() {
    let sheet = "@charset \"utf-8\"; @import url(https://t.example/a.css); @import 'b.css';\
        @font-face{font-family:x;src:url(https://t.example/f.woff)}\
        @media (max-width:600px){p{color:#00f}}\
        @keyframes k{from{color:#00f}to{color:#00f}}\
        p{color:#f00}";
    assert_eq!(colour(&format!("<style>{sheet}</style><p>x</p>")), RED);
    // (A wide pane in the light theme: the default.)
    assert_eq!(colour("<style>@media screen{p{color:#f00}}</style><p>x</p>"), RED);
    assert_eq!(colour("<style media='print'>p{color:#00f}</style><p>x</p>"), None);
    assert_eq!(colour("<style media='(max-width:600px)'>p{color:#00f}</style><p>x</p>"), None);
    assert_eq!(colour("<style media='screen'>p{color:#f00}</style><p>x</p>"), RED);
    assert_eq!(colour("<style type='text/less'>p{color:#f00}</style><p>x</p>"), None);
}

#[test]
fn what_the_sender_hid_with_a_rule_is_not_shown() {
    for hide in ["display:none", "visibility:hidden", "max-height:0;overflow:hidden", "max-height:0", "opacity:0", "height:0;overflow:hidden"] {
        let html = format!("<style>.pre{{{hide}}}</style><div class=pre>Secret preheader</div><p>Hello</p>");
        assert_eq!(texts(&html), ["Hello"], "{hide}");
        assert!(!to_text(&html).contains("Secret"), "{hide}");
    }
    // Hidden by a rule and shown again by the style on the element, as in CSS.
    assert_eq!(texts("<style>.x{display:none}</style><div class=x style='display:block'>shown</div>"), ["shown"]);
    assert_eq!(texts("<style>.x{display:none}.x{display:block}</style><div class=x>shown</div>"), ["shown"]);
    assert_eq!(texts("<style>.x{display:none}#y{display:block}</style><div class=x id=y>shown</div>"), ["shown"]);
    // A hidden element hides what is inside it.
    assert_eq!(texts("<style>.x{display:none}</style><div class=x><p>deep</p></div><p>kept</p>"), ["kept"]);
    // The rule mobile copy is hidden with.
    assert_eq!(texts("<style>.mobile{display:none !important}</style><p class=mobile>m</p><p>d</p>"), ["d"]);
    // Only a matching rule hides.
    assert_eq!(texts("<style>.pre{display:none}</style><div class=other>kept</div>"), ["kept"]);
}

#[test]
fn caps() {
    // A selector of 17 parts is dropped; 16 is kept.
    let deep = |n: usize| format!("{} p", vec!["div"; n - 1].join(" "));
    assert!(selector(&deep(16)).is_some());
    assert!(selector(&deep(17)).is_none());
    // Rules.
    let many = "a{color:red}".repeat(MAX_RULES + 500).chars().take(MAX_SHEET).collect::<String>();
    assert!(many.len() > MAX_RULES * 11);
    assert_eq!(rules(&many).len(), MAX_RULES);
    let commas = format!("{}{{color:#f00}}", vec!["a"; 20_000].join(","));
    assert_eq!(rules(&commas).len(), MAX_RULES);
    // Sheet text: a rule after 64 KB is not read.
    let late = format!("{}p{{color:#f00}}", " ".repeat(MAX_SHEET));
    assert!(rules(&late).is_empty());
    assert_eq!(colour(&format!("<style>{late}</style><p>x</p>")), None);
    // ...and neither is a second sheet that starts after them.
    let first = format!("p{{margin:0}}{}", " ".repeat(MAX_SHEET));
    assert_eq!(colour(&format!("<style>{first}</style><style>p{{color:#f00}}</style><p>x</p>")), None);
}

#[test]
fn matching_work_is_bounded_per_element_and_per_message() {
    // Selectors that look at every ancestor and every sibling and never match.
    let nest = "<div>".repeat(300);
    let sheet = (0..200).map(|i| format!("div div div div div div .x{i} + .y ~ .z{{color:#f00}}")).collect::<String>();
    let sheet = sheet + &(0..200).map(|i| format!("div div div div div div div div .q{i}{{color:#f00}}")).collect::<String>();
    let html = format!("<style>{sheet}</style>{nest}<p class='x1 q1'>hostile</p>");
    let Some(mut s) = Sheet::read(&html) else { panic!("a sheet") };
    let mut before = s.work();
    for ordinal in 0..320 {
        s.style_for(ordinal, false);
        assert!(s.work() - before <= MAX_STEPS_PER_ELEMENT + MAX_CONSIDERED as u32, "element {ordinal}");
        before = s.work();
    }
    assert!(s.work() <= s.budget);
}

/// A message of about 1 MB written like a newsletter builder does: a long style sheet, nested
/// tables, a class on nearly everything.
fn big_message() -> String {
    let mut sheet = String::from("body{margin:0}.w{width:600px}a{color:#036}");
    for i in 0..12 {
        sheet.push_str(&format!(
            "table.t{i} td.c{i}{{padding:4px}} .row{i} > td + td{{color:#333}} div.s{i}:first-child p{{margin:0}} .k{i}{{font-size:14px}} \
             [data-k=\"{i}\"] span:not(.n){{color:#555}}\n"
        ));
    }
    let mut html = format!("<html><head><style>{sheet}</style></head><body>");
    let mut i = 0;
    while html.len() < 1_000_000 {
        let k = i % 12;
        html.push_str(&format!(
            "<table class='w t{k}' width='600'><tr class='row{k}'><td class='c{k}'><div class='s{k} k{k}'><p>Line {i}</p><span data-k='{k}'>a</span></div></td>\
             <td class='c{k}'><a href='https://example.org/{i}'>link</a></td></tr></table>"
        ));
        i += 1;
    }
    html
}

#[test]
fn a_megabyte_of_mail_is_styled_within_the_budget() {
    let html = big_message();
    assert!(html.len() >= 1_000_000);
    let started = std::time::Instant::now();
    let Some(mut sheet) = Sheet::read(&html) else { panic!("no sheet") };
    let elements = sheet.dom.len();
    assert!(elements > 10_000);
    let styled = (0..elements - 1).filter(|n| sheet.style_for(*n, false).is_some()).count();
    let took = started.elapsed();
    assert!(styled > 1_000, "{styled}");
    // The work is counted and bounded for the message; the time bound is generous (a loaded CI
    // machine, a build without optimisation).
    assert!(sheet.work() < sheet.budget, "all of it was styled within the budget: {}", sheet.work());
    let last = elements - 2;
    assert!(sheet.style_for(last, false).is_some() || sheet.work() < sheet.budget);
    assert!(took.as_millis() < 5_000, "{took:?}");
    println!("styling {elements} elements of {} bytes took {took:?}, {} steps", html.len(), sheet.work());
}

#[test]
fn hostile_sheets_do_not_panic() {
    for sheet in [
        "{".repeat(100_000),
        "}".repeat(100_000),
        "(".repeat(100_000),
        "[".repeat(100_000),
        "@".repeat(100_000),
        "/*".repeat(100_000),
        "p{".repeat(30_000),
        "a,".repeat(30_000),
        ":not(".repeat(30_000),
        "p:nth-child(".repeat(5_000),
        "\\".repeat(60_000),
        "é{é:é}".repeat(5_000),
        "'".repeat(60_000),
        "p{color:\"".repeat(5_000),
        "a>".repeat(30_000),
        format!("{}{{color:red}}", "a ".repeat(30_000)),
        "p:nth-child(99999999999999999999999n+1){color:red}".to_string(),
        "p:nth-child(9223372036854775807n+9223372036854775807){color:red}".to_string(),
        "[a=\"".repeat(10_000),
    ] {
        let html = format!("<style>{sheet}</style><div><p>x</p></div>");
        let _ = parse(&html);
        let _ = rules(&sheet);
    }
}

#[test]
fn deep_and_wide_trees_do_not_panic() {
    let deep = format!("<style>div div p, div>div>p{{color:#f00}}</style>{}<p>x</p>", "<div>".repeat(5_000));
    let _ = parse(&deep);
    let wide = format!("<style>.a ~ .b, .a + .b, .a:last-child{{color:#f00}}</style><div>{}</div>", "<span class=a></span>".repeat(20_000));
    let _ = parse(&wide);
}

proptest::proptest! {
    #[test]
    fn any_bytes_read_as_a_sheet(bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..400)) {
        let text = String::from_utf8_lossy(&bytes);
        let _ = rules(&text);
        let html = format!("<style>{text}</style><div class=a id=b><p>x</p></div>");
        let _ = parse(&html);
        let _ = to_text(&html);
    }
}

// ---- review of #598 ----

/// Styles every element of `html` and gives the work done and the time it took.
fn styled(html: &str) -> (Sheet, std::time::Duration) {
    let started = std::time::Instant::now();
    let Some(mut sheet) = Sheet::read(html) else { panic!("no sheet") };
    for n in 0..sheet.dom.len().saturating_sub(1) {
        sheet.style_for(n, false);
    }
    (sheet, started.elapsed())
}

// ---- round 2 of the review of #598 ----

/// What a hostile message may spend on its look, in steps: matching, and the looks it builds.
fn assert_within_budget(name: &str, html: &str) {
    assert_within_budget_in(name, html, &Env::default());
}

/// The same for a pane and a theme.
pub(super) fn assert_within_budget_in(name: &str, html: &str, env: &Env) {
    let started = std::time::Instant::now();
    let Some(mut sheet) = Sheet::read_in(html, env) else { panic!("{name}: no sheet") };
    for n in 0..sheet.dom.len().saturating_sub(1) {
        sheet.style_for(n, false);
    }
    let took = started.elapsed();
    assert_eq!(sheet.budget, steps_for(html.len()), "{name}");
    assert!(sheet.work() <= sheet.budget, "{name}: {} of {}", sheet.work(), sheet.budget);
    // A megabyte gets about a million and a half steps, about 45 ms of matching; a message of
    // any size never more than MAX_STEPS.
    assert!(u64::from(sheet.budget) <= (html.len() as u64 * 6).max(u64::from(MIN_STEPS)).min(u64::from(MAX_STEPS)), "{name}");
    // Each look built is charged what it costs.
    assert!(
        u64::from(sheet.work()) >= u64::from(sheet.builds) * MIN_BUILD_STEPS || sheet.work() == sheet.budget,
        "{name}: {} builds, {} steps",
        sheet.builds,
        sheet.work()
    );
    // (Generous: a loaded machine, a build without optimisation.)
    assert!(took.as_secs() < 4, "{name}: {took:?}");
    println!("{name}: {} bytes, {} of {} steps, {} looks, {took:?}", html.len(), sheet.work(), sheet.budget, sheet.builds);
}

#[test]
fn every_hostile_sheet_case_of_the_corpus_stays_in_its_budget() {
    for (name, html) in crate::corpus::hostile().into_iter().filter(|(name, _)| name.starts_with("sheet")) {
        if Sheet::read(&html).is_some() {
            assert_within_budget(name, &html);
        }
    }
}

// ---- round 3 of the review of #598 ----
