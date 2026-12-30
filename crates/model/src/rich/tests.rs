// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use proptest::prelude::*;

use super::*;

fn bold() -> Style {
    Style { bold: true, ..Style::default() }
}

fn link(url: &str) -> Style {
    Style { link: Some(url.into()), ..Style::default() }
}

/// The invariants every document keeps.
pub(super) fn check(t: &RichText) {
    assert!(!t.paragraphs().is_empty());
    assert_eq!(t.len(), t.text().chars().count());
    for p in t.paragraphs() {
        assert!(p.level <= MAX_LEVEL, "{t:?}");
        assert!(p.list == ListKind::None || p.align == Align::Left, "a list item is left: {t:?}");
        for r in &p.runs {
            assert!(!r.text.is_empty(), "{t:?}");
            // A tab stays. Naming the manual line break matches `!is_control` for U+2028.
            assert!(r.text.chars().all(|c| c == '\t' || c == LINE_BREAK || !c.is_control()), "{t:?}");
            assert_eq!(r.style.clone().clean(), r.style);
        }
        for w in p.runs.windows(2) {
            assert!(w[0].style != w[1].style || w[0].picture.is_some() || w[1].picture.is_some(), "{t:?}");
        }
        for r in &p.runs {
            assert!(r.picture.is_none_or(|_| r.text == OBJECT.to_string()) && (r.picture.is_some() || !r.text.contains(OBJECT)), "{t:?}");
        }
    }
    assert!(t.len() <= MAX_CHARS && t.paragraphs().len() <= MAX_PARAGRAPHS);
}

/// Text that doesn't fit whole is refused, with nothing put in: never cut without a word.
#[test]
fn text_put_in_is_never_cut() {
    for (text, fits) in [
        (format!("{}TAIL", "line\n".repeat(MAX_PARAGRAPHS)), false),
        (format!("{}TAIL", "line\n".repeat(MAX_PARAGRAPHS - 1)), true),
        (format!("{}TAIL", "x".repeat(MAX_CHARS)), false),
        (format!("{}\n", "x".repeat(MAX_CHARS)), false),
        ("x".repeat(MAX_CHARS), true),
    ] {
        let mut t = RichText::new();
        let end = t.insert(0, &text, &Style::default());
        assert_eq!(end.is_ok(), fits, "{} characters, {} lines", text.len(), text.lines().count());
        assert_eq!(t.text(), if fits { text } else { String::new() });
    }
}

#[test]
fn plain_text_is_one_paragraph_per_line() {
    let t = RichText::from_plain("Hello\r\nworld\rand\nmore\u{0}\u{7}\tend");
    assert_eq!(t.text(), "Hello\nworld\nand\nmore\tend");
    assert_eq!(t.paragraphs().len(), 4);
    assert_eq!(t.len(), 24);
    assert!(!t.has_formatting());
    check(&t);
    assert_eq!(RichText::from_plain("").paragraphs().len(), 1);
    assert!(RichText::new().is_empty());
}

#[test]
fn links_are_any_well_formed_scheme_but_the_unsafe_ones() {
    for ok in [
        "https://example.org",
        "HTTP://example.org/a?b=c#d",
        "mailto:ada@example.org",
        "tel:+15550100",
        " https://example.org/x ",
        "ms-settings:network-vpn",
        "MS-Settings:network-vpn",
        "slack://channel?id=1",
        "x-apple.systempreferences:com.apple.preference.network",
        "git+ssh://host/repo",
    ] {
        assert!(safe_link(ok).is_some(), "{ok}");
    }
    for bad in [
        "",
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "data:text/html,x",
        "cid:logo@example.org",
        "file:///etc/passwd",
        "FILE:///etc/passwd",
        "vbscript:msgbox(1)",
        "VBScript:msgbox(1)",
        "DATA:text/html,x",
        "  javascript:alert(1)",
        "\tjavascript:alert(1)",
        "java\tscript:alert(1)",
        "java\r\nscript:alert(1)",
        "\u{a0}javascript:alert(1)",
        "javascript:",
        "ms-settings:",
        "1abc:x",
        "-abc:x",
        "ab_c:x",
        "ab c:x",
        ":x",
        "https://exa mple.org",
        "https://example.org/\n",
        "java\nscript:x",
        "https:",
        "https:/example.org",
        "https:///example.org",
        "mailto:",
        "example.org",
        "//example.org",
        "https://[::1",
        "http://:80/x",
        "https://[zz]/",
    ] {
        assert!(safe_link(bad).is_none(), "{bad:?}");
    }
    assert!(safe_link(&format!("https://example.org/{}", "a".repeat(MAX_LINK))).is_none());
    assert_eq!(clamp_size(1), MIN_SIZE);
    assert_eq!(clamp_size(255), MAX_SIZE);
}

#[test]
fn typing_inside_a_run_takes_the_style_given() {
    let mut t = RichText::from_plain("Hello world");
    t.format(0, 5, &Format::Bold(true)).unwrap();
    assert_eq!(t.paragraphs()[0].runs, [Run::new("Hello", bold()), Run::plain(" world")]);
    assert_eq!(t.insert(2, "XX", &bold()).unwrap(), 4);
    assert_eq!(t.paragraphs()[0].runs, [Run::new("HeXXllo", bold()), Run::plain(" world")]);
    assert_eq!(t.style_at(0), bold());
    assert_eq!(t.style_at(7), bold());
    assert_eq!(t.style_at(8), Style::default());
    check(&t);
    assert!(t.insert(99, "x", &Style::default()).is_err());
}

#[test]
fn a_line_break_splits_a_paragraph_and_a_list_goes_on() {
    let mut t = RichText::from_plain("one two");
    t.set_list(0, 0, ListKind::Bullet).unwrap();
    t.insert(3, "\nthree\n", &Style::default()).unwrap();
    assert_eq!(t.text(), "one\nthree\n two");
    assert!(t.paragraphs().iter().all(|p| p.list == ListKind::Bullet));
    check(&t);
}

#[test]
fn deleting_across_paragraphs_joins_them() {
    let mut t = RichText::from_plain("alpha\nbeta\ngamma");
    t.set_list(0, 0, ListKind::Numbered).unwrap();
    t.format(8, 13, &Format::Italic(true)).unwrap();
    t.delete(3, 8).unwrap();
    assert_eq!(t.text(), "alpta\ngamma");
    let p = &t.paragraphs()[0];
    assert_eq!(p.list, ListKind::Numbered);
    assert_eq!(p.runs, [Run::plain("alp"), Run::new("ta", Style { italic: true, ..Style::default() })]);
    // Order doesn't matter, past the end does.
    t.delete(5, 0).unwrap();
    assert_eq!(t.text(), "\ngamma");
    assert!(t.delete(0, 100).is_err());
    assert_eq!(t.text(), "\ngamma");
    t.delete(0, 6).unwrap();
    assert!(t.is_empty());
    check(&t);
}

#[test]
fn formatting_spans_paragraphs_and_neighbours_merge() {
    let mut t = RichText::from_plain("ab\ncd");
    t.format(1, 4, &Format::Underline(true)).unwrap();
    assert_eq!(t.paragraphs()[0].runs.len(), 2);
    assert_eq!(t.paragraphs()[1].runs.len(), 2);
    t.format(0, 5, &Format::Underline(true)).unwrap();
    assert_eq!(t.paragraphs()[0].runs.len(), 1);
    assert!(t.all(0, 5, |s| s.underline).unwrap());
    t.format(0, 5, &Format::Size(Some(200))).unwrap();
    assert_eq!(t.style_at(1).size, Some(MAX_SIZE));
    assert!(t.format(0, 1, &Format::Link(Some("javascript:alert(1)".into()))).is_err());
    t.format(0, 2, &Format::Link(Some("https://example.org".into()))).unwrap();
    assert_eq!(t.link_span(1), Some((0, 2)));
    assert_eq!(t.link_span(0), Some((0, 2)));
    assert_eq!(t.link_span(2), Some((0, 2)));
    assert_eq!(t.link_span(4), None);
    t.format(0, 5, &Format::Clear).unwrap();
    assert!(!t.has_formatting());
    check(&t);
}

#[test]
fn plain_text_part_has_markers_and_addresses() {
    let t = RichText::from_paragraphs(vec![
        Paragraph::new(vec![Run::plain("Agenda")], ListKind::None),
        Paragraph::new(vec![Run::plain("first")], ListKind::Numbered),
        Paragraph::new(vec![Run::plain("second")], ListKind::Numbered),
        Paragraph::new(vec![Run::plain("point")], ListKind::Bullet),
        Paragraph::new(vec![Run::plain("again")], ListKind::Numbered),
        Paragraph::new(
            vec![Run::new("site", link("https://example.org")), Run::plain(" or "), Run::new("example.org", link("https://example.org"))],
            ListKind::None,
        ),
        Paragraph::new(vec![Run::new("ada@example.org", link("mailto:ada@example.org"))], ListKind::None),
    ]);
    assert_eq!(t.to_plain(), "Agenda\n1. first\n2. second\n- point\n1. again\nsite <https://example.org> or example.org\nada@example.org");
}

#[test]
fn stored_documents_are_cleaned_when_read() {
    let json = r#"{"paragraphs":[
        {"runs":[{"text":"a\nb","bold":true},{"text":"","italic":true},{"text":"c","bold":true,"size":200,"link":"javascript:x"}],"list":"bullet"},
        {"runs":[{"text":"\u0000x\u0007"}]}
    ]}"#;
    let t: RichText = serde_json::from_str(json).unwrap();
    check(&t);
    assert_eq!(t.text(), "a\nbc\nx");
    assert_eq!(t.paragraphs()[1].list, ListKind::Bullet);
    assert_eq!(t.paragraphs()[1].runs.len(), 2);
    assert_eq!(t.paragraphs()[1].runs[1].style, Style { bold: true, size: Some(MAX_SIZE), ..Style::default() });
    let empty: RichText = serde_json::from_str(r#"{"paragraphs":[]}"#).unwrap();
    assert_eq!(empty, RichText::new());
    let back: RichText = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
    assert_eq!(back, t);
    assert!(serde_json::from_str::<RichText>(r#"{"paragraphs":[{"runs":[{"text":5}]}]}"#).is_err());
}

#[test]
fn huge_documents_are_capped() {
    let t = RichText::from_plain(&"x".repeat(MAX_CHARS + 10));
    assert_eq!(t.len(), MAX_CHARS);
    let t = RichText::from_plain(&"\n".repeat(MAX_PARAGRAPHS + 10));
    assert_eq!(t.paragraphs().len(), MAX_PARAGRAPHS);
    let mut t = RichText::from_plain(&"x".repeat(MAX_CHARS - 1));
    assert!(t.insert(0, "yy", &Style::default()).is_err());
    assert_eq!(t.len(), MAX_CHARS - 1);
    t.insert(0, "y", &Style::default()).unwrap();
    check(&t);
}

// ---- writing: RichBody ----

#[test]
fn auto_capitalization_counts_its_own_undo_step_without_counting_redo() {
    let mut body = RichBody::default();
    body.type_text("hello").unwrap();
    assert_eq!(body.undo_pushes(), 1);
    body.type_with_auto_capitalization(" ", "en").unwrap();
    assert_eq!(body.plain(), "Hello ");
    assert_eq!(body.undo_pushes(), 2);
    assert!(body.undo());
    assert_eq!(body.plain(), "hello ");
    assert_eq!(body.undo_pushes(), 2);
    assert!(body.redo());
    assert_eq!(body.plain(), "Hello ");
    assert_eq!(body.undo_pushes(), 2);
}

#[test]
fn auto_capitalization_respects_sentence_endings_and_existing_word_case() {
    for (before, typed, lang, expected) in [
        ("ready？", "\n", "en", "Ready？\n"),
        ("go！ ready。", " ", "en", "go！ Ready。 "),
        ("iPhone", " ", "en", "iPhone "),
        ("eBay", "\n", "en", "eBay\n"),
        ("ijs", " ", "nl", "IJs "),
        ("I ordered 2. please confirm", " ", "en", "I ordered 2. please confirm "),
        ("I ordered 2. please", " ", "en", "I ordered 2. Please "),
        ("2. item", " ", "en", "2. item "),
        ("Sejdeme se 18. listopadu", " ", "cs-CZ", "Sejdeme se 18. listopadu "),
        ("2026. november", " ", "hu_HU", "2026. november "),
        ("Spotkajmy się 18. listopada", " ", "pl", "Spotkajmy się 18. listopada "),
        ("Er kam am 18. des Monats", " ", "de", "Er kam am 18. des Monats "),
        ("We met on Tuesday. please", " ", "cs", "We met on Tuesday. Please "),
        ("Home vs. away", " ", "en", "Home vs. away "),
        ("Acme Inc. reported", " ", "en", "Acme Inc. reported "),
        ("See no. three", " ", "en", "See no. three "),
        ("Wir warten ca. drei", " ", "de", "Wir warten ca. drei "),
        ("Bitte ggf. nachfragen", " ", "de", "Bitte ggf. nachfragen "),
        ("Die Anlage evtl. nachreichen", " ", "de", "Die Anlage evtl. nachreichen "),
        ("J. user", " ", "en", "J. user "),
    ] {
        let mut body = RichBody::default();
        body.type_text(before).unwrap();
        body.type_with_auto_capitalization(typed, lang).unwrap();
        assert_eq!(body.plain(), expected, "{before:?}");
    }
}

#[test]
fn a_body_saved_as_plain_text_still_opens() {
    let b: RichBody = serde_json::from_str(r#""Dear Ada,\n\nThanks.""#).unwrap();
    assert_eq!(b.plain(), "Dear Ada,\n\nThanks.");
    let b2: RichBody = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
    assert_eq!(b2.text(), b.text());
    // A selection past the end is brought back.
    let b3: RichBody = serde_json::from_str(r#"{"text":{"paragraphs":[{"runs":[{"text":"ab"}]}]},"selection":{"anchor":9,"head":1}}"#).unwrap();
    assert_eq!(b3.selection(), Selection { anchor: 2, head: 1 });
    let b4: RichBody = serde_json::from_str("{}").unwrap();
    assert!(b4.text().is_empty());
}

#[test]
fn typing_is_one_undo_step_until_the_caret_moves() {
    let mut b = RichBody::default();
    for c in ["H", "e", "y"] {
        b.type_text(c).unwrap();
    }
    assert_eq!(b.plain(), "Hey");
    b.type_text("\n").unwrap();
    b.type_text("A").unwrap();
    b.select(0, 0).unwrap();
    b.type_text(">").unwrap();
    assert_eq!(b.plain(), ">Hey\nA");
    assert!(b.undo());
    assert_eq!(b.plain(), "Hey\nA");
    assert!(b.undo());
    assert_eq!(b.plain(), "Hey\n");
    assert!(b.undo());
    assert_eq!(b.plain(), "Hey");
    assert!(b.undo());
    assert_eq!(b.plain(), "");
    assert!(!b.undo());
    assert!(b.redo() && b.redo());
    assert_eq!(b.plain(), "Hey\n");
    assert_eq!(b.selection(), Selection::caret(4));
    // A new edit forgets what could be redone.
    b.type_text("x").unwrap();
    assert!(!b.can_redo());
}

#[test]
fn list_items_have_levels_numbered_level_by_level() {
    let item = |text: &str, list, level| Paragraph::new(vec![Run::plain(text)], list).at_level(level);
    let doc = RichText::from_paragraphs(vec![
        item("a", ListKind::Numbered, 0),
        item("a1", ListKind::Numbered, 1),
        item("a2", ListKind::Numbered, 1),
        item("dot", ListKind::Bullet, 2),
        item("a3", ListKind::Numbered, 1),
        item("b", ListKind::Numbered, 0),
        item("b1", ListKind::Numbered, 1),
        item("x", ListKind::Bullet, 1),
        item("b2", ListKind::Numbered, 1),
        item("plain", ListKind::None, 5),
        item("c", ListKind::Numbered, 99),
    ]);
    assert_eq!(numbers(doc.paragraphs()), [1, 1, 2, 0, 3, 2, 1, 0, 1, 0, 1]);
    assert_eq!(doc.paragraphs()[9].level, 5, "an ordinary paragraph keeps its indent (#1658)");
    assert_eq!(doc.paragraphs()[10].level, MAX_LEVEL);
    assert!(doc.to_plain().starts_with("1. a\n   1. a1\n   2. a2\n      - dot\n   3. a3\n2. b"));
    // Stored before levels: no level, 0; stored with a level out of bounds: the deepest.
    let old: RichText = serde_json::from_str(r#"{"paragraphs":[{"runs":[{"text":"x"}],"list":"bullet"}]}"#).unwrap();
    assert_eq!(old.paragraphs()[0].level, 0);
    let deep: RichText = serde_json::from_str(r#"{"paragraphs":[{"runs":[{"text":"x"}],"list":"bullet","level":200}]}"#).unwrap();
    assert_eq!(deep.paragraphs()[0].level, MAX_LEVEL);
    assert!(!serde_json::to_string(&old).unwrap().contains("level"));
}

#[test]
fn tab_and_shift_tab_move_items_between_levels() {
    let mut b = RichBody::from_plain("a\nb\nc");
    b.select(0, 5).unwrap();
    b.toggle_list(ListKind::Bullet).unwrap();
    b.select(2, 2).unwrap();
    for _ in 0..20 {
        b.indent(1).unwrap();
    }
    assert_eq!(b.text().paragraphs().iter().map(|p| p.level).collect::<Vec<_>>(), [0, MAX_LEVEL, 0]);
    assert!(!b.indent(1).unwrap(), "no deeper than the deepest");
    // Enter on an empty item a level deep goes a level out, then out of the list.
    b.select(5, 5).unwrap();
    b.type_text("\n").unwrap();
    b.indent(1).unwrap();
    assert_eq!(b.text().paragraphs()[3].level, 1);
    b.type_text("\n").unwrap();
    assert_eq!((b.text().paragraphs()[3].level, b.text().paragraphs()[3].list), (0, ListKind::Bullet));
    b.type_text("\n").unwrap();
    assert_eq!(b.text().paragraphs()[3].list, ListKind::None);
    // Shift+Tab: a level out; at the outermost level, out of the list.
    b.select(0, 5).unwrap();
    b.indent(-1).unwrap();
    assert_eq!(
        b.text().paragraphs().iter().map(|p| (p.list, p.level)).take(3).collect::<Vec<_>>(),
        [(ListKind::None, 0), (ListKind::Bullet, MAX_LEVEL - 1), (ListKind::None, 0)]
    );
    // The step is one undo.
    b.undo();
    assert_eq!(b.text().paragraphs()[1].level, MAX_LEVEL);
}

#[test]
fn links_are_made_put_in_and_removed() {
    let mut b = RichBody::from_plain("Read this.");
    b.select(5, 9).unwrap();
    assert!(b.set_link(Some("javascript:alert(1)")).is_err());
    assert!(!b.text().has_formatting());
    b.set_link(Some("https://example.org/a")).unwrap();
    assert_eq!(b.text().link_span(6), Some((5, 9)));
    b.select(7, 7).unwrap();
    b.set_link(None).unwrap();
    assert!(!b.text().has_formatting());
    // With nothing selected the address goes in as its own link, and typing after it is plain.
    b.select(10, 10).unwrap();
    b.type_text(" ").unwrap();
    b.set_link(Some("mailto:ada@example.org")).unwrap();
    assert_eq!(b.plain(), "Read this. ada@example.org");
    assert_eq!(b.text().style_at(b.text().len()).link.as_deref(), Some("mailto:ada@example.org"));
    b.type_text(" ok").unwrap();
    assert_eq!(b.text().style_at(b.text().len()).link, None);
    assert!(b.format(Format::Link(Some("data:x".into()))).is_err());
}

#[test]
fn failed_edits_change_nothing() {
    let mut b = RichBody::from_plain("abc");
    let before = b.clone();
    assert!(b.select(0, 9).is_err());
    assert!(b.delete(1, 9).is_err());
    assert!(b.paste(&RichText::from_plain(&"x".repeat(MAX_CHARS))).is_err());
    assert_eq!(b, before);
}

#[test]
fn undo_is_bounded() {
    let mut b = RichBody::default();
    for i in 0..(MAX_UNDO + 20) {
        b.select(0, 0).unwrap();
        b.type_text(&i.to_string()).unwrap();
    }
    let mut steps = 0;
    while b.undo() {
        steps += 1;
    }
    assert_eq!(steps, MAX_UNDO);
}

#[derive(Clone, Debug)]
enum Op {
    Select(usize, usize),
    Type(String),
    Paste(String, u8, u8),
    Backspace,
    Delete,
    Bold,
    Italic,
    Underline,
    Size(u8),
    Link(String),
    Unlink,
    List(u8),
    Indent(bool),
    Align(u8),
    Clear,
    Plain(String),
    Undo,
    Redo,
}

fn op() -> impl Strategy<Value = Op> {
    let text = || "[a-c \\n\\r\\t\\x00é]{0,6}";
    prop_oneof![
        (0usize..40, 0usize..40).prop_map(|(a, b)| Op::Select(a, b)),
        text().prop_map(Op::Type),
        (text(), 0u8..3, 0u8..3).prop_map(|(s, k, a)| Op::Paste(s, k, a)),
        Just(Op::Backspace),
        Just(Op::Delete),
        Just(Op::Bold),
        Just(Op::Italic),
        Just(Op::Underline),
        any::<u8>().prop_map(Op::Size),
        prop_oneof![Just("https://example.org".to_string()), Just("javascript:x".to_string()), "\\PC{0,8}"].prop_map(Op::Link),
        Just(Op::Unlink),
        (0u8..3).prop_map(Op::List),
        any::<bool>().prop_map(Op::Indent),
        (0u8..3).prop_map(Op::Align),
        Just(Op::Clear),
        text().prop_map(Op::Plain),
        Just(Op::Undo),
        Just(Op::Redo),
    ]
}

#[test]
fn a_signature_is_put_in_replaced_and_taken_out_as_paragraphs_of_its_own() {
    let mut t = RichText::from_plain("Hi there");
    t.put_signature(&RichText::from_plain("Avery\nLumen"), 2).unwrap();
    assert_eq!(t.to_plain(), "Hi\nAvery\nLumen\n there");
    assert_eq!((t.signature_start(), t.signature().map(|s| s.to_plain())), (Some(3), Some("Avery\nLumen".into())));
    let (before, sig, after) = t.around_signature().unwrap();
    assert_eq!(
        (before.map(|b| b.to_plain()), sig.to_plain(), after.map(|a| a.to_plain())),
        (Some("Hi".into()), "Avery\nLumen".into(), Some(" there".into()))
    );
    // Another replaces it, wherever asked to go.
    t.put_signature(&RichText::from_plain("Bo"), 0).unwrap();
    assert_eq!(t.to_plain(), "Hi\nBo\n there");
    t.remove_signature();
    assert_eq!((t.to_plain().as_str(), t.signature()), ("Hi\n there", None));
    // In a body, the caret after it moves with it; one before it stays.
    let mut b = RichBody::from_plain("Hi");
    b.put_signature(Some(&RichText::from_plain("Avery")), 2).unwrap();
    assert_eq!((b.plain().as_str(), b.selection().head), ("Hi\nAvery", 0));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Any edits in any order keep the document whole, and undoing all of them gives back the
    /// text it started with.
    #[test]
    fn any_edits_keep_the_document_whole(ops in proptest::collection::vec(op(), 0..40)) {
        let mut b = RichBody::from_plain("start\nhere");
        let start = b.text().clone();
        for op in ops {
            let _ = match op {
                Op::Select(a, h) => b.select(a, h),
                Op::Type(s) => b.type_text(&s),
                Op::Paste(s, k, a) => {
                    let kind = [ListKind::None, ListKind::Bullet, ListKind::Numbered][k as usize];
                    let align = [Align::Left, Align::Center, Align::Right][a as usize];
                    let pasted = RichText::from_plain(&s).paragraphs().iter().map(|p| Paragraph { list: kind, align, ..p.clone() }).collect();
                    b.paste(&RichText::from_paragraphs(pasted))
                }
                Op::Backspace => b.backspace(),
                Op::Delete => b.delete_forward(),
                Op::Bold => b.toggle_bold().map(|_| ()),
                Op::Italic => b.toggle_italic().map(|_| ()),
                Op::Underline => b.toggle_underline().map(|_| ()),
                Op::Size(n) => b.format(Format::Size(Some(n))),
                Op::Link(u) => b.set_link(Some(&u)),
                Op::Unlink => b.set_link(None),
                Op::List(k) => b.toggle_list([ListKind::None, ListKind::Bullet, ListKind::Numbered][k as usize]).map(|_| ()),
                Op::Indent(deeper) => b.indent(if deeper { 1 } else { -1 }).map(|_| ()),
                Op::Align(a) => b.set_align([Align::Left, Align::Center, Align::Right][a as usize]),
                Op::Clear => b.clear_formatting(),
                Op::Plain(s) => b.set_plain(&s),
                Op::Undo => { b.undo(); Ok(()) }
                Op::Redo => { b.redo(); Ok(()) }
            };
            check(b.text());
            prop_assert!(b.selection().end() <= b.text().len());
        }
        while b.undo() {}
        prop_assert_eq!(b.text(), &start);
    }

    /// Any documents, cleaned, survive being stored.
    #[test]
    fn documents_survive_storing(texts in proptest::collection::vec(("\\PC{0,8}", any::<bool>(), any::<u8>(), 0u8..3, any::<u8>(), 0u8..3), 1..8)) {
        let paragraphs = texts.into_iter().map(|(text, b, size, list, level, align)| Paragraph {
            runs: vec![Run::new(text, Style { bold: b, size: Some(size), ..Style::default() })],
            list: [ListKind::None, ListKind::Bullet, ListKind::Numbered][list as usize],
            level,
            align: [Align::Left, Align::Center, Align::Right][align as usize],
            signature: b,
        }).collect();
        let t = RichText::from_paragraphs(paragraphs);
        check(&t);
        let json = serde_json::to_string(&t).unwrap();
        prop_assert_eq!(serde_json::from_str::<RichText>(&json).unwrap(), t);
    }
}

#[test]
fn a_font_name_is_kept_to_what_a_font_family_can_carry() {
    // The same rules a message's own list is kept to, so what goes out comes back as it went.
    assert_eq!(Font::parse("  Calibri  "), Built::Calibri.font().into());
    // A name that isn't plain is left out, as a message's own list leaves it out; the rest of a
    // list is kept.
    assert_eq!(Font::parse("Fira; Code"), None);
    assert_eq!(Font::parse("<script>"), None);
    assert_eq!(Font::parse("a+b"), None);
    // A name of a list that isn't plain is left out and the rest kept, as a message's list is.
    assert_eq!(Font::parse("Fira Code, a+b").unwrap().list(), "fira code");
    assert_eq!(Font::parse(""), None);
    assert_eq!(Font::parse(",,, "), None);
    assert_eq!(Font::parse("!!!"), None);
    // A name too long for a `font-family` is no name, and a list is capped at eight families.
    let long = "z".repeat(33);
    assert_eq!(Font::parse(&long), None);
    let many: String = (0..20).map(|n| format!("f{n},")).collect();
    assert_eq!(Font::parse(&many).unwrap().list().split(',').count(), MAX_FONT_NAMES);
    // Junk of any size is refused, not worked through.
    assert_eq!(Font::parse(&"q".repeat(100_000)), None);
}
