// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:stable\r\nFN:Old\r\nEND:VCARD\r\n";
const EVENT: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:stable\r\nSUMMARY:Old\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

#[test]
fn an_edit_preserves_unknown_bytes_photos_folding_and_nested_components() {
    let extras = "PHOTO;ENCODING=b:abc\r\n def\r\nX-PRIVATE:opaque\r\n";
    let original = CARD.replace("FN:Old\r\n", &format!("FN:Old\r\n{extras}"));
    let got = patch(&original, CARD, &CARD.replace("FN:Old", "FN:New"), Component::Card).unwrap();
    assert!(got.contains(extras));
    assert!(got.contains("FN:New\r\n"));
    assert!(!got.contains("FN:Old"));
    let extras = "BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Keep\r\nEND:VALARM\r\n";
    let original = EVENT.replace("END:VEVENT", &format!("{extras}END:VEVENT"));
    let got = patch(&original, EVENT, &EVENT.replace("Old", "New"), Component::Event).unwrap();
    assert!(got.contains(extras));
}

#[test]
fn malformed_and_over_budget_documents_are_refused() {
    for text in
        ["BEGIN:VCARD\r\nFN:Missing end\r\n", "BEGIN:VCARD\r\nEND:VEVENT\r\n", " FN:Orphan fold\r\n", "BEGIN:VCARD\r\nFN:no\0\r\nEND:VCARD\r\n"]
    {
        assert!(patch(text, CARD, CARD, Component::Card).is_err());
    }
    assert!(patch(&"x".repeat(MAX_BYTES + 1), CARD, CARD, Component::Card).is_err());
    assert!(patch(&CARD.replace("Old", &"x".repeat(MAX_LINE)), CARD, CARD, Component::Card).is_err());
}
