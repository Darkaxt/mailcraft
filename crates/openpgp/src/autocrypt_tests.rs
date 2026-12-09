// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::autocrypt::MAX_HEADER;
use crate::{Error, parse_autocrypt};

#[test]
fn a_header_without_addr_or_keydata_is_unreadable() {
    assert_eq!(parse_autocrypt("keydata=AAAA").unwrap_err(), Error::Unreadable);
    assert_eq!(parse_autocrypt("addr=a@example.org").unwrap_err(), Error::Unreadable);
    assert_eq!(parse_autocrypt("").unwrap_err(), Error::Unreadable);
}

#[test]
fn a_header_too_long_is_refused_before_it_is_read() {
    let long = format!("addr=a@example.org; keydata={}", "A".repeat(MAX_HEADER));
    assert_eq!(parse_autocrypt(&long).unwrap_err(), Error::TooLarge);
}
