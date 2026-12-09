// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Digitally signed and Encrypted messages told by their MIME, and kept as they came (#30).
//! Synthetic messages with dummy signature bytes: nothing here is real cryptography.

use proptest::prelude::*;

use crate::{PLACE_HEADER, Protection, WriteOptions, is_protected, parse, parse_fetched, protection, write, write_placed};

/// An S/MIME detached signature, as RFC 8551 lays it out, with a dummy `smime.p7s`.
pub(crate) const SMIME_SIGNED: &[u8] = b"From: Ada <ada@example.org>\r\n\
To: Bea <bea@example.org>\r\n\
Subject: Signed\r\n\
Message-ID: <signed-1@example.org>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/signed; protocol=\"application/pkcs7-signature\"; micalg=sha-256;\r\n\
\x20boundary=\"sig-b\"\r\n\
\r\n\
This is a cryptographically signed message in MIME format.\r\n\
\r\n\
--sig-b\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Signed text.\r\n\
--sig-b\r\n\
Content-Type: application/pkcs7-signature; name=\"smime.p7s\"\r\n\
Content-Transfer-Encoding: base64\r\n\
Content-Disposition: attachment; filename=\"smime.p7s\"\r\n\
\r\n\
ZHVtbXkgc2lnbmF0dXJl\r\n\
--sig-b--\r\n";

const PGP_SIGNED: &[u8] = b"From: ada@example.org\r\n\
Content-Type: multipart/signed; micalg=pgp-sha256; protocol=\"application/pgp-signature\"; boundary=\"p\"\r\n\
\r\n\
--p\r\n\
Content-Type: text/plain\r\n\
\r\n\
Hello.\r\n\
--p\r\n\
Content-Type: application/pgp-signature; name=\"signature.asc\"\r\n\
\r\n\
-----BEGIN PGP SIGNATURE-----\r\n\
ZHVtbXk=\r\n\
-----END PGP SIGNATURE-----\r\n\
--p--\r\n";

const PGP_ENCRYPTED: &[u8] = b"From: ada@example.org\r\n\
Content-Type: multipart/encrypted; protocol=\"application/pgp-encrypted\"; boundary=\"e\"\r\n\
\r\n\
--e\r\n\
Content-Type: application/pgp-encrypted\r\n\
\r\n\
Version: 1\r\n\
--e\r\n\
Content-Type: application/octet-stream\r\n\
\r\n\
-----BEGIN PGP MESSAGE-----\r\n\
ZHVtbXk=\r\n\
-----END PGP MESSAGE-----\r\n\
--e--\r\n";

const PKCS7: &[u8] = b"From: ada@example.org\r\n\
Content-Type: application/pkcs7-mime; smime-type=enveloped-data; name=\"smime.p7m\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
ZHVtbXkgZW52ZWxvcGVk\r\n";

const INLINE_SIGNED: &[u8] = b"From: ada@example.org\r\n\
Subject: Inline\r\n\
\r\n\
-----BEGIN PGP SIGNED MESSAGE-----\r\n\
Hash: SHA256\r\n\
\r\n\
Hello.\r\n\
-----BEGIN PGP SIGNATURE-----\r\n\
ZHVtbXk=\r\n\
-----END PGP SIGNATURE-----\r\n";

#[test]
fn each_kind_is_told() {
    assert_eq!(protection(SMIME_SIGNED), Some(Protection::Signed));
    assert_eq!(protection(PGP_SIGNED), Some(Protection::Signed));
    assert_eq!(protection(PGP_ENCRYPTED), Some(Protection::Encrypted));
    assert_eq!(protection(PKCS7), Some(Protection::Pkcs7));
    let x_pkcs7 = String::from_utf8_lossy(PKCS7).replace("application/pkcs7-mime", "application/x-pkcs7-mime");
    assert_eq!(protection(x_pkcs7.as_bytes()), Some(Protection::Pkcs7));
    assert_eq!(protection(INLINE_SIGNED), Some(Protection::InlinePgp));
    let inline_encrypted = b"Subject: x\r\n\r\n-----BEGIN PGP MESSAGE-----\r\nZHVtbXk=\r\n-----END PGP MESSAGE-----\r\n";
    assert_eq!(protection(inline_encrypted), Some(Protection::InlinePgp));
    // Armour in a body sent as base64 or quoted-printable is read once decoded.
    let base64 = b"Content-Type: text/plain\r\nContent-Transfer-Encoding: base64\r\n\r\nLS0tLS1CRUdJTiBQR1AgTUVTU0FHRS0tLS0tCmFiYwotLS0tLUVORCBQR1AgTUVTU0FHRS0tLS0tCg==\r\n";
    assert_eq!(protection(base64), Some(Protection::InlinePgp));
    let qp = b"Content-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=2D----BEGIN PGP MESSAGE-----\r\nabc\r\n=2D----END PGP MESSAGE-----\r\n";
    assert_eq!(protection(qp), Some(Protection::InlinePgp));
}

#[test]
fn a_protected_message_keeps_its_bytes_and_others_keep_none() {
    for bytes in [SMIME_SIGNED, PGP_SIGNED, PGP_ENCRYPTED, PKCS7, INLINE_SIGNED] {
        let m = parse_fetched(bytes);
        assert_eq!(m.original_bytes(), Some(bytes), "{}", String::from_utf8_lossy(bytes));
        // Everything else is read as `parse` reads it.
        assert_eq!(crate::Message { original: None, ..m }, parse(bytes));
    }
    let plain = b"From: ada@example.org\r\nSubject: plain\r\n\r\nHello.\r\n";
    assert_eq!(parse_fetched(plain).original, None);
    assert_eq!(parse_fetched(plain), parse(plain));
}

/// The body of a message: what follows its first empty line.
fn body(bytes: &[u8]) -> &[u8] {
    bytes.windows(4).position(|w| w == b"\r\n\r\n").and_then(|at| bytes.get(at + 4..)).unwrap_or_default()
}

/// The header block of a message, up to its first empty line.
fn head(bytes: &[u8]) -> String {
    let all = String::from_utf8_lossy(bytes);
    all.split("\r\n\r\n").next().unwrap_or_default().to_string()
}

#[test]
fn written_its_body_is_the_original_and_its_header_the_message() {
    let m = parse_fetched(SMIME_SIGNED);
    for include_bcc in [false, true] {
        let out = write(&m, &WriteOptions { include_bcc, offset_minutes: 60 });
        assert_eq!(body(&out), body(SMIME_SIGNED));
        let head = head(&out);
        // The original's own content fields, folds and all, once each.
        assert!(head.contains("\r\nMIME-Version: 1.0\r\n"), "{head}");
        assert!(
            head.ends_with("Content-Type: multipart/signed; protocol=\"application/pkcs7-signature\"; micalg=sha-256;\r\n boundary=\"sig-b\""),
            "{head}"
        );
        assert_eq!(head.matches("Content-Type").count(), 1, "{head}");
        assert_eq!(head.to_ascii_lowercase().matches("mime-version").count(), 1, "{head}");
        // The rest written from the message.
        assert!(head.contains("Subject: Signed") && head.contains("Message-ID: <signed-1@example.org>"), "{head}");
        // Read again, it is the same message.
        let again = parse(&out);
        assert_eq!((again.subject.as_str(), again.body.text.trim()), ("Signed", "Signed text."));
    }
    // The copy put on a server carries MailCraft's marker first.
    let placed = write_placed(&m, &WriteOptions::default(), "m4rk3r");
    assert!(placed.starts_with(format!("{PLACE_HEADER}: m4rk3r\r\n").as_bytes()));
    assert_eq!(body(&placed), body(SMIME_SIGNED));
    // That copy, come down again, keeps an original without the marker and the same body.
    let down = parse_fetched(&placed);
    let kept = down.original_bytes().unwrap();
    assert!(!String::from_utf8_lossy(kept).contains(PLACE_HEADER));
    assert_eq!(body(kept), body(SMIME_SIGNED));
    // A draft is the owner's own: it is built from its parts.
    let draft = crate::Message { draft: true, ..m };
    assert_ne!(body(&write(&draft, &WriteOptions::default())), body(SMIME_SIGNED));
}

#[test]
fn the_owners_marks_travel_and_forged_or_bent_fields_dont_get_in() {
    let mut m = parse_fetched(SMIME_SIGNED);
    m.categories = vec!["Taxes".into()];
    m.flag = crate::FlagStatus::Flagged;
    m.importance = crate::Importance::High;
    m.subject = "Signed\r\nBcc: evil@example.org".into();
    let out = write(&m, &WriteOptions::default());
    let head = head(&out);
    assert!(head.contains("Keywords: Taxes"), "{head}");
    assert!(head.contains("Importance: high") && head.contains("X-Status: F"), "{head}");
    assert!(!head.contains("\r\nBcc:"), "{head}");
    assert_eq!(body(&out), body(SMIME_SIGNED));
}

/// DER sent as `binary` holds LF bytes that are data: kept and written byte for byte.
#[test]
fn a_binary_part_is_kept_byte_for_byte() {
    let der: &[u8] = b"\x30\x0a\x06\x09\n\x2a\x86\nraw\r\n\n";
    let bytes = [
        &b"From: ada@example.org\r\nContent-Type: application/pkcs7-mime; smime-type=enveloped-data\r\nContent-Transfer-Encoding: binary\r\n\r\n"[..],
        der,
    ]
    .concat();
    let m = parse_fetched(&bytes);
    assert_eq!(m.original_bytes(), Some(bytes.as_slice()));
    assert_eq!(body(&write(&m, &WriteOptions::default())), der);
    // Inside a signed message, too.
    let signed = String::from_utf8_lossy(PGP_SIGNED).replace(
        "Content-Type: text/plain\r\n\r\nHello.",
        "Content-Type: application/octet-stream\r\nContent-Transfer-Encoding: binary\r\n\r\nHel\nlo.",
    );
    let m = parse_fetched(signed.as_bytes());
    assert_eq!(m.original_bytes(), Some(signed.as_bytes()));
}

/// The sending server's DKIM and a forwarder's ARC seals cover the header as it came, which a
/// copy put on another server doesn't keep: they don't go there.
#[test]
fn a_placed_copy_carries_no_dkim_or_arc_seal() {
    let mut m = parse_fetched(SMIME_SIGNED);
    for (name, value) in [
        ("DKIM-Signature", "v=1; d=example.org; b=x"),
        ("ARC-Seal", "i=1; b=y"),
        ("ARC-Message-Signature", "i=1; b=z"),
        ("List-Id", "<l.example.org>"),
    ] {
        m.headers.push((name.into(), value.into()));
    }
    let placed = String::from_utf8_lossy(&write_placed(&m, &WriteOptions::default(), "m")).to_ascii_lowercase();
    assert!(!placed.contains("dkim-signature") && !placed.contains("arc-seal") && !placed.contains("arc-message-signature"), "{placed}");
    assert!(placed.contains("list-id"));
    // Saved as a file, the message keeps them.
    assert!(String::from_utf8_lossy(&write(&m, &WriteOptions::default())).contains("DKIM-Signature"));
}

proptest! {
    #[test]
    fn content_of_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = crate::protected::content_of(&bytes);
        let _ = crate::crlf(&bytes);
    }
}

proptest! {
    #[test]
    fn telling_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..2000)) {
        let _ = protection(&bytes);
        let m = parse_fetched(&bytes);
        if let Some(original) = m.original_bytes() {
            prop_assert!(is_protected(&bytes));
            // (In CRLF lines: bare LFs become two bytes.)
            prop_assert!(original.len() <= bytes.len().saturating_mul(2));
        }
    }
}
