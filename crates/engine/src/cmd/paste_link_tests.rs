// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pasted web and mail addresses become links in an HTML message and in a signature (#1793).
//!
//! Plain text or HTML that only shows an address (`https://`, `http://`, `www.`, or
//! `name@host`) is a link the owner can follow. The words they see are that address, so the
//! plain-text part does not say it again in angle brackets. Typing on afterwards is not part of
//! the link, and one Undo takes the whole paste away. An address that is already a link keeps
//! the target it had. A plain-text message, an unsafe scheme, and a string that is not an
//! address stay ordinary text.

use mailcraft_model::RichText;
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::{Compose, Session, sample};

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn compose(s: &Session) -> &Compose {
    s.compose.as_ref().unwrap()
}

/// What was written above the signature the sample account adds.
fn mine(s: &Session) -> String {
    let text = compose(s).body.plain();
    text.split("\n\nAvery Quinn").next().unwrap_or("").to_string()
}

fn new_message() -> Session {
    let mut s = session();
    run(&mut s, "mail.new", json!({"to": "maya@lumen.example", "subject": "Links"}));
    run(&mut s, "compose.select", json!({"from": 0}));
    s
}

fn paste_text(s: &mut Session, text: &str) {
    run(s, "edit.paste", json!({"text": text}));
}

/// Where `shown` sits in `text`, as a character range.
fn place(text: &RichText, shown: &str) -> (usize, usize) {
    let plain = text.text();
    let byte = plain.find(shown).unwrap_or_else(|| panic!("{shown:?} is not in {plain:?}"));
    let start = plain[..byte].chars().count();
    (start, start + shown.chars().count())
}

/// `shown` is one link, to `href`, and nothing past its last character belongs to it.
fn require_link(text: &RichText, shown: &str, href: &str) {
    let (start, end) = place(text, shown);
    let mid = start + shown.chars().count() / 2;
    assert_eq!(text.link_span(mid), Some((start, end)), "{shown} in {}", text.text());
    let linked = text.all(start, end, |style| style.link.as_deref() == Some(href)).unwrap_or_else(|e| panic!("{e}"));
    assert!(linked, "{shown:?} should lead to {href}");
}

/// The anchor a sent HTML part uses for `shown` leading to `href`.
fn anchor(href: &str, shown: &str) -> String {
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    format!("<a href=\"{}\">{}</a>", escape(href), escape(shown))
}

#[test]
fn pasted_bare_urls_are_links_when_the_message_is_sent() {
    // A bare address is linked as itself. `www.` is written out as https. The scheme's letters
    // stay as they were pasted.
    let pasted = "\
https://example.org/path?a=1&b=2#frag
http://example.org
www.example.org
HTTP://EXAMPLE.ORG";
    let cases = [
        ("https://example.org/path?a=1&b=2#frag", "https://example.org/path?a=1&b=2#frag"),
        ("http://example.org", "http://example.org"),
        ("www.example.org", "https://www.example.org"),
        ("HTTP://EXAMPLE.ORG", "HTTP://EXAMPLE.ORG"),
    ];
    let mut s = new_message();
    paste_text(&mut s, pasted);
    assert_eq!(mine(&s), pasted);
    let text = compose(&s).body.text();
    for (shown, href) in cases {
        require_link(text, shown, href);
    }
    // The words already are the address, so plain text does not add `<href>` beside them.
    let plain = text.to_plain();
    for (shown, href) in cases {
        assert_eq!(plain.matches(shown).count(), 1, "{plain}");
        assert!(!plain.contains(&format!("<{href}>")), "{plain}");
    }

    let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
    let m = s.mailbox.message(id).unwrap();
    let sent = m.body.text.as_str();
    let html = m.body.html.as_deref().unwrap_or("");
    for (shown, href) in cases {
        assert_eq!(sent.matches(shown).count(), 1, "{sent}");
        assert!(!sent.contains(&format!("<{href}>")), "{sent}");
        assert!(html.contains(&anchor(href, shown)), "missing {} in {html}", anchor(href, shown));
    }
}

#[test]
fn prose_with_urls_punctuation_parentheses_and_mail_addresses_is_linked() {
    // The sentence's punctuation stays outside the link. A `)` closes the address only when the
    // address itself opened it. Each line is its own, and a mail address is a mailto link.
    let pasted = "\
See (https://example.org/a_(b))!
Also http://example.org, and www.example.org.
Write to ada@example.org.";
    let mut s = new_message();
    paste_text(&mut s, pasted);
    assert_eq!(mine(&s), pasted);
    let text = compose(&s).body.text();
    require_link(text, "https://example.org/a_(b)", "https://example.org/a_(b)");
    require_link(text, "http://example.org", "http://example.org");
    require_link(text, "www.example.org", "https://www.example.org");
    require_link(text, "ada@example.org", "mailto:ada@example.org");
    // The marks around those addresses belong to the sentence.
    let after = |shown: &str| {
        let (_, end) = place(text, shown);
        text.all(end, end + 1, |style| style.link.is_none()).unwrap_or(false)
    };
    assert!(after("https://example.org/a_(b)"), "the closing ) was swallowed");
    assert!(after("http://example.org"), "the comma was swallowed");
    assert!(after("www.example.org"), "the full stop was swallowed");
    assert!(after("ada@example.org"), "the full stop was swallowed");
}
