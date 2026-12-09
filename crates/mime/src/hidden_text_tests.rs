// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the sender hid in the HTML of a message (#599) is kept apart from its text.
use crate::parse;

fn html_message(html: &str) -> Vec<u8> {
    format!("From: a@example.org\r\nSubject: s\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}").into_bytes()
}

#[test]
fn an_html_message_keeps_what_it_hides_apart() {
    let m = parse(&html_message(
        "<style>.pre{display:none}</style><div class=pre>Preview: open day on the 14th &nbsp;&zwnj;&nbsp;</div><p>The cheeses are here.</p>",
    ));
    assert_eq!(m.body.text, "The cheeses are here.");
    assert_eq!(m.hidden_text, "Preview: open day on the 14th");
    assert!(m.body.html.is_some());
}

#[test]
fn hidden_text_is_capped_and_a_hostile_message_reads() {
    let m = parse(&html_message(&format!("<div style='display:none'>{}</div><p>x</p>", "word ".repeat(200_000))));
    assert!(m.hidden_text.len() <= mailcraft_html::MAX_HIDDEN_TEXT);
    assert_eq!(m.body.text, "x");
}
