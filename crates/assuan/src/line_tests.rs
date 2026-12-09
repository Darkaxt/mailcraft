// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use proptest::prelude::*;

use crate::fake::Canned;
use crate::line::{Line, Wire, escape_data, parse};
use crate::{MAX_LINE, ServerError};

#[test]
fn each_kind_of_line() {
    assert_eq!(parse(b"OK Pleased to meet you").unwrap(), Line::Ok(b"Pleased to meet you".to_vec()));
    assert_eq!(parse(b"OK").unwrap(), Line::Ok(Vec::new()));
    assert_eq!(parse(b"D (3:abc)").unwrap(), Line::Data(b"(3:abc)".to_vec()));
    assert_eq!(parse(b"D 100%25%0A%0d").unwrap(), Line::Data(b"100%\n\r".to_vec()));
    assert_eq!(parse(b"# a comment").unwrap(), Line::Comment);
    assert_eq!(parse(b"#").unwrap(), Line::Comment);
    assert_eq!(parse(b"S PADDING 0").unwrap(), Line::Status(b"PADDING".to_vec(), b"0".to_vec()));
    assert_eq!(parse(b"S PROGRESS").unwrap(), Line::Status(b"PROGRESS".to_vec(), Vec::new()));
    assert_eq!(parse(b"INQUIRE CIPHERTEXT").unwrap(), Line::Inquire(b"CIPHERTEXT".to_vec(), Vec::new()));
    assert_eq!(
        parse(b"ERR 67108881 No secret key <GPG Agent>").unwrap(),
        Line::Err(ServerError { code: 67_108_881, text: "No secret key <GPG Agent>".into() })
    );
}

#[test]
fn escaping_data() {
    let mut out = Vec::new();
    for b in b"a%\r\nb" {
        escape_data(&mut out, *b);
    }
    assert_eq!(out, b"a%25%0D%0Ab".to_vec());
}

proptest! {
    #[test]
    fn any_bytes_read_as_lines_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..4096)) {
        let mut wire = Wire::new(Canned::new(&bytes));
        for _ in 0..64 {
            match wire.read_line() {
                Ok(line) => {
                    prop_assert!(line.len() < MAX_LINE);
                    let _ = parse(&line);
                }
                Err(_) => break,
            }
        }
    }
}
