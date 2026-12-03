// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! ControlD's resolvers and Dragonfly: what is asked, and what the answers say.

use proptest::prelude::*;

use super::*;
use crate::fake::{FakeHttp, json_answer};

/// A DNS answer to [`query`] for `domain`, with an address record for each of `addresses`
/// (after a CNAME, as a resolver writes one), and `rcode`.
fn dns_answer(domain: &str, rcode: u8, addresses: &[[u8; 4]]) -> Vec<u8> {
    let mut out = query(domain);
    out[2] = 0x81;
    out[3] = 0x80 | rcode;
    let count = u16::try_from(addresses.len() + usize::from(!addresses.is_empty())).unwrap();
    out[6..8].copy_from_slice(&count.to_be_bytes());
    if !addresses.is_empty() {
        // A CNAME pointing to the question's name, then the addresses.
        out.extend([0xc0, 12, 0, 5, 0, 1, 0, 0, 0, 60, 0, 2, 0xc0, 12]);
    }
    for address in addresses {
        out.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
        out.extend(address);
    }
    out
}

fn http_answer(status: &str, body: &[u8]) -> Vec<u8> {
    let mut out =
        format!("HTTP/1.1 {status}\r\nContent-Type: application/dns-message\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
            .into_bytes();
    out.extend(body);
    out
}

#[test]
fn the_question_is_the_domains_address() {
    let q = query("doubleclick.net");
    assert_eq!(&q[..12], &[0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    assert_eq!(&q[12..], b"\x0bdoubleclick\x03net\x00\x00\x01\x00\x01");
}

#[test]
fn zero_addresses_are_a_block() {
    assert_eq!(answer_blocks(&dns_answer("doubleclick.net", 0, &[[0, 0, 0, 0]])), Some(true));
    assert_eq!(answer_blocks(&dns_answer("example.org", 0, &[[93, 184, 215, 14]])), Some(false));
    // No such domain: not blocked.
    assert_eq!(answer_blocks(&dns_answer("nowhere.example", 3, &[])), Some(false));
    // The server failed (SERVFAIL), or it isn't an answer at all.
    assert_eq!(answer_blocks(&dns_answer("example.org", 2, &[])), None);
    assert_eq!(answer_blocks(&query("example.org")), None);
    assert_eq!(answer_blocks(b"<html>"), None);
    // Cut short.
    let whole = dns_answer("example.org", 0, &[[0, 0, 0, 0]]);
    assert_eq!(answer_blocks(&whole[..whole.len() - 2]), None);
}

#[test]
fn the_resolvers_are_asked_in_wire_format_and_p1_ends_it() {
    let blocked = FakeHttp::answering(http_answer("200 OK", &dns_answer("doubleclick.net", 0, &[[0, 0, 0, 0]])));
    let open = FakeHttp::answering(http_answer("200 OK", &dns_answer("doubleclick.net", 0, &[[142, 251, 211, 78]])));
    let (b, o) = (blocked.url("/p"), open.url("/p"));
    // doubleclick.net as probed: resolved on p1, blocked from p2 on and by family.
    assert_eq!(resolvers_at(&[&o, &b, &b, &b], "DoubleClick.net.").unwrap(), [false, true, true, true]);
    let request = open.request(0);
    let question = mailcraft_charset::base64::URL_SAFE_NO_PAD.encode(query("doubleclick.net"));
    assert!(request.starts_with(&format!("GET /p?dns={question} HTTP/1.1\r\n")), "{request}");
    assert!(request.contains("Accept: application/dns-message\r\n"), "{request}");
    assert!(!request.to_lowercase().contains("cookie"), "{request}");
    // Blocked by p1: malware, and nobody else is asked.
    let asked = open.asked();
    assert_eq!(resolvers_at(&[&b, &o, &o, &o], "evil.example").unwrap(), [true; 4]);
    assert_eq!(open.asked(), asked);
    // A resolver that fails fails the lot.
    let down = FakeHttp::answering(http_answer("503 Service Unavailable", b""));
    assert!(resolvers_at(&[&o, &down.url("/p"), &o, &o], "example.org").is_err());
}

#[test]
fn only_a_domain_is_ever_asked_about() {
    let server = FakeHttp::answering(json_answer("200 OK", "{}"));
    for wrong in ["", "someone@example.org", "https://example.org/x", "exa mple.org", "example.org/x?y", "127.0.0.1:80"] {
        assert!(blocks(&server.url("/p1"), wrong).is_err(), "{wrong}");
        assert!(dragonfly_at(&server.url("/api/v1"), wrong).is_err(), "{wrong}");
    }
    assert_eq!(server.asked(), 0);
}

#[test]
fn dragonfly_is_asked_for_the_domain_and_its_answer_handed_back() {
    let body = r#"{"body":{"features":{},"status":"in_progress"},"success":true}"#;
    let server = FakeHttp::answering(json_answer("200 OK", body));
    let (status, got) = dragonfly_at(&server.url("/api/v1/"), "Example.ORG").unwrap();
    assert_eq!((status, got.as_slice()), (200, body.as_bytes()));
    let request = server.request(0);
    assert!(request.starts_with("GET /api/v1/domains/example.org HTTP/1.1\r\n"), "{request}");
    assert!(request.contains("Accept: application/json\r\n"), "{request}");

    let limited = FakeHttp::answering(json_answer("429 Too Many Requests", r#"{"error":{"resetAt":1796000000}}"#));
    assert_eq!(dragonfly_at(&limited.url("/api/v1"), "example.org").unwrap().0, 429);
    let groups = FakeHttp::answering(json_answer("200 OK", r#"{"body":{"groupings":[]}}"#));
    assert_eq!(groupings_at(&groups.url("/api/v1")).unwrap().0, 200);
    assert!(groups.request(0).starts_with("GET /api/v1/category-groupings HTTP/1.1\r\n"));
}

proptest! {
    #[test]
    fn arbitrary_answers_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
        let _ = answer_blocks(&bytes);
    }
}
