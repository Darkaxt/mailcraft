// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::*;

const NOTES: &str = "**MailCraft 0.12.51** — a fix\n- One.\n\n**MailCraft 0.12.50** — translate\n- Two.\n\n**MailCraft 0.12.49** — merge\n- Three.\n\n**MailCraft 0.12.14 in short** — old\n- GHSA-aaaa-bbbb-cccc fixed.\n";

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

#[test]
fn only_the_versions_newer_than_the_running_one_are_shown() {
    assert_eq!(newer_than(NOTES, &v("0.12.49")), ["MailCraft 0.12.51 — a fix", "- One.", "", "MailCraft 0.12.50 — translate", "- Two."]);
    assert_eq!(newer_than(NOTES, &v("0.12.50")), ["MailCraft 0.12.51 — a fix", "- One."]);
}

#[test]
fn nothing_when_the_notes_have_nothing_newer_or_no_entries() {
    assert!(newer_than(NOTES, &v("0.12.51")).is_empty());
    assert!(newer_than("Just some text.\n", &v("0.1.0")).is_empty());
    assert!(newer_than("", &v("0.1.0")).is_empty());
}

#[test]
fn an_entry_named_in_short_is_read_as_its_version() {
    let got = newer_than(NOTES, &v("0.12.13"));
    assert_eq!(got.last().map(String::as_str), Some("- GHSA-aaaa-bbbb-cccc fixed."));
}
