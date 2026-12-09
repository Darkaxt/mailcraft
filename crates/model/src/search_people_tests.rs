// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #308, part 2: the people the search box offers after `from:`, `to:` and `cc:`.

use std::cell::RefCell;

use crate::search::{Query, Suggestion, suggestions_with};
use crate::{Address, Message};

fn people() -> Vec<Address> {
    vec![Address::new("Ada Lovelace", "ada@example.org"), Address::new("Adam Smith", "adam@example.org"), Address::new("", "admin@example.org")]
}

/// What is offered with the cursor at the end of `q`, when every one of `people` could be what
/// was typed.
fn offered_from(q: &str, people: Vec<Address>) -> Vec<Suggestion> {
    suggestions_with(q, q.len(), &[], |_| people)
}

fn offered(q: &str) -> Vec<Suggestion> {
    offered_from(q, people())
}

fn labels(q: &str) -> Vec<String> {
    offered(q).into_iter().map(|s| s.label).collect()
}

/// `q` with `s` taken.
fn taken(q: &str, s: &Suggestion) -> String {
    format!("{}{}{}", &q[..s.range.start], s.text, &q[s.range.end..])
}

/// After `from:`, `to:` and `cc:`, the people found for what was typed, in their order, each by
/// name (or by address, without one); the address goes after the keyword, as it was typed: a
/// `-`, a capital, a space after the colon.
#[test]
fn after_from_to_and_cc_the_people_found() {
    for key in ["from", "to", "cc", "-from", "-to", "-cc", "From"] {
        assert_eq!(labels(&format!("{key}:ad")), ["Ada Lovelace", "Adam Smith", "admin@example.org"], "{key}");
        assert_eq!(offered(&format!("{key}:ad"))[0].text, format!("{key}:ada@example.org "));
    }
    let s = &offered("from:ad")[1];
    assert_eq!((s.address.as_deref(), s.color), (Some("adam@example.org"), None));
    assert_eq!(offered("from:ad")[2].address.as_deref(), Some("admin@example.org"));
    let q = "budget from: ad is:unread";
    let s = suggestions_with(q, 15, &[], |_| people()).remove(0);
    assert_eq!(taken(q, &s), "budget from:ada@example.org is:unread");
    // What was typed is what the people are looked for by: in quotes, a name with a space.
    let asked = RefCell::new(Vec::new());
    for q in ["from:ada", "to: \"ada lo", "cc:\"Ada\"", "-from:Grüß"] {
        suggestions_with(q, q.len(), &[], |typed| {
            asked.borrow_mut().push(typed.to_string());
            Vec::new()
        });
    }
    assert_eq!(asked.into_inner(), ["ada", "ada lo", "Ada", "Grüß"]);
}

/// Taken, a person's address finds that address and no other, and with a `-` leaves it out.
#[test]
fn a_person_taken_finds_that_address_alone() {
    let from = |email: &str| Message { from: Address::new("", email), ..Default::default() };
    let to = |email: &str| Message { to: vec![Address::new("", email)], ..Default::default() };
    for (q, m) in [
        ("from:ad", from("ADA@example.org")),
        ("to:ad", to("ada@example.org")),
        ("cc:ad", Message { cc: vec![Address::new("", "ada@example.org")], ..Default::default() }),
    ] {
        let query = Query::parse(&taken(q, &offered(q)[0]));
        assert!(query.is_address_term(0), "{q}");
        assert!(query.matches(&m, 0), "{q}");
    }
    let query = Query::parse(&taken("from:ad", &offered("from:ad")[0]));
    assert!(!query.matches(&from("adam@example.org"), 0) && !query.matches(&from("ada@example.org.evil"), 0));
    assert!(!Query::parse(&taken("-from:ad", &offered("-from:ad")[0])).matches(&from("ada@example.org"), 0));
    // A quoted name before the `@`, written so the search reads it back whole.
    let q = taken("from:a", &offered_from("from:a", vec![Address::new("", "\"ada smith\"@example.org")])[0]);
    assert!(Query::parse(&q).matches(&from("\"Ada Smith\"@example.org"), 0), "{q}");
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(512))]
}
