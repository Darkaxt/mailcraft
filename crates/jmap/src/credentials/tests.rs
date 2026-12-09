// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::test_support::made_secret;

// RFC 7617 §2: the "Aladdin" / "open sesame" example.
#[test]
fn basic_example() {
    let credentials = Credentials::basic("Aladdin", &made_secret("open sesame")).unwrap();
    assert_eq!(credentials.authorization().expose(), "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==");
}

// RFC 6750 §2.1: the specification's example token, and an empty token.
#[test]
fn bearer_tokens() {
    let credentials = Credentials::bearer("mF_9.B5f-4.1JqM").unwrap();
    assert_eq!(credentials.authorization().expose(), "Bearer mF_9.B5f-4.1JqM");
    assert_eq!(Credentials::bearer("").unwrap_err(), CredentialsError::EmptyToken);
}
