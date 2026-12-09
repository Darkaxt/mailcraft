// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #301: `from:`, `to:` and `cc:` with a whole address.

use crate::search::{Query, ServerField, ServerTerm};
use crate::{Address, Message};

fn msg() -> Message {
    Message {
        from: Address::new("Ada Lovelace", "ada@example.org"),
        to: vec![Address::new("Charles", "charles@example.org")],
        cc: vec![Address::new("", "team@example.org")],
        subject: "Budget review: Q4".into(),
        ..Default::default()
    }
}

fn from(email: &str) -> Message {
    Message { from: Address::new("Ada", email), ..msg() }
}

fn finds(q: &str, m: &Message) -> bool {
    Query::parse(q).matches(m, 0)
}

/// A whole address finds that address and no other, ignoring case; anything else after the
/// keyword matches words as before.
#[test]
fn a_whole_address_finds_that_address_alone() {
    for q in ["from:ada@example.org", "from:\"ada@example.org\"", "from: ADA@Example.ORG", "FROM:ada@example.org"] {
        // As kept, with the spaces a message may have round it.
        let spaced = Message { from: Address { name: "Ada".into(), email: " Ada@Example.org ".into() }, ..msg() };
        assert!(finds(q, &from("ada@example.org")) && finds(q, &spaced), "{q}");
        for near in ["adam@example.org", "ada.smith@example.org", "ada@example.org.example", "ada@example.com", "xada@example.org"] {
            assert!(!finds(q, &from(near)), "{q} found {near}");
        }
    }
    // Not the sender: in To or Cc, by their own keyword.
    assert!(!finds("from:charles@example.org", &msg()) && finds("to:charles@example.org", &msg()) && !finds("to:charl@example.org", &msg()));
    let copied = Message { cc: vec![Address::new("Kit", "kit@example.org")], ..msg() };
    assert!(finds("cc:KIT@example.org", &copied) && !finds("to:kit@example.org", &copied));
    assert!(!finds("-from:ada@example.org", &msg()) && finds("-from:adam@example.org", &msg()));
    // A part of one is words, as before: a word starts a word.
    assert!(finds("from:ada", &from("adam@example.org")) && finds("from:example.org", &msg()));
    assert!(finds("from:\"Ada Lovelace\"", &msg()) && !finds("from:\"ada love\"", &msg()), "quotes require complete words");
    // Accents written either way stay as they are.
    let decomposed = "u\u{0308}nal@bu\u{0308}cher.example";
    assert!(finds(&format!("from:{decomposed}"), &from(decomposed)) && !finds(&format!("from:{decomposed}"), &from("unal@bucher.example")));
    // Only ASCII letters change case (the compared key is ASCII-lowercased): ASCII in either case
    // is one address; other letters in another case, or a final sigma, are another.
    assert!(finds("from:ADA@Example.ORG", &from("ada@example.org")));
    assert!(!finds("from:İpek@example.org", &from("i̇pek@example.org")));
    assert!(!finds("from:οσ@example.org", &from("ΟΣ@example.org")) && !finds("from:ΟΣ@example.org", &from("οσ@example.org")));
    assert!(finds("from:οσ@example.org", &from("οσ@EXAMPLE.org")));
    // An international domain in `xn--` form and in its own letters are two addresses.
    assert!(
        !finds("from:ada@xn--bcher-kva.example", &from("ada@bücher.example"))
            && !finds("from:ada@bücher.example", &from("ada@xn--bcher-kva.example"))
    );
    // A message with no sender address is found by no address.
    assert!(!finds("from:ada@example.org", &from("")) && !finds("from:ada@example.org", &Message::default()));
}

#[test]
fn explicit_case_sensitive_addresses_preserve_the_typed_spelling() {
    let exact = from(" Ada@Example.org ");
    for field in ["from", "to", "cc", "transportfrom"] {
        let message = Message { to: vec![exact.from.clone()], cc: vec![exact.from.clone()], ..exact.clone() };
        assert!(finds(&format!("case:sensitive {field}:Ada@Example.org"), &message), "{field}");
        assert!(!finds(&format!("case:sensitive {field}:ada@example.org"), &message), "{field}");
        assert!(finds(&format!("case:insensitive {field}:ada@example.org"), &message), "{field}");
        assert!(!finds(&format!("case:sensitive -{field}:Ada@Example.org"), &message), "{field}");
    }
}

/// The server is given the address whole, and what it finds is looked at here too, so that both
/// searches give the same answer.
#[test]
fn a_server_is_given_the_address_whole_and_its_results_are_checked() {
    let split = Query::parse("from:Ada@Example.org budget").for_server();
    assert_eq!(
        split.terms,
        [
            ServerTerm::Words { field: Some(ServerField::From), words: vec!["ada@example.org".into()] },
            ServerTerm::Words { field: None, words: vec!["budget".into()] },
        ]
    );
    assert_eq!(split.local.len(), 1);
    assert!(split.local.matches(&msg(), 0) && !split.local.matches(&from("adam@example.org"), 0));
    // More round an address is words here, and a server would read the address in it as that
    // address: it stays here alone, and still finds the words.
    let words = Query::parse("from:<ada@example.org> budget").for_server();
    assert_eq!(words.terms, [ServerTerm::Words { field: None, words: vec!["budget".into()] }]);
    assert!(words.local.len() == 1 && words.local.matches(&from("adam@example.org"), 0));
    // One too long for a server's word, or with what a server's search can't take, stays here
    // alone, and still finds it.
    let long = format!("{}@example.org", "a".repeat(70));
    for address in [long.as_str(), "ada!news@example.org"] {
        let split = Query::parse(&format!("from:{address} budget")).for_server();
        assert_eq!(split.terms, [ServerTerm::Words { field: None, words: vec!["budget".into()] }], "{address}");
        assert!(split.local.matches(&from(address), 0) && !split.local.matches(&msg(), 0), "{address}");
    }
}

/// A plus-address stays in one piece, for the server too; elsewhere `+` parts words.
#[test]
fn a_plus_address_stays_whole() {
    let split = Query::parse("from:ada+news@example.org budget").for_server();
    assert_eq!(split.terms[0], ServerTerm::Words { field: Some(ServerField::From), words: vec!["ada+news@example.org".into()] });
    assert!(split.local.matches(&from("ada+news@example.org"), 0) && !split.local.matches(&msg(), 0));
    assert!(!finds("from:ada+news@example.org", &from("ada+other@example.org")));
    // Typed as a word of its own, or among others: one word for the server.
    let bare = Query::parse("ada+news@example.org").for_server();
    assert_eq!(bare.terms, [ServerTerm::Words { field: None, words: vec!["ada+news@example.org".into()] }]);
    let among = Query::parse("subject:\"from ada+news@example.org today\"").for_server();
    assert!(among.terms.is_empty());
    let exact = Message { subject: "from ada+news@example.org today".into(), ..msg() };
    assert!(among.local.matches(&exact, 0));
    assert!(!among.local.matches(&Message { subject: "from ada news@example.org today".into(), ..msg() }, 0));
    // Not an address: `+` parts it, as every other mark does.
    let words = Query::parse("c+plus +budget+").for_server();
    assert_eq!(words.terms[0], ServerTerm::Words { field: None, words: vec!["c".into(), "plus".into()] });
    assert_eq!(words.terms[1], ServerTerm::Words { field: None, words: vec!["budget".into()] });
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(256))]
}
