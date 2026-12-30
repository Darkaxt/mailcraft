// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Reading vCards (2.1, 3.0 and 4.0) into contacts.

use std::collections::HashMap;

use mailcraft_model::{Contact, Labeled, PostalAddress};
use mailcraft_time::Date;

use crate::lines::{ContentLine, Lines};
use crate::text::{base64_bytes, component, multi, quoted_printable, single, split, unescape};

/// Most cards read from one text.
pub(crate) const MAX_CARDS: usize = 100_000;
/// Most e-mail addresses, phone numbers, postal addresses or web sites kept per card.
const MAX_ITEMS: usize = 100;
const MAX_CATEGORIES: usize = 500;
/// Most group labels (`item1.X-ABLabel`) kept per card.
const MAX_LABELS: usize = 400;
/// Most characters of such a label kept: every entry of its group gets a copy.
const MAX_LABEL: usize = 1_000;
/// Deepest nesting of cards followed (a 2.1 `AGENT` holds a card of its own).
const MAX_DEPTH: usize = 8;
/// Most bytes of keys (`KEY`) kept from one text, all its cards together.
pub(crate) const MAX_KEY_BYTES: usize = 64 << 20;
/// Most bytes of pictures (`PHOTO`) kept from one text, all its cards together: each is at most
/// [`mailcraft_model::ContactPicture::MAX_BYTES`], so without this a file of many cards could
/// keep hundreds of MiB of them. A card past it is still read, without its picture.
pub(crate) const MAX_PICTURE_BYTES: usize = 64 << 20;

/// What the cards of one text may still keep, all of them together.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Room {
    /// Bytes of keys.
    pub keys: usize,
    /// Bytes of pictures.
    pub pictures: usize,
}

impl Room {
    /// What [`parse`] lets one text keep.
    pub(crate) const FULL: Room = Room { keys: MAX_KEY_BYTES, pictures: MAX_PICTURE_BYTES };
}

/// Parse one or many vCards (2.1, 3.0, 4.0). Never fails: junk gives an empty list, and a card
/// with nothing in it is skipped. Ids are left 0.
///
/// `FN` gives the display name; without one it stays empty and the model derives a name. A label
/// comes from `TYPE` (`work`, `home`, `other`, and for phones `mobile`, `fax`, `pager`), or from the
/// `X-ABLabel` of the property's group (`item1.X-ABLabel:Family`); it is empty when neither says
/// anything. An S/MIME certificate or OpenPGP public key (`KEY`) is kept as bytes when its bytes
/// have the shape of one, and the address of one as an address, never fetched; secret key
/// material is never kept (`crate::key`). A card with nothing but keys, or a picture, is skipped.
/// A photo given inline is kept when its bytes are a PNG, JPEG or GIF within the cap
/// (`crate::photo`); one given as an address is never fetched, and not kept. Logos, sounds and
/// unknown properties are skipped.
///
/// Work is bounded: at most 100 000 cards are read, 100 e-mail addresses, phone numbers, postal
/// addresses and web sites per card, 32 keys of at most 64 KiB per card and 64 MiB of keys in all,
/// one picture per card and 64 MiB of pictures in all, and what a line holds beyond 1 MiB is
/// dropped.
///
/// A file's bytes go through [`parse_bytes`], which reads raw 8-bit values in their `CHARSET`.
pub fn parse(text: &str) -> Vec<Contact> {
    parse_keeping(text, Room::FULL)
}

/// [`parse`], keeping at most what `room` allows of keys and pictures.
pub(crate) fn parse_keeping(text: &str, room: Room) -> Vec<Contact> {
    parse_telling(text, room, |_, _| {})
}

/// For each physical line of `text`, whether [`parse`] reads it in a vCard 2.1 card, where a fold
/// keeps its white space; nothing for the lines after the cards it reads ([`MAX_CARDS`]).
pub(crate) fn v21_lines(text: &str) -> Vec<bool> {
    let mut v21 = Vec::new();
    parse_telling(text, Room { keys: 0, pictures: 0 }, |lines, card| v21.extend(std::iter::repeat_n(card, lines)));
    v21
}

/// [`parse_keeping`], telling `seen` how many physical lines each logical line it reads takes and
/// whether it reads that line in a vCard 2.1 card.
fn parse_telling(text: &str, mut room: Room, mut seen: impl FnMut(usize, bool)) -> Vec<Contact> {
    let mut lines = Lines::new(text);
    // The cards that are open, outermost first, and the finished ones with the order they began in.
    let mut open: Vec<Card> = Vec::new();
    let mut done: Vec<(usize, Contact)> = Vec::new();
    let mut begun = 0usize;
    while done.len() < MAX_CARDS {
        let v21 = open.last().is_some_and(|card| card.v21);
        let before = lines.read();
        let Some(raw) = lines.next_line(v21) else { break };
        seen(lines.read().saturating_sub(before), v21);
        let Some(line) = ContentLine::parse(&raw) else { continue };
        let is_card = line.value.trim().eq_ignore_ascii_case("VCARD");
        match (line.name.as_str(), open.last_mut()) {
            ("BEGIN", _) if is_card => {
                // A card that never ended ends where too many are open.
                if open.len() >= MAX_DEPTH {
                    done.extend(open.pop().and_then(Card::finish));
                }
                open.push(Card { order: begun, ..Default::default() });
                begun = begun.saturating_add(1);
            }
            ("END", _) if is_card => done.extend(open.pop().and_then(Card::finish)),
            ("BEGIN", Some(card)) => card.foreign = card.foreign.saturating_add(1),
            ("END", Some(card)) => card.foreign = card.foreign.saturating_sub(1),
            (_, Some(card)) if card.foreign == 0 => card.apply(&line, &mut room),
            _ => {}
        }
    }
    // Cards without an END are still cards.
    while let Some(card) = open.pop() {
        done.extend(card.finish());
    }
    done.sort_by_key(|(order, _)| *order);
    done.into_iter().map(|(_, contact)| contact).take(MAX_CARDS).collect()
}

/// Parse a vCard file as [`parse`] does, from its bytes: a value written as raw 8-bit bytes
/// (vCard 2.1, `FN;CHARSET=WINDOWS-1250:…`) is read in the `CHARSET` of its property, and one
/// without a `CHARSET` as UTF-8 when it is valid UTF-8, else as Windows-1252.
pub fn parse_bytes(bytes: &[u8]) -> Vec<Contact> {
    parse(&crate::lines::text_from_bytes(bytes))
}

/// A card being read.
#[derive(Default)]
struct Card {
    /// Its place among the cards of the text.
    order: usize,
    /// `VERSION:2.1`: other folding, no comma lists.
    v21: bool,
    /// How deep inside a component that isn't a card the reader is.
    foreign: u32,
    contact: Contact,
    named: bool,
    /// E-mail addresses, phones and postal addresses, each with the group it was written in.
    emails: Vec<(String, Labeled)>,
    phones: Vec<(String, Labeled)>,
    addresses: Vec<(String, PostalAddress)>,
    /// `X-ABLabel` by group.
    labels: HashMap<String, String>,
}

impl Card {
    /// Take in one property; `room` is what keys and pictures may still take of the text's
    /// allowance.
    fn apply(&mut self, line: &ContentLine, room: &mut Room) {
        let v21 = self.v21;
        let contact = &mut self.contact;
        // One line of text, decoded and unescaped.
        let one = |line: &ContentLine| single(&unescape(&decoded(line)));
        match line.name.as_str() {
            "VERSION" => self.v21 = line.value.trim().starts_with("2."),
            "FN" if contact.display_name.is_empty() => contact.display_name = one(line),
            "N" if !self.named => {
                self.named = true;
                let value = decoded(line);
                let parts = split(&value, ';', 8);
                let part = |i: usize| parts.get(i).map(|p| component(p, " ", v21)).unwrap_or_default();
                (contact.last, contact.first, contact.middle) = (part(0), part(1), part(2));
            }
            "NICKNAME" if contact.nickname.is_empty() => contact.nickname = one(line),
            "ORG" if contact.company.is_empty() && contact.department.is_empty() => {
                let value = decoded(line);
                let parts = split(&value, ';', 16);
                contact.company = parts.first().map(|p| component(p, ", ", v21)).unwrap_or_default();
                contact.department = parts.iter().skip(1).map(|p| component(p, ", ", v21)).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ");
            }
            "TITLE" if contact.title.is_empty() => contact.title = one(line),
            "EMAIL" if self.emails.len() < MAX_ITEMS => {
                let value = without_scheme(&one(line), "mailto:");
                if !value.is_empty() {
                    self.emails.push((line.group.clone(), Labeled::new(place_label(&line.types()), value)));
                }
            }
            "TEL" if self.phones.len() < MAX_ITEMS => {
                let value = without_scheme(&one(line), "tel:");
                if !value.is_empty() {
                    self.phones.push((line.group.clone(), Labeled::new(phone_label(&line.types()), value)));
                }
            }
            "ADR" if self.addresses.len() < MAX_ITEMS => {
                let value = decoded(line);
                let parts = split(&value, ';', 8);
                let part = |i: usize| parts.get(i).map(|p| component(p, ", ", v21)).unwrap_or_default();
                // Post office box, extended address, street: the lines above the city.
                let lines = parts.get(2).map(|p| crate::text::street(p, ", ", v21)).unwrap_or_default();
                let street = [part(0), part(1), lines].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ");
                let address = PostalAddress {
                    label: place_label(&line.types()).into(),
                    street,
                    city: part(3),
                    region: part(4),
                    postal_code: part(5),
                    country: part(6),
                    ..Default::default()
                };
                if !address.is_empty() {
                    self.addresses.push((line.group.clone(), address));
                }
            }
            "URL" if contact.websites.len() < MAX_ITEMS => {
                let value = one(line);
                if !value.is_empty() {
                    contact.websites.push(value);
                }
            }
            "BDAY" if contact.birthday.is_none() => contact.birthday = birthday(&line.value),
            "NOTE" => {
                let note = multi(&unescape(&decoded(line)));
                if !note.is_empty() {
                    if !contact.notes.is_empty() {
                        contact.notes.push('\n');
                    }
                    contact.notes.push_str(&note);
                }
            }
            "CATEGORIES" => {
                let value = decoded(line);
                let room = MAX_CATEGORIES.saturating_sub(contact.categories.len());
                contact
                    .categories
                    .extend(split(&value, ',', MAX_CATEGORIES).into_iter().map(|c| single(&unescape(c))).filter(|c| !c.is_empty()).take(room));
            }
            "UID" if contact.uid.is_empty() => contact.uid = one(line),
            "KEY" if contact.keys.len() < Contact::MAX_KEYS && room.keys > 0 => {
                if let Some(key) = crate::key::read(line) {
                    let cost = key.data.len().saturating_add(key.uri.len());
                    if cost <= room.keys && !contact.keys.contains(&key) {
                        room.keys = room.keys.saturating_sub(cost);
                        contact.keys.push(key);
                    }
                }
            }
            "PHOTO" if contact.picture.is_none() && room.pictures > 0 => {
                // One past what is left is dropped; the card is read on.
                if let Some(picture) = crate::photo::read(line).filter(|p| p.data.len() <= room.pictures) {
                    room.pictures = room.pictures.saturating_sub(picture.data.len());
                    contact.picture = Some(picture);
                }
            }
            "X-FAVORITE" | "X-MAILCRAFT-FAVORITE" => {
                contact.favorite |= matches!(line.value.trim().to_ascii_uppercase().as_str(), "TRUE" | "YES" | "1")
            }
            "X-ABLABEL" if !line.group.is_empty() && self.labels.len() < MAX_LABELS => {
                let label = one(line);
                // The built-in labels of the program that invented this are wrapped: `_$!<Work>!$_`.
                let label = label.strip_prefix("_$!<").and_then(|l| l.strip_suffix(">!$_")).map(str::to_lowercase).unwrap_or(label);
                let label = label.chars().take(MAX_LABEL).collect();
                self.labels.entry(line.group.clone()).or_insert(label);
            }
            _ => {}
        }
    }

    /// The contact with the place it began at; `None` for a card with nothing in it.
    fn finish(self) -> Option<(usize, Contact)> {
        let Card { order, mut contact, emails, phones, addresses, labels, .. } = self;
        // A label given to a group says more than the property's type.
        let label = |group: &str, own: String| labels.get(group).filter(|_| !group.is_empty()).cloned().unwrap_or(own);
        contact.emails = emails.into_iter().map(|(group, e)| Labeled { label: label(&group, e.label), value: e.value }).collect();
        contact.phones = phones.into_iter().map(|(group, p)| Labeled { label: label(&group, p.label), value: p.value }).collect();
        contact.addresses = addresses.into_iter().map(|(group, a)| PostalAddress { label: label(&group, a.label.clone()), ..a }).collect();
        // Keys or a picture alone make no contact: a card of nothing else is skipped as an empty
        // one is.
        let keys = std::mem::take(&mut contact.keys);
        let picture = contact.picture.take();
        let empty = contact == Contact::default();
        (contact.keys, contact.picture) = (keys, picture);
        (!empty).then_some((order, contact))
    }
}

/// The value with its `ENCODING` (quoted-printable or base64) and `CHARSET` undone; still escaped.
pub(crate) fn decoded(line: &ContentLine) -> String {
    let bytes = match line.param("ENCODING").unwrap_or("").to_ascii_uppercase().as_str() {
        "QUOTED-PRINTABLE" | "Q" => quoted_printable(&line.value),
        "BASE64" | "B" => base64_bytes(&line.value),
        _ => return line.value.clone(),
    };
    mailcraft_charset::decode(&bytes, line.param("CHARSET").unwrap_or(""))
}

/// `tel:+1-555-0100` and `mailto:a@example.org` (vCard 4.0 URIs) without the scheme.
fn without_scheme(value: &str, scheme: &str) -> String {
    match value.get(..scheme.len()) {
        Some(start) if start.eq_ignore_ascii_case(scheme) => value.get(scheme.len()..).unwrap_or("").trim().to_string(),
        _ => value.to_string(),
    }
}

/// The label of an e-mail or postal address.
fn place_label(types: &[String]) -> &'static str {
    let has = |t: &str| types.iter().any(|x| x == t);
    if has("WORK") {
        "work"
    } else if has("HOME") {
        "home"
    } else if has("OTHER") {
        "other"
    } else {
        ""
    }
}

/// The label of a phone number: what kind of device it is says more than where it stands.
fn phone_label(types: &[String]) -> &'static str {
    let has = |t: &str| types.iter().any(|x| x == t);
    if has("CELL") || has("MOBILE") || has("IPHONE") {
        "mobile"
    } else if has("FAX") {
        "fax"
    } else if has("PAGER") {
        "pager"
    } else {
        place_label(types)
    }
}

/// `1985-04-12`, `19850412`, or either with a time after it; `None` without a year (`--0412`).
pub(crate) fn birthday(value: &str) -> Option<Date> {
    Date::parse_iso(value.trim().split(['T', 't', ' ']).next()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u8, day: u8) -> Date {
        Date::new(y, m, day).unwrap()
    }

    /// One contact from the properties of a 3.0 card.
    fn card(properties: &str) -> Contact {
        let got = parse(&format!("BEGIN:VCARD\r\nVERSION:3.0\r\n{properties}\r\nEND:VCARD\r\n"));
        assert_eq!(got.len(), 1, "{properties}");
        got.into_iter().next().unwrap()
    }

    /// A vCard 3.0 card as address books export them: grouped properties with custom labels, a
    /// photo, folded lines.
    const V30: &str = "BEGIN:VCARD\r\n\
VERSION:3.0\r\n\
PRODID:-//Example//Contacts 12.0//EN\r\n\
N:Okafor;Nadia;Chidi,Rose;Dr.;\r\n\
FN:Dr. Nadia Okafor\r\n\
NICKNAME:Nadi\r\n\
ORG:Example Research\\, Inc.;Field Lab;Unit 7\r\n\
TITLE:Lead Scientist\r\n\
item1.EMAIL;type=INTERNET;type=WORK;type=pref:nadia.okafor@example.org\r\n\
item2.EMAIL;type=INTERNET:nadia@family.example.org\r\n\
item2.X-ABLabel:Family\r\n\
TEL;type=CELL;type=VOICE;type=pref:+1 (555) 010-0142\r\n\
item3.TEL:+1 555 010 0143\r\n\
item3.X-ABLabel:_$!<Other>!$_\r\n\
TEL;TYPE=WORK,FAX:+1 555 010 0144\r\n\
item4.ADR;type=WORK;type=pref:;Suite 300;41 Harbor Road;Riverton;CA;94000;USA\r\n\
item4.X-ABADR:us\r\n\
item5.URL;type=pref:https\\://example.org/~nadia\r\n\
item5.X-ABLabel:_$!<HomePage>!$_\r\n\
BDAY:1985-04-12\r\n\
NOTE:Met at the 2024 symposium.\\nPrefers e-mail\\, not calls; see the long thread about the field s\r\n tation.\r\n\
CATEGORIES:Research,Field Team\\, West\r\n\
PHOTO;ENCODING=b;TYPE=JPEG:AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEyMzQ1\r\n Njc4OTo7PD0+P0BBQkNERUZHSElKS0xNTk9QUVJTVFVWV1hZWltcXV5fYGFiY2RlZmdoaWprbG1u\r\n b3BxcnN0dXZ3eHl6e3x9fn8=\r\n\
UID:7f1c2f6e-0001-4a5b-9c3d-000000000042\r\n\
X-FAVORITE:TRUE\r\n\
REV:2026-09-01T10:15:00Z\r\n\
END:VCARD\r\n";

    #[test]
    fn reads_a_3_0_card_with_grouped_properties() {
        let got = parse(V30);
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0],
            Contact {
                display_name: "Dr. Nadia Okafor".into(),
                first: "Nadia".into(),
                middle: "Chidi Rose".into(),
                last: "Okafor".into(),
                nickname: "Nadi".into(),
                company: "Example Research, Inc.".into(),
                department: "Field Lab, Unit 7".into(),
                title: "Lead Scientist".into(),
                emails: vec![Labeled::new("work", "nadia.okafor@example.org"), Labeled::new("Family", "nadia@family.example.org")],
                phones: vec![
                    Labeled::new("mobile", "+1 (555) 010-0142"),
                    Labeled::new("other", "+1 555 010 0143"),
                    Labeled::new("fax", "+1 555 010 0144")
                ],
                addresses: vec![PostalAddress {
                    label: "work".into(),
                    street: "Suite 300, 41 Harbor Road".into(),
                    city: "Riverton".into(),
                    region: "CA".into(),
                    postal_code: "94000".into(),
                    country: "USA".into(),
                    ..Default::default()
                }],
                websites: vec!["https://example.org/~nadia".into()],
                birthday: Some(d(1985, 4, 12)),
                notes: "Met at the 2024 symposium.\nPrefers e-mail, not calls; see the long thread about the field station.".into(),
                categories: vec!["Research".into(), "Field Team, West".into()],
                favorite: true,
                uid: "7f1c2f6e-0001-4a5b-9c3d-000000000042".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn sizes_and_counts_are_capped() {
        let note = "é".repeat(1 << 20);
        let c = card(&format!("FN:{}\nNOTE:{note}", "x".repeat(3 << 20)));
        assert!(c.display_name.len() <= 1 << 20 && c.display_name.len() > 1_000_000);
        assert!(c.notes.len() <= 1 << 20);
        let crowded = card(&format!(
            "FN:x\n{}{}{}{}CATEGORIES:{}\n{}",
            "EMAIL:someone@example.org\n".repeat(MAX_ITEMS + 20),
            "TEL:+1 555 0100\n".repeat(MAX_ITEMS + 20),
            "ADR:;;1 Main St\n".repeat(MAX_ITEMS + 20),
            "URL:https://example.org\n".repeat(MAX_ITEMS + 20),
            "a,".repeat(MAX_CATEGORIES + 20),
            (0..MAX_LABELS + 20).map(|i| format!("g{i}.X-ABLabel:L{i}\n")).collect::<String>(),
        ));
        assert_eq!(
            (crowded.emails.len(), crowded.phones.len(), crowded.addresses.len(), crowded.websites.len(), crowded.categories.len()),
            (MAX_ITEMS, MAX_ITEMS, MAX_ITEMS, MAX_ITEMS, MAX_CATEGORIES)
        );
        let many = "BEGIN:VCARD\nFN:x\nEND:VCARD\n".repeat(MAX_CARDS + 10);
        assert_eq!(parse(&many).len(), MAX_CARDS);
    }
}
