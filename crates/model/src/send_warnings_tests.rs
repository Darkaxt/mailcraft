// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Send warnings (#509): each rule, when it asks and, as much, when it doesn't.
//!
//! The people and domains are invented.

use std::collections::HashSet;

use proptest::prelude::*;

use crate::send_warnings::{SendWarning, check, has_outsiders, lookalike, outsiders_to_bcc};
use crate::sender_warnings::{Facts, FactsBuilder};
use crate::{Account, Address};

/// Avery at Lumen, who keeps Maya and Dev as contacts and has written to Lin at Harbor Works and
/// to a friend at a public provider.
fn facts() -> Facts {
    let me = Account { email: "avery@lumen.example".into(), display_name: "Avery Quinn".into(), ..Account::default() };
    let mut b = FactsBuilder::default().accounts([&me]);
    b.known("maya.okafor@lumen.example", "Maya Okafor");
    b.known("dev.patel@example.org", "Dev Patel");
    b.known("lin.zhao@harborworks.example", "");
    b.known("sam.friend@gmail.com", "");
    b.build()
}

fn to(list: &[&str]) -> Vec<Address> {
    list.iter().map(|a| Address::new("", *a)).collect()
}

fn kinds(to_: &[&str], cc: &[&str], bcc: &[&str]) -> Vec<&'static str> {
    check(&to(to_), &to(cc), &to(bcc), &facts(), &HashSet::new()).iter().map(SendWarning::kind).collect()
}

// ---- lookalike recipients ----

#[test]
fn a_domain_one_character_away_is_asked_about() {
    let f = facts();
    assert_eq!(lookalike(&f, "lin.zhao@harborwork.example").as_deref(), Some("harborworks.example"));
    assert_eq!(lookalike(&f, "accounts@harb0rworks.example").as_deref(), Some("harborworks.example"));
    // Two letters side by side swapped is one edit; two edits away is somebody else.
    assert_eq!(lookalike(&f, "lin.zhao@harbowrorks.example").as_deref(), Some("harborworks.example"));
    assert_eq!(lookalike(&f, "lin.zhao@harbrowoks.example"), None);
    assert_eq!(lookalike(&f, "lin.zhao@hrabrorks.example"), None);
    // A typo of a public provider's domain too.
    assert_eq!(lookalike(&f, "sam.friend@gmial.com").as_deref(), Some("gmail.com"));
    assert_eq!(kinds(&["lin.zhao@harborwork.example"], &[], &[]), ["lookalikeRecipient"]);
}

#[test]
fn a_look_alike_character_in_the_domain_is_asked_about() {
    // Cyrillic а in place of the Latin a.
    assert_eq!(lookalike(&facts(), "lin.zhao@h\u{430}rborworks.example").as_deref(), Some("harborworks.example"));
}

#[test]
fn a_tag_or_dots_gmail_ignores_hide_no_lookalike() {
    // `sam.friend@gmail.com` is known; padding the part before the @ out of the length compared
    // hides nothing.
    let f = facts();
    for padded in ["sam.friend1+re@gmail.com", "sam.fr1end+x@gmail.com", "s.a.m.friend1@gmail.com", "samfriend1+a.b.c@gmail.com"] {
        assert_eq!(lookalike(&f, padded).as_deref(), Some("sam.friend@gmail.com"), "{padded}");
    }
    // Where the provider doesn't ignore dots, a tag still is no part of the mailbox.
    assert_eq!(lookalike(&f, "maya.okafur+news@lumen.example").as_deref(), Some("maya.okafor@lumen.example"));
    // The known person's own tag, or Gmail dots, is their own mailbox.
    for same in ["sam.friend+re@gmail.com", "s.a.m.f.r.i.e.n.d+x@gmail.com", "maya.okafor+news@lumen.example"] {
        assert_eq!(lookalike(&f, same), None, "{same}");
    }
}

#[test]
fn what_is_known_is_never_asked_about() {
    let f = facts();
    for same in [
        "maya.okafor@lumen.example",
        "Maya.Okafor@LUMEN.example",
        " maya.okafor@lumen.example ",
        "dev.patel@example.org",
        "avery@lumen.example",
        "AVERY@lumen.example",
        // The owner's organisation's domain is known, so a new colleague there is nobody's lookalike.
        "jordan.reyes@lumen.example",
        // Somebody at a known domain whose name is nobody's.
        "accounts@harborworks.example",
        // A domain nobody here writes to, and like no known one.
        "hello@brightfield.example",
    ] {
        assert_eq!(lookalike(&f, same), None, "{same}");
    }
    assert!(kinds(&["maya.okafor@lumen.example", "Dev.Patel@Example.org"], &["lin.zhao@harborworks.example"], &[]).is_empty());
}

#[test]
fn bcc_recipients_are_looked_at_for_lookalikes() {
    assert_eq!(kinds(&[], &[], &["lin.zhao@harborwork.example"]), ["lookalikeRecipient"]);
    // Once each, however often it is named.
    assert_eq!(kinds(&["lin.zhao@harborwork.example"], &["LIN.ZHAO@harborwork.example"], &[]), ["lookalikeRecipient"]);
}

// ---- outsiders who would see each other ----

const FIVE_AT_TWO: [&str; 5] =
    ["a.one@brightfield.example", "b.two@brightfield.example", "c.three@brightfield.example", "d.four@corvid.example", "e.five@corvid.example"];

#[test]
fn five_outsiders_at_two_domains_are_asked_about() {
    assert_eq!(kinds(&FIVE_AT_TWO, &[], &[]), ["outsidersSeeEachOther"]);
    // To and Cc together.
    assert_eq!(kinds(&FIVE_AT_TWO[..2], &FIVE_AT_TWO[2..], &[]), ["outsidersSeeEachOther"]);
    let w = check(&to(&FIVE_AT_TWO), &[], &[], &facts(), &HashSet::new());
    assert_eq!(w[0], SendWarning::Outsiders { count: 5, domains: 2, addresses: FIVE_AT_TWO.iter().map(|a| a.to_string()).collect() });
    assert_eq!(w[0].json()["count"], 5);
    assert!(has_outsiders(&w));
}

#[test]
fn move_to_bcc_takes_only_the_outsiders_and_keeps_their_names() {
    let f = facts();
    let mut to_line = vec![Address::new("Maya Okafor", "maya.okafor@lumen.example"), Address::new("Bea Two", "b.two@brightfield.example")];
    to_line.extend(to(&FIVE_AT_TWO[2..]));
    let cc = vec![Address::new("Al One", "a.one@brightfield.example"), Address::new("", "avery@lumen.example")];
    let bcc = to(&["e.five@corvid.example"]);
    let (t, c, b) = outsiders_to_bcc(&f, &to_line, &cc, &bcc);
    assert_eq!(t, vec![Address::new("Maya Okafor", "maya.okafor@lumen.example")]);
    assert_eq!(c, vec![Address::new("", "avery@lumen.example")]);
    let emails: Vec<&str> = b.iter().map(|a| a.email.as_str()).collect();
    assert_eq!(
        emails,
        ["e.five@corvid.example", "b.two@brightfield.example", "c.three@brightfield.example", "d.four@corvid.example", "a.one@brightfield.example"]
    );
    assert_eq!(b[1].name, "Bea Two");
    // Moved, nothing is left to ask about them.
    assert!(!has_outsiders(&check(&t, &c, &b, &f, &HashSet::new())));
}

#[test]
fn lookalikes_said_are_bounded() {
    let many: Vec<String> = (0..100).map(|i| format!("p{i}@harborwork.example")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let w = check(&to(&many), &[], &[], &facts(), &HashSet::new());
    assert_eq!(w.iter().filter(|w| w.kind() == "lookalikeRecipient").count(), crate::send_warnings::MAX_SAID);
}

proptest! {
    #[test]
    fn any_recipients_never_panic(lines in proptest::collection::vec("[ -~\u{80}-\u{2ff}]{0,40}", 0..30)) {
        let list: Vec<Address> = lines.iter().map(|l| Address::new("", l)).collect();
        let half = list.len() / 2;
        let f = facts();
        let _ = check(list.get(..half).unwrap_or_default(), list.get(half..).unwrap_or_default(), &list, &f, &HashSet::new());
        let _ = outsiders_to_bcc(&f, &list, &list, &list);
    }
}
