// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The TNEF reader against synthetic streams, and against arbitrary bytes.

use proptest::prelude::*;

use crate::test_writer::{self as w, Prop, Writer};
use crate::{Error, LeftOut, Limits, Tnef, read};

fn tnef(bytes: &[u8]) -> Tnef {
    read(bytes, &Limits::default()).unwrap()
}

#[test]
fn a_file_with_its_long_name_type_and_data() {
    let bytes = Writer::new().file("Quarterly report.pdf", "application/pdf", b"%PDF-1.7 made up").finish();
    let t = tnef(&bytes);
    assert!(t.is_complete(), "{:?}", t.left_out);
    assert_eq!(t.files.len(), 1);
    let f = &t.files[0];
    assert_eq!(f.name.as_deref(), Some("Quarterly report.pdf"));
    assert_eq!(f.mime_type.as_deref(), Some("application/pdf"));
    assert_eq!(f.data, b"%PDF-1.7 made up");
    assert_eq!(t.body, None);
}

#[test]
fn bytes_that_are_not_tnef_are_refused() {
    assert_eq!(read(b"PK\x03\x04 a zip file", &Limits::default()), Err(Error::NotTnef));
    assert_eq!(read(b"", &Limits::default()), Err(Error::NotTnef));
    assert!(!crate::is_tnef(b"\x78\x9F\x3E"));
    assert!(crate::is_tnef(&Writer::new().finish()));
}

#[test]
fn an_attached_message_is_left_shut() {
    let inner = Writer::new().file("inside.txt", "text/plain", b"never opened").finish();
    let bytes = Writer::new()
        .attachment(1, &[Prop::Int32(0x3705, 5), Prop::Unicode(0x3001, "Forwarded".into()), Prop::Object(0x3701, w::IID_MESSAGE, inner)])
        .file("kept.txt", "text/plain", b"kept")
        .finish();
    let t = tnef(&bytes);
    assert_eq!(t.files.len(), 1);
    assert_eq!(t.files[0].name.as_deref(), Some("kept.txt"));
    assert_eq!(t.left_out, [LeftOut::AttachedMessage]);
}

#[test]
fn the_body_from_its_property_its_attribute_or_its_rich_text() {
    let bytes = Writer::new().message_props(&[Prop::Unicode(0x1000, "Hello from the body\r\n".into())]).finish();
    assert_eq!(tnef(&bytes).body.as_deref(), Some("Hello from the body\r\n"));

    let mut writer = Writer::new();
    writer.attribute(w::MESSAGE, w::BODY, b"Caf\xE9\0");
    assert_eq!(tnef(&writer.finish()).body.as_deref(), Some("Café"));

    let rtf = w::uncompressed_rtf(b"{\\rtf1\\ansi Rich {\\b text}\\par}");
    let bytes = Writer::new().message_props(&[Prop::Binary(0x1009, rtf)]).finish();
    assert_eq!(tnef(&bytes).body.as_deref().map(str::trim), Some("Rich text"));

    // An empty body is none.
    let bytes = Writer::new().message_props(&[Prop::Unicode(0x1000, "  ".into())]).finish();
    assert_eq!(tnef(&bytes).body, None);
}

#[test]
fn the_caps_hold() {
    let bytes = Writer::new().file("1", "text/plain", b"1").file("2", "text/plain", b"2").file("3", "text/plain", b"3").finish();
    let limits = Limits { max_files: 2, ..Limits::default() };
    let t = read(&bytes, &limits).unwrap();
    assert_eq!(t.files.iter().map(|f| f.name.clone().unwrap()).collect::<Vec<_>>(), ["1", "2"]);
    assert_eq!(t.left_out, [LeftOut::Cap]);

    let limits = Limits { max_attributes: 3, ..Limits::default() };
    let t = read(&bytes, &limits).unwrap();
    assert!(t.left_out.contains(&LeftOut::Cap));

    let long = "x".repeat(5_000);
    let bytes = Writer::new().attachment(1, &[Prop::Unicode(0x3707, long), Prop::Binary(0x3701, vec![1])]).finish();
    assert_eq!(tnef(&bytes).files[0].name.as_ref().map(|n| n.chars().count()), Some(1_024));

    let bytes = Writer::new().message_props(&[Prop::Unicode(0x1000, "é".repeat(10))]).finish();
    let t = read(&bytes, &Limits { max_body: 5, ..Limits::default() }).unwrap();
    assert_eq!(t.body.as_deref(), Some("éé"));

    let bytes = Writer::new().attachment(1, &[Prop::MvInt32(0x6000, vec![0; 10]), Prop::Binary(0x3701, vec![1])]).finish();
    let t = read(&bytes, &Limits { max_values: 9, ..Limits::default() }).unwrap();
    assert_eq!(t.left_out, [LeftOut::Properties, LeftOut::NoData]);
}

/// A valid stream with a few files, to mutate.
fn sample() -> Vec<u8> {
    Writer::new()
        .message_props(&[Prop::Unicode(0x1000, "text".into()), Prop::Int32(0x3FDE, 1252)])
        .file("a.txt", "text/plain", b"aaaa")
        .legacy_file(b"B.BIN", b"bb")
        .attachment(1, &[Prop::NamedInt32 { name: "n".into(), value: 1 }, Prop::Unicode(0x3707, "c".into()), Prop::Binary(0x3701, b"c".to_vec())])
        .finish()
}

fn check(bytes: &[u8]) {
    if let Ok(t) = read(bytes, &Limits::default()) {
        let out: usize = t.files.iter().map(|f| f.data.len()).sum();
        assert!(out <= bytes.len(), "{out} bytes of files from {} bytes", bytes.len());
        assert!(t.files.len() <= Limits::default().max_files);
    }
}

proptest! {
    #[test]
    fn a_damaged_stream_never_panics(flips in proptest::collection::vec((any::<usize>(), any::<u8>()), 1..8), cut in any::<usize>()) {
        let mut bytes = sample();
        for (at, b) in flips {
            let at = at % bytes.len();
            bytes[at] = b;
        }
        bytes.truncate(cut % (bytes.len() + 1));
        check(&bytes);
    }
}

/// Writes the fuzz target's seed files (`fuzz/seeds/tnef/`): `cargo test -p mailcraft-tnef --
/// --ignored write_fuzz_seeds`.
#[test]
#[ignore]
fn write_fuzz_seeds() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/seeds/tnef");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("sample.dat"), sample()).unwrap();
    let rtf = w::uncompressed_rtf(b"{\\rtf1\\ansi Rich {\\b text}\\par}");
    std::fs::write(dir.join("rtf-body.dat"), Writer::new().message_props(&[Prop::Binary(0x1009, rtf)]).finish()).unwrap();
}
