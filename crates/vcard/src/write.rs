// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Writing contacts as vCard 3.0.

use mailcraft_model::Contact;
use mailcraft_time::Date;

use crate::lines::fold;
use crate::text::{escape, multi, single};

/// Write vCard 3.0 cards, CRLF line endings, lines folded at 75 octets on char boundaries.
///
/// `FN` is the contact's [`name`](Contact::name). Values are escaped. Every field but the notes is
/// one line: its line breaks and other control characters become spaces. A label the format has a
/// `TYPE` for (`work`, `home`, `other`; for phones also `mobile`, `fax`, `pager`) is written as
/// that type; any other label is written as the `X-ABLabel` of a group (`item1.TEL` +
/// `item1.X-ABLabel:Car`), which is how address books exchange custom labels. E-mail addresses,
/// phone numbers, postal addresses and web sites with nothing in them are left out. Keys are
/// written as `KEY;TYPE=X509;ENCODING=b:` and `KEY;TYPE=PGP;ENCODING=b:`; one that would not read
/// back as itself is left out, and so is the address of a key, which vCard 3.0 has no form for.
/// A picture is written as `PHOTO;ENCODING=b;TYPE=JPEG:` (or `PNG`, `GIF`).
pub fn write(contacts: &[&Contact]) -> String {
    let mut out = String::new();
    for contact in contacts {
        card(&mut out, contact, false);
    }
    out
}

/// One card, in vCard 4.0 (RFC 6350) for `v4`, else 3.0.
pub(crate) fn one_card(contact: &Contact, v4: bool) -> String {
    let mut out = String::new();
    card(&mut out, contact, v4);
    out
}

/// A one-line field, escaped.
fn field(s: &str) -> String {
    escape(&single(s))
}

/// `NAME:value` when there is a value.
fn optional(out: &mut String, name: &str, value: &str) {
    let value = field(value);
    if !value.is_empty() {
        fold(out, &format!("{name}:{value}"));
    }
}

/// The `TYPE` of an e-mail or postal address label, when the format has one for it.
pub(crate) fn place_type(label: &str) -> Option<&'static str> {
    match label {
        "work" => Some("WORK"),
        "home" => Some("HOME"),
        "other" => Some("OTHER"),
        _ => None,
    }
}

pub(crate) fn phone_type(label: &str) -> Option<&'static str> {
    match label {
        "mobile" => Some("CELL"),
        "fax" => Some("FAX"),
        "pager" => Some("PAGER"),
        _ => place_type(label),
    }
}

/// One labelled property. `kind` is the type the property always has (`INTERNET`), `known` the
/// type its label stands for; a label without one goes into an `X-ABLabel` of the same group.
pub(crate) fn labeled(out: &mut String, groups: &mut u32, name: &str, kind: Option<&str>, known: Option<&str>, label: &str, value: &str) {
    let types: Vec<&str> = kind.into_iter().chain(known).collect();
    let params = if types.is_empty() { String::new() } else { format!(";TYPE={}", types.join(",")) };
    let custom = if known.is_some() { String::new() } else { field(label) };
    if custom.is_empty() {
        fold(out, &format!("{name}{params}:{value}"));
    } else {
        *groups = groups.saturating_add(1);
        fold(out, &format!("item{groups}.{name}{params}:{value}"));
        fold(out, &format!("item{groups}.X-ABLabel:{custom}"));
    }
}

fn card(out: &mut String, c: &Contact, v4: bool) {
    fold(out, "BEGIN:VCARD");
    fold(out, if v4 { "VERSION:4.0" } else { "VERSION:3.0" });
    fold(out, &format!("N:{};{};{};;", field(&c.last), field(&c.first), field(&c.middle)));
    fold(out, &format!("FN:{}", field(&c.name())));
    optional(out, "NICKNAME", &c.nickname);
    let (company, department) = (field(&c.company), field(&c.department));
    if !department.is_empty() {
        fold(out, &format!("ORG:{company};{department}"));
    } else if !company.is_empty() {
        fold(out, &format!("ORG:{company}"));
    }
    optional(out, "TITLE", &c.title);
    let mut groups = 0u32;
    for email in &c.emails {
        let value = field(&email.value);
        if !value.is_empty() {
            labeled(out, &mut groups, "EMAIL", (!v4).then_some("INTERNET"), place_type(&email.label), &email.label, &value);
        }
    }
    for phone in &c.phones {
        let value = field(&phone.value);
        if !value.is_empty() {
            labeled(out, &mut groups, "TEL", None, phone_type(&phone.label), &phone.label, &value);
        }
    }
    for address in c.addresses.iter().filter(|a| !a.is_empty()) {
        // Post office box and extended address stay empty: the model keeps them in the street.
        let value = format!(
            ";;{};{};{};{};{}",
            escape(multi(&address.street).trim()),
            field(&address.city),
            field(&address.region),
            field(&address.postal_code),
            field(&address.country)
        );
        labeled(out, &mut groups, "ADR", None, place_type(&address.label), &address.label, &value);
    }
    for site in &c.websites {
        optional(out, "URL", site);
    }
    if let Some(day) = c.birthday {
        // A date that exists, whatever the fields say.
        let day = Date::new(day.year, day.month, day.day).unwrap_or_else(|| Date::from_days(day.to_days()));
        fold(out, &format!("BDAY:{}", if v4 { day.iso().replace('-', "") } else { day.iso() }));
    }
    let notes = escape(&multi(&c.notes));
    if !notes.is_empty() {
        fold(out, &format!("NOTE:{notes}"));
    }
    let categories: Vec<String> = c.categories.iter().map(|name| field(name)).filter(|name| !name.is_empty()).collect();
    if !categories.is_empty() {
        fold(out, &format!("CATEGORIES:{}", categories.join(",")));
    }
    for key in c.keys.iter().filter_map(crate::key::line).take(Contact::MAX_KEYS) {
        fold(out, &key);
    }
    if let Some(photo) = c.picture.as_ref().and_then(crate::photo::line) {
        fold(out, &photo);
    }
    optional(out, "UID", &c.uid);
    if c.favorite {
        fold(out, "X-MAILCRAFT-FAVORITE:TRUE");
    }
    fold(out, "END:VCARD");
}

#[cfg(test)]
mod tests {
    use mailcraft_model::Labeled;

    use super::*;

    fn lines(c: &Contact) -> Vec<String> {
        let out = write(&[c]);
        assert!(out.ends_with("END:VCARD\r\n"));
        let mut cursor = crate::lines::Lines::new(&out);
        std::iter::from_fn(|| cursor.next_line(false)).collect()
    }

    #[test]
    fn text_cannot_inject_lines() {
        let c = Contact {
            display_name: "Ada\r\nEND:VCARD\r\nBEGIN:VCARD".into(),
            first: "A\nTEL:666".into(),
            nickname: "x\rEMAIL:evil@example.org".into(),
            emails: vec![Labeled::new("work\r\nTEL:1", "a@example.org\r\nTEL:2")],
            notes: "one\r\nEND:VCARD\rtwo\u{0}".into(),
            categories: vec!["a\nb".into()],
            uid: "u\nUID:2".into(),
            ..Default::default()
        };
        let got = lines(&c);
        assert_eq!(got.iter().filter(|l| l.starts_with("BEGIN:") || l.starts_with("END:")).count(), 2, "{got:?}");
        assert!(!got.iter().any(|l| l.starts_with("TEL")), "{got:?}");
        assert_eq!(got.iter().filter(|l| l.starts_with("UID") || l.contains("EMAIL")).count(), 3, "{got:?}");
        assert!(got.contains(&"FN:Ada  END:VCARD  BEGIN:VCARD".to_string()));
        assert!(got.contains(&"NOTE:one\\nEND:VCARD\\ntwo".to_string()));
        assert!(got.contains(&"item1.X-ABLabel:work  TEL:1".to_string()));
    }
}
