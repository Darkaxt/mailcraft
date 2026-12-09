// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #367: what is in quotes is text, even when it reads like a keyword.

use crate::Message;
use crate::search::Query;

fn finds(q: &str, m: &Message) -> bool {
    Query::parse(q).matches(m, 0)
}

fn unread() -> Message {
    Message { read: false, subject: "Lunch".into(), ..Default::default() }
}

fn notes() -> Message {
    Message { read: true, subject: "Notes on is:unread".into(), ..Default::default() }
}

/// `"is:unread"` looks for the words, as `subject:"is:unread"` does, not for unread mail.
#[test]
fn a_keyword_in_quotes_is_text() {
    assert!(finds("\"is:unread\"", &notes()) && !finds("\"is:unread\"", &unread()));
    assert!(finds("is:unread", &unread()) && !finds("is:unread", &notes()), "without quotes, as before");
    let budget = Message { read: true, subject: "Budget from: ada".into(), ..Default::default() };
    assert!(finds("\"from: ada\"", &budget));
    // A `-` before the quotes leaves the words out; one inside them is text.
    assert!(!finds("-\"is:unread\"", &notes()) && finds("-\"is:unread\"", &unread()));
    assert!(!finds("\"-is:unread\"", &notes()) && !finds("\"-is:unread\"", &unread()));
    assert!(finds("\"-is:unread\"", &Message { subject: "Notes on -is:unread".into(), ..notes() }));
}

/// Literal punctuation needs complete local source, not provider tokenization.
#[test]
fn quoted_text_stays_local_even_when_other_terms_are_provider_searchable() {
    let split = Query::parse("\"is:unread\"").for_server();
    assert!(split.terms.is_empty());
    assert!(split.local.matches(&notes(), 0) && !split.local.matches(&unread(), 0));
    for clause in [
        r#"body:"is:unread""#,
        "header:trace",
        "attachmenttext:invoice",
        "case:sensitive from:Ada@example.org",
        "alias:shop@example.org",
        "originalfrom:sender@example.org",
    ] {
        let query = Query::parse(&format!("budget {clause}"));
        let split = query.for_server();
        assert!(split.terms.is_empty(), "{clause}");
        assert_eq!(split.local, query, "the whole query needs complete retained source: {clause}");
    }
}
