// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::armour::{Kind, blocks};

#[test]
fn a_block_is_decoded_without_its_headers_or_checksum() {
    let text =
        b"before\r\n-----BEGIN PGP SIGNATURE-----\r\nComment: made by hand\r\n\r\nSGVs\r\nbG8=\r\n=AAAA\r\n-----END PGP SIGNATURE-----\r\nafter";
    assert_eq!(blocks(text, Kind::Signature, 4, 100), vec![b"Hello".to_vec()]);
    // Armour with no headers and no empty line after the first line.
    let text = b"-----BEGIN PGP SIGNATURE-----\nSGVsbG8=\n-----END PGP SIGNATURE-----\n";
    assert_eq!(blocks(text, Kind::Signature, 4, 100), vec![b"Hello".to_vec()]);
}

#[test]
fn blocks_are_capped_in_size_and_number() {
    let block = "-----BEGIN PGP PUBLIC KEY BLOCK-----\n\nSGVsbG8=\n-----END PGP PUBLIC KEY BLOCK-----\n";
    let many = block.repeat(10);
    assert_eq!(blocks(many.as_bytes(), Kind::PublicKey, 3, 100).len(), 3);
    assert!(blocks(block.as_bytes(), Kind::PublicKey, 3, 4).is_empty());
    // Another kind of block, an unclosed one, and an empty one are not blocks.
    assert!(blocks(block.as_bytes(), Kind::Signature, 3, 100).is_empty());
    assert!(blocks(b"-----BEGIN PGP SIGNATURE-----\n\nSGVsbG8=\n", Kind::Signature, 3, 100).is_empty());
    assert!(blocks(b"-----BEGIN PGP SIGNATURE-----\n\n-----END PGP SIGNATURE-----\n", Kind::Signature, 3, 100).is_empty());
}
