// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Messages with a TNEF stream (`winmail.dat`): its files come out as attachments, before it.

use mailcraft_charset::base64::STANDARD;
use mailcraft_tnef::test_writer::{Prop, Writer};

use crate::parse;

/// A message with a text part and `stream` attached the way Exchange attaches it.
fn message(text: Option<&str>, content_type: &str, name: &str, stream: &[u8]) -> Vec<u8> {
    let mut m = String::from(
        "From: Ada <ada@example.org>\r\nTo: Bob <bob@example.org>\r\nSubject: Figures\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n",
    );
    if let Some(text) = text {
        m.push_str(&format!("--b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{text}\r\n"));
    }
    m.push_str(&format!(
        "--b\r\nContent-Type: {content_type}; name=\"{name}\"\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=\"{name}\"\r\n\r\n{}\r\n--b--\r\n",
        STANDARD.encode(stream)
    ));
    m.into_bytes()
}

fn names(m: &crate::Message) -> Vec<&str> {
    m.attachments.iter().map(|a| a.name.as_str()).collect()
}

#[test]
fn the_files_inside_come_before_the_stream() {
    let stream = Writer::new()
        .file("Budget 2026.xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", b"PK made up")
        .legacy_file(b"NOTES.TXT", b"notes")
        .finish();
    let m = parse(&message(Some("See the figures."), "application/ms-tnef", "winmail.dat", &stream));
    assert_eq!(names(&m), ["Budget 2026.xlsx", "NOTES.TXT", "winmail.dat"]);
    assert_eq!(m.attachments[0].mime, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet");
    assert_eq!(*m.attachments[0].data, b"PK made up");
    // No type given: by the name.
    assert_eq!(m.attachments[1].mime, "text/plain");
    assert_eq!(*m.attachments[2].data, stream, "the stream itself is kept whole");
    assert_eq!(m.body.text.trim(), "See the figures.");
}

#[test]
fn a_winmail_dat_that_is_not_tnef_stays_as_it_is() {
    let m = parse(&message(Some("t"), "application/ms-tnef", "winmail.dat", b"not a TNEF stream at all"));
    assert_eq!(names(&m), ["winmail.dat"]);
}

#[test]
fn a_hostile_media_type_or_no_name_is_made_safe() {
    let stream = Writer::new()
        .attachment(1, &[Prop::Unicode(0x370E, "multipart/mixed; boundary=x".into()), Prop::Binary(0x3701, b"x".to_vec())])
        .attachment(1, &[Prop::Unicode(0x370E, "image/png".into()), Prop::Binary(0x3701, b"x".to_vec())])
        .finish();
    let m = parse(&message(Some("t"), "application/ms-tnef", "winmail.dat", &stream));
    assert_eq!(m.attachments[0].mime, "application/octet-stream");
    assert_eq!(m.attachments[0].name, "attachment");
    assert_eq!(m.attachments[1].name, "image.png");
}

#[test]
fn an_attached_message_inside_is_not_opened() {
    let inner = Writer::new().file("deep.txt", "text/plain", b"deep").finish();
    let stream =
        Writer::new().attachment(1, &[Prop::Int32(0x3705, 5), Prop::Object(0x3701, mailcraft_tnef::test_writer::IID_MESSAGE, inner)]).finish();
    let m = parse(&message(Some("t"), "application/ms-tnef", "winmail.dat", &stream));
    assert_eq!(names(&m), ["winmail.dat"]);
}
