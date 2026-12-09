// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::reads;

#[test]
fn reads_are_told_from_writes_calls_names_and_comments() {
    let code = "let a = &m.body.text;\n\
        if self.body.text.is_empty() || body.text == x {}\n\
        m.body.text = String::new();\n\
        let r = c.body.text();\n\
        let s = m.body.text_hash;\n\
        let t = nobody.text;\n\
        // m.body.text in a comment\n\
        let u = m.body.text.len(); // and m.body.text after\n";
    assert_eq!(reads(code), 4);
    assert_eq!(reads(""), 0);
}

#[test]
fn strings_comments_and_line_breaks_neither_hide_a_read_nor_make_one() {
    // A URL in a string doesn't hide what follows it; a string or a block comment isn't a read.
    assert_eq!(reads("let u = \"https://example.org\"; let t = &m.body.text;"), 1);
    assert_eq!(reads("let s = \"m.body.text\"; /* m.body.text */ /* a /* nested */ m.body.text */"), 0);
    assert_eq!(reads("let s = r#\"m.body.text \"quoted\"\"#; let c = '\"'; let t = m.body.text;"), 1);
    // Spaces and line breaks around the dot.
    assert_eq!(reads("let t = &m.body . text;"), 1);
    assert_eq!(reads("let t = m\n    .body\n    .text\n    .clone();"), 1);
    assert_eq!(reads("m.body\n    .text = String::new();\nc.body\n    .text ()"), 0);
    // A lifetime is not a character literal.
    assert_eq!(reads("fn f<'a>(m: &'a Message) -> &'a str { &m.body.text }"), 1);
}

/// What the fourth review found slipping by (GHSA-xh67-66vf-wmp6): a body given in a list, a
/// tuple, a macro, a block or a cast; the shorthand field; the type by its path; any owner's name.
#[test]
fn a_body_given_whole_anywhere_counts() {
    for code in [
        "f(x, &m.body);",
        "f(x, m.body);",
        "let v = vec![m.body];",
        "let j = json!({\"b\": m.body});",
        "let b = { &m.body };",
        "let p = &m.body as *const _;",
        "let t = (1, m.body);",
        "let Message { body, .. } = m;",
        "let Message { id, body } = m;",
        "fn f(b: &mailcraft_model::Body) {}",
        "fn f(b: &crate :: Body) {}",
        "write(&reply.body);",
        "send(answer.body);",
        "fn raw<'a>(b: &'a mailcraft_model::Body) -> &'a str { x }",
        "fn raw<'a>(b: &'a mut Body) {}",
        "type B = mailcraft_model::Body;",
        "pub(crate) type B = Body;",
        "use mailcraft_model::Body as B;",
        "use mailcraft_model::{Body as B, Message};",
        "let m = Message { body: std::convert::identity::<Body>(b), ..Default::default() };",
        "let m = Message { body: Some(b).unwrap_or_default(), ..Default::default() };",
    ] {
        assert!(reads(code) >= 1, "{code}");
    }
    // Not these: a body's HTML, a field named longer, another struct's body, a path not a type.
    for code in [
        "let h = m.body.html;",
        "let Message { body_html, .. } = m;",
        "let Request { body, .. } = r;",
        "let t = mailcraft_model::Body::default;",
        "let h = ui.text_style_height(&egui::TextStyle::Body);",
        "type B = mailcraft_model::Body::Kind;",
        "let subtype = TextStyle::Body;",
        "use egui::TextStyle::Body as Paragraph;",
        "use egui::{TextStyle::Body as Paragraph};",
        "fn f(w: &When::Body) {}",
        "let b = m.body_size;",
        "let Message { html: m.body.html, .. } = m;",
        "let m = Message { subject: words(body, \"x\"), ..Default::default() };",
    ] {
        assert_eq!(reads(code), 0, "{code}");
    }
}

#[test]
fn a_body_brought_in_among_other_names_is_not_a_read() {
    for code in [
        "use mailcraft_model::{Address, Body, Message};",
        "pub use message::{Address, Attachment, Body, FlagStatus};",
        "pub(crate) use m::{A,\n    Body,\n    C};",
    ] {
        assert_eq!(reads(code), 0, "{code}");
    }
    assert_eq!(reads("pub(crate) fn f(v: Vec<Body>) {}"), 1);
}
