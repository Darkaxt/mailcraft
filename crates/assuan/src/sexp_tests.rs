// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use proptest::prelude::*;

use crate::sexp::{MAX_DEPTH, MAX_INPUT, MAX_NODES, SexpError, parse};

#[test]
fn a_signature_is_read() {
    let s = parse(b"(7:sig-val(5:ecdsa(1:r3:\x01\x02\x03)(1:s2:\x04\x05)))").unwrap();
    assert_eq!(s.name(), Some("sig-val"));
    let ecdsa = s.find("ecdsa").unwrap();
    assert_eq!(ecdsa.value("r"), Some(&b"\x01\x02\x03"[..]));
    assert_eq!(ecdsa.value("s"), Some(&b"\x04\x05"[..]));
    assert_eq!(ecdsa.value("t"), None);
}

#[test]
fn depth_nodes_and_size_are_capped() {
    let deep = |n: usize| format!("{}{}", "(".repeat(n), ")".repeat(n));
    assert!(parse(deep(MAX_DEPTH).as_bytes()).is_ok());
    assert_eq!(parse(deep(MAX_DEPTH + 1).as_bytes()), Err(SexpError::TooDeep));
    assert_eq!(parse("(".repeat(100_000).as_bytes()), Err(SexpError::TooDeep));

    let many = |n: usize| format!("({})", "0:".repeat(n));
    assert!(parse(many(MAX_NODES - 1).as_bytes()).is_ok());
    assert_eq!(parse(many(MAX_NODES).as_bytes()), Err(SexpError::TooBig));

    let big = vec![b'('; MAX_INPUT + 1];
    assert_eq!(parse(&big), Err(SexpError::TooBig));
}

#[test]
fn debug_shows_tokens_but_not_secrets() {
    let s = parse(b"(5:value4:\x00key)").unwrap();
    assert_eq!(format!("{s:?}"), "[value, <4 bytes>]");
}

proptest! {
    #[test]
    fn any_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        if let Ok(s) = parse(&bytes) {
            // What is read is canonical once more, apart from display hints, which are dropped.
            let again = s.to_canonical();
            prop_assert_eq!(parse(&again).unwrap(), s);
        }
    }
}
