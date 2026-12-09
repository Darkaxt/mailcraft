// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #308: what the search box offers for the word being typed.

use crate::search::{Query, Suggestion, suggestions};
use crate::{Category, Rgb};

fn categories() -> Vec<Category> {
    ["Red category", "Green category", "Blue category", "Project Atlas", "Grüße"]
        .iter()
        .map(|n| Category { name: n.to_string(), color: Rgb(1, 2, 3) })
        .collect()
}

/// What is offered with the cursor at the end of `q`.
fn offered(q: &str) -> Vec<String> {
    offered_at(q, q.len())
}

fn offered_at(q: &str, cursor: usize) -> Vec<String> {
    suggestions(q, cursor, &categories()).into_iter().map(|s| s.label).collect()
}

fn first(q: &str) -> Suggestion {
    suggestions(q, q.len(), &categories()).into_iter().next().unwrap_or_else(|| panic!("nothing offered for {q:?}"))
}

/// The start of a keyword offers the keyword and its colon, a `-` before it kept; each keyword
/// once, by its first name.
#[test]
fn the_start_of_a_keyword_offers_it() {
    assert_eq!(offered("cat"), ["category:"]);
    assert_eq!(offered("-cat"), ["-category:"]);
    assert_eq!(offered("CAT"), ["category:"]);
    assert_eq!(offered("c"), ["cc:", "case:", "category:"]);
    assert_eq!(offered("ha"), ["has:"]);
    assert_eq!(offered("to"), ["to:"]);
    assert_eq!(offered("rec"), ["received:"]);
    assert_eq!(first("budget cat").text, "category:");
    assert_eq!(first("budget cat").range, 7..10);
    // Words that start no keyword, a word in quotes, and text with a colon that is no keyword.
    for q in ["budget", "", "-", "\"fro", "re:", "x cat ", "categoryx", "Đ", "10:30"] {
        assert!(offered(q).is_empty(), "{q}");
    }
}

/// Hostile cursors: past the end, inside a character; never a panic.
#[test]
fn any_cursor_is_safe() {
    for q in ["Đcat", "category:Grü", "\u{301}is:", "-", ""] {
        for c in [0, 1, 2, q.len(), usize::MAX] {
            for s in suggestions(q, c, &categories()) {
                assert!(q.get(s.range.clone()).is_some(), "{q} {c}");
            }
        }
    }
    assert_eq!(offered_at("cat", usize::MAX), ["category:"]);
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(512))]
}

/// Each keyword the search reads is offered from its start, except the other names of one that
/// is. Each value offered after `is:` and `has:` is read as that keyword's, not as text.
#[test]
fn what_is_offered_is_what_the_search_reads() {
    const OTHER_NAMES: [&str; 8] = ["categories", "labels", "attachments", "hasattachment", "hasattachments", "sent", "tags", "folders"];
    for k in crate::search::KEYWORDS.iter().filter(|k| !OTHER_NAMES.contains(k)) {
        assert!(offered(k).contains(&format!("{k}:")), "{k}: is not offered");
    }
    for keyword in ["is:", "has:"] {
        let values = offered(keyword);
        assert!(!values.is_empty(), "{keyword}");
        for v in values {
            let q = format!("{keyword}{v}");
            assert_ne!(Query::parse(&q), Query::parse(&format!("\"{q}\"")), "{q} is read as text");
        }
    }
}
