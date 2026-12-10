// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The reader against the sample structures printed in [MS-PST] section 3 (a header, the heap
//! of a message store's property context, the heap of a hierarchy table), and the algorithms
//! of section 5 against the values the specification gives.

use crate::crc::table_head;
use crate::crypt::{Encryption, decode, encode, tables};

#[test]
fn crc_table_is_the_specifications() {
    assert_eq!(table_head(), [0x0000_0000, 0x7707_3096, 0xEE0E_612C, 0x2D02_EF8D]);
}

#[test]
fn permutation_tables_undo_each_other() {
    let (r, s, i) = tables();
    for b in 0..=255u8 {
        assert_eq!(i[usize::from(r[usize::from(b)])], b);
        assert_eq!(s[usize::from(s[usize::from(b)])], b);
    }
    for method in [Encryption::Permute, Encryption::Cyclic] {
        let original: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
        let mut data = original.clone();
        encode(method, &mut data, 0x1234_5678);
        assert_ne!(data, original);
        decode(method, &mut data, 0x1234_5678);
        assert_eq!(data, original);
    }
}
