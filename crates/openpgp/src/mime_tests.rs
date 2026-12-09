// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::mime::{Params, crlf, parts, split};

#[test]
fn headers_unfold_and_parameters_unquote() {
    let (headers, body) =
        split(b"Content-Type: multipart/signed;\r\n\tprotocol=\"application/pgp-signature\";\r\n micalg=pgp-sha256; boundary=\"a;b\"\r\n\r\nbody");
    assert_eq!(body, b"body");
    let ct = headers.content_type();
    assert_eq!(ct.value, "multipart/signed");
    assert_eq!(ct.get("protocol"), Some("application/pgp-signature"));
    assert_eq!(ct.get("boundary"), Some("a;b"));
    assert_eq!(ct.get("micalg"), Some("pgp-sha256"));
}

#[test]
fn parts_are_cut_exactly_with_the_line_break_before_a_delimiter_belonging_to_it() {
    let body = b"preamble\r\n--b\r\nA: 1\r\n\r\nfirst\r\n\r\n--b  \r\nsecond\r\n--b--\r\nepilogue";
    assert_eq!(parts(body, "b", 10), vec![&b"A: 1\r\n\r\nfirst\r\n"[..], &b"second"[..]]);
    // Bare line feeds, and a delimiter that only starts like the boundary isn't one.
    let body = b"--b\nx\n--bc\ny\n--b--\n";
    assert_eq!(parts(body, "b", 10), vec![&b"x\n--bc\ny"[..]]);
    // A part that is never closed still counts; an empty one too.
    assert_eq!(parts(b"--b\r\n--b\r\nrest", "b", 10), vec![&b""[..], &b"rest"[..]]);
    assert_eq!(parts(b"--b\r\na\r\n--b\r\nb\r\n--b--", "b", 1), vec![&b"a"[..]]);
    assert!(parts(b"no delimiters", "b", 10).is_empty());
    assert!(parts(b"--\r\n", "", 10).is_empty());
}

#[test]
fn canonical_form_adds_carriage_returns_only_where_missing() {
    assert_eq!(crlf(b"a\nb\r\nc\n"), b"a\r\nb\r\nc\r\n");
    assert_eq!(crlf(b""), b"");
}

#[test]
fn params_with_no_value_and_odd_quoting_dont_break() {
    let p = Params::parse("text/plain; ; =x; a=\"unterminated; b=\\\"");
    assert_eq!(p.value, "text/plain");
    assert_eq!(p.get("a"), Some("unterminated; b=\""));
}
