// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Whole-crate properties: what is written reads back the same, and no text makes the reader panic.

use mailcraft_model::{Contact, Labeled, PostalAddress};
use mailcraft_time::Date;
use proptest::prelude::*;

use crate::{parse, write};

/// What reading back gives for a written contact: no id, and the name the card was written under.
fn as_read(c: &Contact) -> Contact {
    Contact { id: 0, display_name: c.name(), ..c.clone() }
}

fn round_trip(contacts: &[Contact]) -> Vec<Contact> {
    parse(&write(&contacts.iter().collect::<Vec<_>>()))
}

fn sample_contacts() -> Vec<Contact> {
    let nadia = Contact {
        id: 12,
        display_name: "Dr. Nadia Okafor".into(),
        first: "Nadia".into(),
        middle: "Chidi Rose".into(),
        last: "Okafor".into(),
        nickname: "Nadi, \"the planner\"".into(),
        company: "Example Research, Inc.".into(),
        title: "Lead Scientist; Field".into(),
        department: "Field Lab \\ Unit 7".into(),
        emails: vec![
            Labeled::new("work", "nadia.okafor@example.org"),
            Labeled::new("", "nadia@example.org"),
            Labeled::new("Family", "nadia@family.example.org"),
            Labeled::new("mobile", "nadia@phone.example.org"),
        ],
        phones: vec![
            Labeled::new("mobile", "+1 (555) 010-0142"),
            Labeled::new("work", "+1 555 010 0143"),
            Labeled::new("home", "+1 555 010 0144"),
            Labeled::new("fax", "+1 555 010 0145"),
            Labeled::new("pager", "+1 555 010 0146"),
            Labeled::new("other", "+1 555 010 0147"),
            Labeled::new("", "+1 555 010 0148"),
            Labeled::new("Car; old, blue", "+1 555 010 0149"),
        ],
        addresses: vec![
            PostalAddress {
                label: "work".into(),
                street: "Suite 300, 41 Harbor Road".into(),
                city: "Riverton".into(),
                region: "CA".into(),
                postal_code: "94000".into(),
                country: "USA".into(),
            },
            PostalAddress { label: "home".into(), street: "7; Rue de l'Étang".into(), city: "Saint-Rémy".into(), ..Default::default() },
            PostalAddress { label: "Cabin".into(), country: "Norway".into(), ..Default::default() },
            PostalAddress { postal_code: "12345".into(), ..Default::default() },
        ],
        websites: vec!["https://example.org/~nadia?a=1,2;b=3".into(), "example.org".into()],
        birthday: Date::new(1985, 4, 12),
        notes: "Met at the 2024 symposium.\nPrefers e-mail, not calls; never on Fridays.\n\n\tC:\\notes\\nadia.txt\n".into(),
        categories: vec!["Research".into(), "Field Team, West".into()],
        favorite: true,
        uid: "7f1c2f6e-0001-4a5b-9c3d-000000000042".into(),
        ..Default::default()
    };
    let unnamed = Contact {
        id: 13,
        first: "Jürgen".into(),
        last: "Müller".into(),
        phones: vec![Labeled::new("mobile", "+49 170 5550101")],
        ..Default::default()
    };
    let company =
        Contact {
            id: 14, company: "東京デザイン株式会社".into(), websites: vec!["https://design.example.org".into()], ..Default::default()
        };
    let address_only = Contact { id: 15, emails: vec![Labeled::new("other", "someone@example.org")], ..Default::default() };
    let bare = Contact { id: 16, favorite: true, ..Default::default() };
    let emoji = Contact {
        id: 17,
        display_name: "Zoë 🎉 “Zed” Ødegård".into(),
        notes: " leading and trailing spaces stay ".into(),
        birthday: Date::new(2000, 2, 29),
        ..Default::default()
    };
    vec![nadia, unnamed, company, address_only, bare, emoji]
}

#[test]
fn sample_contacts_round_trip() {
    let contacts = sample_contacts();
    let back = round_trip(&contacts);
    assert_eq!(back, contacts.iter().map(as_read).collect::<Vec<_>>());
    assert_eq!(back[1].display_name, "Jürgen Müller");
    assert_eq!(back[3].display_name, "someone@example.org");
    assert_eq!(back[4].display_name, "");
    // What was read writes the same text again.
    let text = write(&back.iter().collect::<Vec<_>>());
    assert_eq!(parse(&text), back);
    assert_eq!(write(&parse(&text).iter().collect::<Vec<_>>()), text);
}

#[test]
fn cards_from_other_programs_survive_a_round_trip() {
    // A 2.1 card read, written as 3.0 and read again says the same.
    let old = "BEGIN:VCARD\r\nVERSION:2.1\r\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:M=C3=BCller;J=C3=BCrgen\r\nTEL;WORK;VOICE:+49 30 5550100\r\nTEL;CELL:+49 170 5550101\r\n\
EMAIL;PREF;INTERNET:jm@example.org\r\nADR;HOME:;;Gartenweg 12, Hinterhaus;Berlin;;10115;Deutschland\r\nNOTE;ENCODING=QUOTED-PRINTABLE:Zeile eins=0D=0AZeile =\r\nzwei\r\nEND:VCARD\r\n";
    let first = parse(old);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].notes, "Zeile eins\nZeile zwei");
    assert_eq!(first[0].addresses[0].street, "Gartenweg 12, Hinterhaus");
    assert_eq!(round_trip(&first), first.iter().map(as_read).collect::<Vec<_>>());
}

/// One line of text as a contact field holds it: printable, trimmed.
fn line() -> impl Strategy<Value = String> {
    prop_oneof!["(\\PC|[;,\\\\:\"^=.]){0,24}", "[ -~]{0,60}", Just(String::new())].prop_map(|s| s.trim().to_string())
}

fn label(known: &'static [&'static str]) -> impl Strategy<Value = String> {
    prop_oneof![proptest::sample::select(known).prop_map(str::to_string), Just(String::new()), line()]
}

fn valid_text() -> String {
    write(&sample_contacts().iter().collect::<Vec<_>>())
}

/// Whatever the reader gives must also be writable and readable again.
fn survives(text: &str) -> Vec<Contact> {
    let contacts = parse(text);
    let again = write(&contacts.iter().collect::<Vec<_>>());
    let _ = parse(&again);
    contacts
}

proptest! {
    #[test]
    fn a_damaged_card_never_panics(cuts in proptest::collection::vec((any::<prop::sample::Index>(), 0usize..40, 0u8..5, "\\PC{0,8}|[\r\n:;,=\"\\\\ .]{1,4}"), 1..6)) {
        let mut chars: Vec<char> = valid_text().chars().collect();
        for (index, length, kind, junk) in cuts {
            let from = index.index(chars.len().max(1)).min(chars.len());
            let to = from.saturating_add(length).min(chars.len());
            match kind {
                // Cut a piece out, overwrite it, insert junk, double a piece, or stop the text there.
                0 => drop(chars.drain(from..to)),
                1 => drop(chars.splice(from..to, junk.chars())),
                2 => drop(chars.splice(from..from, junk.chars())),
                3 => {
                    let piece: Vec<char> = chars[from..to].to_vec();
                    drop(chars.splice(from..from, piece));
                }
                _ => chars.truncate(from),
            }
        }
        let damaged: String = chars.into_iter().collect();
        prop_assert!(survives(&damaged).len() <= 64);
    }
}
