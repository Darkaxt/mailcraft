// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! `KEY`: certificates and OpenPGP public keys read in every version's form, known by their bytes,
//! secret key material never kept, written back as 3.0, capped, and never a panic.

use mailcraft_charset::base64::STANDARD;
use mailcraft_model::{Contact, ContactKey, KeyKind};
use proptest::prelude::*;

use crate::{parse, write};

/// Made-up bytes with the outline of a DER certificate: SEQUENCE { SEQUENCE { INTEGER 7 },
/// SEQUENCE {}, BIT STRING }.
const DER: &[u8] = &[0x30, 0x0a, 0x30, 0x03, 0x02, 0x01, 0x07, 0x30, 0x00, 0x03, 0x01, 0x00];
/// Made-up OpenPGP packets: an old-format public-key packet (tag 6) of six bytes.
const PGP: &[u8] = &[0x99, 0x00, 0x06, 0x04, 0x5e, 0x00, 0x00, 0x01, 0x16];

/// One DER element, its length in the short or the long form.
fn der(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    match content.len() {
        n if n < 0x80 => out.push(n as u8),
        n if n < 0x100 => out.extend([0x81, n as u8]),
        n => out.extend([0x82, (n >> 8) as u8, n as u8]),
    }
    out.extend(content);
    out
}

/// An ASCII armour of OpenPGP packets, with a header and a checksum line.
fn armoured(packets: &[u8]) -> String {
    format!("-----BEGIN PGP PUBLIC KEY BLOCK-----\nComment: made up\n\n{}\n=AAAA\n-----END PGP PUBLIC KEY BLOCK-----", STANDARD.encode(packets))
}

fn pem(der: &[u8]) -> String {
    format!("-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n", STANDARD.encode(der))
}

/// `text` with `\`, `;`, `,` and line breaks escaped as a vCard value.
fn escaped(text: &str) -> String {
    crate::text::escape(text)
}

fn keys(version: &str, properties: &str) -> Vec<ContactKey> {
    let got = parse(&format!("BEGIN:VCARD\r\nVERSION:{version}\r\nFN:Ada\r\n{properties}\r\nEND:VCARD\r\n"));
    assert_eq!(got.len(), 1, "{properties}");
    got.into_iter().next().map(|c| c.keys).unwrap_or_default()
}

fn x509(data: &[u8]) -> ContactKey {
    ContactKey { kind: KeyKind::X509, data: data.to_vec(), ..Default::default() }
}

fn openpgp(data: &[u8]) -> ContactKey {
    ContactKey { kind: KeyKind::OpenPgp, data: data.to_vec(), ..Default::default() }
}

fn at(uri: &str, media_type: &str) -> ContactKey {
    ContactKey { kind: KeyKind::Uri, uri: uri.into(), media_type: media_type.into(), ..Default::default() }
}

#[test]
fn reads_3_0_keys() {
    let (der, pgp) = (STANDARD.encode(DER), STANDARD.encode(PGP));
    let (head, tail) = pgp.split_at(5);
    let armour = armoured(PGP);
    let got = keys(
        "3.0",
        &format!(
            "KEY;ENCODING=b;TYPE=X509:{der}\r\nkey;type=pgp;encoding=B:{head}\r\n {tail}\r\nKEY;TYPE=PGP:{}\r\nKEY;VALUE=uri;TYPE=X509:ldap://ldap.example.org/cn=Ada",
            escaped(&format!("{armour}\nWhat follows the armour is not kept"))
        ),
    );
    assert_eq!(got, [x509(DER), openpgp(PGP), openpgp(armour.as_bytes()), at("ldap://ldap.example.org/cn=Ada", ContactKey::X509_MEDIA_TYPE)]);
}

#[test]
fn secret_key_material_is_never_kept() {
    let pkcs8 = der(0x30, &[der(0x02, &[0]), der(0x30, &der(0x06, &[0x2a, 0x86, 0x48])), der(0x04, &[1, 2, 3, 4])].concat());
    let pkcs12 = der(0x30, &[der(0x02, &[3]), der(0x30, &der(0x06, &[0x2a])), der(0x30, &[])].concat());
    let encrypted_pkcs8 = der(0x30, &[der(0x30, &der(0x06, &[0x2a])), der(0x04, &[9, 9])].concat());
    // A public-key packet followed by a secret-subkey packet (old format, tag 7).
    let with_secret_subkey = [PGP, &[0x9d, 0x00, 0x01, 0x00]].concat();
    for (what, line) in [
        ("an armoured secret key labelled PGP", format!("KEY;TYPE=PGP:{}", escaped(&armoured(PGP).replace("PUBLIC", "PRIVATE")))),
        (
            "a PEM private key labelled X509",
            format!("KEY;TYPE=X509:{}", escaped(&format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----", STANDARD.encode(&pkcs8)))),
        ),
        ("a PEM RSA key", format!("KEY:{}", escaped("-----BEGIN RSA PRIVATE KEY-----\nMIIB\n-----END RSA PRIVATE KEY-----"))),
        (
            "a certificate with a key after it",
            format!(
                "KEY;TYPE=X509:{}",
                escaped(&format!("{}-----BEGIN ENCRYPTED PRIVATE KEY-----\nMIIB\n-----END ENCRYPTED PRIVATE KEY-----", pem(DER)))
            ),
        ),
        ("a secret-key packet, old format (lQAA)", "KEY;TYPE=PGP;ENCODING=b:lQAA".to_string()),
        ("a secret-key packet, new format", format!("KEY;ENCODING=b:{}", STANDARD.encode([0xc5, 0x01, 0x04]))),
        ("a secret-subkey packet, new format", format!("KEY;ENCODING=b:{}", STANDARD.encode([PGP, &[0xc7, 0x00]].concat()))),
        ("a secret subkey after a public key", format!("KEY;TYPE=PGP;ENCODING=b:{}", STANDARD.encode(&with_secret_subkey))),
        ("a secret subkey inside a public armour", format!("KEY;TYPE=PGP:{}", escaped(&armoured(&with_secret_subkey)))),
        ("PKCS #8 labelled X509", format!("KEY;TYPE=X509;ENCODING=b:{}", STANDARD.encode(&pkcs8))),
        ("PKCS #8 without a type", format!("KEY;ENCODING=b:{}", STANDARD.encode(&pkcs8))),
        ("encrypted PKCS #8", format!("KEY:data:application/pkix-cert;base64,{}", STANDARD.encode(&encrypted_pkcs8))),
        ("PKCS #12", format!("KEY;TYPE=X509;ENCODING=b:{}", STANDARD.encode(&pkcs12))),
        ("PKCS #8 in PEM as a certificate", format!("KEY:{}", escaped(&pem(&pkcs8)))),
    ] {
        assert!(keys("3.0", &line).is_empty(), "{what}");
    }
    // And a mailbox file that holds such bytes never has them written to a card.
    let c =
        Contact { display_name: "Ada".into(), keys: vec![x509(&pkcs8), openpgp(&with_secret_subkey), openpgp(&[0x95, 0, 0])], ..Default::default() };
    assert!(!write(&[&c]).contains("KEY"));
}
