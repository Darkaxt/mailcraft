// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! People › Merge Duplicates (#506).

use mailcraft_model::{Contact, Id, Labeled};
use serde_json::{Value, json};

use super::{email_key, find, phone_key};
use crate::Session;

fn add(s: &mut Session, c: Contact) -> Id {
    s.mailbox.add_contact(c)
}

fn person(first: &str, last: &str, email: &str, phone: &str) -> Contact {
    Contact {
        first: first.into(),
        last: last.into(),
        emails: if email.is_empty() { vec![] } else { vec![Labeled::new("work", email)] },
        phones: if phone.is_empty() { vec![] } else { vec![Labeled::new("mobile", phone)] },
        ..Default::default()
    }
}

fn groups(s: &mut Session, params: Value) -> Vec<Value> {
    s.run("people.findDuplicates", &params).unwrap()["groups"].as_array().cloned().unwrap_or_default()
}

fn err(s: &mut Session, id: &str, params: Value) -> String {
    s.run(id, &params).map(|v| v.to_string()).unwrap_err().to_string()
}

#[test]
fn keys_compare_addresses_and_numbers() {
    assert_eq!(email_key("  Ada@Example.ORG "), Some("ada@example.org".into()));
    assert_eq!(email_key("not an address"), None);
    // Digits only, the last ten: national and international forms are one number.
    assert_eq!(phone_key("+44 20 7946 0000"), phone_key("020 7946 0000"));
    assert_eq!(phone_key("+1 (555) 010-0100"), phone_key("555.010.0100"));
    assert_ne!(phone_key("+1 555 010 0100"), phone_key("+1 555 010 0101"));
    // Too short to tell people apart.
    assert_eq!(phone_key("x 123456"), None);
    assert_eq!(phone_key("1234567").as_deref(), Some("1234567"));
    assert_eq!(phone_key(""), None);
    assert_eq!(phone_key(&"9".repeat(100_000)).map(|k| k.len()), Some(10));
}

#[test]
fn groups_by_shared_address_or_number_and_chains() {
    let mut s = Session::empty();
    let a = add(&mut s, person("Ada", "Lovelace", "ada@example.org", ""));
    let b = add(&mut s, Contact { company: "Analytical Engines".into(), ..person("Ada", "", " ADA@example.org", "+44 20 7946 0000") });
    let c = add(&mut s, person("A.", "Lovelace", "", "020 7946 0000"));
    let lone = add(&mut s, person("Grace", "Hopper", "grace@example.org", "1234"));
    let _short = add(&mut s, person("Short", "Code", "", "1234"));
    let (found, more) = find(&s.mailbox);
    assert_eq!(more, 0);
    assert_eq!(found.len(), 1, "{found:?}");
    let g = &found[0];
    assert_eq!(g.ids, vec![a, b, c]);
    assert!(!g.ids.contains(&lone));
    // The one with the most filled in is suggested.
    assert_eq!(g.keep, b);
    assert!(g.mergeable());
    assert_eq!(g.shares.len(), 2, "{:?}", g.shares);
    let listed = groups(&mut s, json!({}));
    assert_eq!(listed.len(), 1);
    assert!(listed[0]["fields"].as_array().unwrap().iter().any(|f| f["field"] == "first"));
}

#[test]
fn a_selection_is_one_group_whatever_it_shares() {
    let mut s = Session::empty();
    let a = add(&mut s, person("Ada", "", "a@example.org", ""));
    let b = add(&mut s, person("Bea", "", "b@example.org", ""));
    let g = groups(&mut s, json!({"ids": [a, b]}));
    assert_eq!(g.len(), 1);
    assert_eq!(g[0]["ids"], json!([a, b]));
    assert!(err(&mut s, "people.findDuplicates", json!({"ids": [a]})).contains("fewer than two"));
    assert!(err(&mut s, "people.findDuplicates", json!({"ids": [a, a]})).contains("twice"));
    assert!(err(&mut s, "people.findDuplicates", json!({"ids": [a, 999_999]})).contains("no contact"));
}
