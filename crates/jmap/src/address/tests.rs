// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

// Requirement 1.1: what is not a usable absolute http/https address is refused.
#[test]
fn refuses_unusable_addresses() {
    let cases: &[(&str, AddressError)] = &[
        ("", AddressError::Empty),
        ("https://exa mple.com/", AddressError::ForbiddenCharacter),
        ("https://example.com/\u{7f}", AddressError::ForbiddenCharacter),
        ("https://example.com/\n", AddressError::ForbiddenCharacter),
        ("https://example.com/é", AddressError::ForbiddenCharacter),
        ("https://example.com/{x}", AddressError::ForbiddenCharacter),
        ("https://example.com\\@example.org/", AddressError::Backslash),
        ("https:\\\\example.com/", AddressError::Backslash),
        ("//example.com/", AddressError::MissingScheme),
        ("example.com/path", AddressError::MissingScheme),
        ("ftp://example.com/", AddressError::UnsupportedScheme),
        ("javascript:alert(1)", AddressError::UnsupportedScheme),
        ("https:example.com", AddressError::MissingAuthority),
        ("https:///path", AddressError::EmptyHost),
        ("https://:443/", AddressError::EmptyHost),
        ("https://user@example.com/", AddressError::UserInfo),
        ("https://user:secret@example.com/", AddressError::UserInfo),
        ("https://[::1/", AddressError::InvalidIpv6),
        ("https://[::g]/", AddressError::InvalidIpv6),
        ("https://[::1]x/", AddressError::InvalidHost),
        ("https://example.com:65536/", AddressError::InvalidPort),
        ("https://example.com:0/", AddressError::InvalidPort),
        ("https://example.com:-1/", AddressError::InvalidPort),
        ("https://example.com:12a/", AddressError::InvalidPort),
        ("https://example.com:1:2/", AddressError::InvalidPort),
        ("https://example.com/%zz", AddressError::InvalidPath),
        ("https://example.com/[x]", AddressError::InvalidPath),
        ("https://example.com/?%", AddressError::InvalidQuery),
        ("https://127.1/", AddressError::AmbiguousNumericHost),
    ];
    for (input, expected) in cases {
        assert_eq!(Address::parse(input).as_ref().map(Address::as_str), Err(expected), "{input:?}");
    }
    let long = format!("https://example.com/{}", "a".repeat(MAX_ADDRESS_LEN));
    assert_eq!(Address::parse(&long), Err(AddressError::TooLong));
}

// Requirement 1.2: https always; http only to localhost, 127.0.0.0/8 or [::1].
#[test]
fn transport_rule() {
    for ok in ["https://example.com/", "http://localhost/", "http://LocalHost:8080/", "http://127.0.0.1/", "http://127.9.8.7:1/", "http://[::1]/"] {
        assert_eq!(Address::parse(ok).unwrap().require_secure_transport(), Ok(()), "{ok}");
    }
    for refused in [
        "http://example.com/",
        "http://sub.localhost/",
        "http://localhost./",
        "http://192.0.2.1/",
        "http://[2001:db8::2]/",
        "http://[::ffff:127.0.0.1]/",
    ] {
        assert_eq!(Address::parse(refused).unwrap().require_secure_transport(), Err(AddressError::InsecureTransport), "{refused}");
    }
}

// Requirement 1.2 hardened, RFC 9110 §4.2.1 and RFC 8620 §8.3: a remote host cannot hand out a loopback address.
#[test]
fn links_from_remote_to_loopback_are_refused() {
    let remote = Address::parse("https://jmap.example.com/").unwrap();
    let local = Address::parse("http://127.0.0.1:8080/").unwrap();
    let other = Address::parse("https://api.example.net/").unwrap();
    let plain = Address::parse("http://example.org/").unwrap();
    assert_eq!(remote.check_link(&local), Err(AddressError::LocalFromRemote));
    for sneaky in [
        "https://localhost./",
        "https://x.localhost/",
        "https://0.0.0.0/",
        "https://[::]/",
        "https://[::ffff:7f00:1]/",
        "https://192.168.1.10/",
        "https://[fe80::1]/",
    ] {
        let target = Address::parse(sneaky).unwrap();
        assert_eq!(remote.check_link(&target), Err(AddressError::LocalFromRemote), "{sneaky}");
    }
    let lan = Address::parse("https://192.168.1.10/jmap").unwrap();
    assert_eq!(lan.check_link(&Address::parse("https://192.168.1.11/api").unwrap()), Ok(()));
    assert_eq!(lan.check_link(&Address::parse("https://localhost/api").unwrap()), Err(AddressError::LocalFromRemote));
    assert_eq!(remote.check_link(&plain), Err(AddressError::InsecureTransport));
    assert_eq!(remote.check_link(&other), Ok(()));
    assert_eq!(local.check_link(&local), Ok(()));
    assert_eq!(local.check_link(&remote), Ok(()));
}
