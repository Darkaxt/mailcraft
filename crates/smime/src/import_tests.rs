// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Certificates read for import, and private keys told apart (#30). The certificates are those
//! of `pkcs12_tests` (synthetic `example.org` people under a test authority), and one made for a
//! web server with Bob's key.

use proptest::prelude::*;

use crate::import::{certificate_info, certificates_in, holds_private_key};
use crate::pkcs12_tests::{ALICE_PEM, CA_PEM};

#[test]
fn certificates_are_read_from_pem_and_der() {
    let both = format!("{ALICE_PEM}{CA_PEM}");
    let read = certificates_in(both.as_bytes());
    assert_eq!(read.len(), 2);
    assert_eq!(certificates_in(&read[0]), vec![read[0].clone()], "DER");
    assert!(certificates_in(b"no certificate").is_empty());
    assert!(certificates_in(b"").is_empty());
}

proptest! {
    #[test]
    fn any_bytes_are_read_without_a_panic(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let _ = certificates_in(&bytes);
        let _ = certificate_info(&bytes);
        let _ = holds_private_key(&bytes);
    }
}
