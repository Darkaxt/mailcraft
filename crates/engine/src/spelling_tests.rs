// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The spelling filter (#1797): addresses and links stay out, and the owner's words stay out.

use std::ops::Range;

use mailcraft_model::rich::{ListKind, Paragraph, Run};
use mailcraft_spell::HostChecker;

use crate::spelling::{Filter, MAX_PARAGRAPH_BYTES, check_paragraph};

/// The stand-in from the composer's tests: Italian, with ranges that are not words.
struct Italian;

impl HostChecker for Italian {
    fn locales(&self) -> Vec<String> {
        vec!["it-IT".to_string()]
    }

    fn check(&self, locale: &str, text: &str) -> Option<Vec<Range<usize>>> {
        if locale != "it-IT" {
            return None;
        }
        let mut ranges = vec![1..2, 1000..1001];
        for (at, word) in text.match_indices("sopratutto") {
            ranges.push(at..at + word.len());
        }
        Some(ranges)
    }

    fn suggest(&self, _locale: &str, _word: &str) -> Vec<String> {
        Vec::new()
    }
}

#[test]
fn spelling_offsets_exclude_links_addresses_and_signatures() {
    let mut link = Run::plain("sopratutto");
    link.style.link = Some("https://example.org".into());
    let paragraph = Paragraph::new(vec![Run::plain("È 📧 sopratutto sopratutto@example.org "), link], ListKind::None);
    let report = check_paragraph(&Italian, "it-IT", &paragraph, &Filter::default());
    assert!(report.available);
    assert_eq!(report.issues.len(), 1);
    assert_eq!(report.issues[0].span, 4..14);
    assert!(!check_paragraph(&Italian, "fr-FR", &paragraph, &Filter::default()).available);
    let signed = Paragraph { signature: true, ..paragraph };
    assert!(check_paragraph(&Italian, "it-IT", &signed, &Filter::default()).issues.is_empty());
}

#[test]
fn a_paragraph_over_the_cap_is_partial_and_unchecked() {
    let oversized = Paragraph::new(vec![Run::plain("a".repeat(MAX_PARAGRAPH_BYTES + 1))], ListKind::None);
    let report = check_paragraph(&Italian, "it-IT", &oversized, &Filter::default());
    assert!(report.partial);
    assert!(report.available);
    assert!(report.issues.is_empty());
}

#[test]
fn an_address_split_between_plain_and_linked_text_is_not_marked() {
    let mut suffix = Run::plain("@example.org");
    suffix.style.link = Some("mailto:sopratutto@example.org".into());
    let mut prefix = Run::plain("delivery@");
    prefix.style.link = Some("mailto:delivery@sopratutto.example".into());
    let paragraph = Paragraph::new(vec![Run::plain("sopratutto"), suffix, Run::plain(" "), prefix, Run::plain("sopratutto.example")], ListKind::None);
    assert!(check_paragraph(&Italian, "it-IT", &paragraph, &Filter::default()).issues.is_empty());
}
