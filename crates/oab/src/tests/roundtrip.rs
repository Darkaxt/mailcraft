// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the test encoder and writer make reads back as it was.

use super::encoder::{Kind, Options, encode};
use super::packed::compressed;
use crate::lzxd::decode;
use crate::test_writer::details;
use crate::{Limits, PropDef, Record, Value, read, tag};

/// Text that repeats itself, as an address list does, with a counter so that it isn't all the
/// same.
fn sample(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut i = 0u32;
    while out.len() < len {
        out.extend_from_slice(format!("/o=Example/ou=Exchange/cn=Recipients/cn=person{i}\0person{i}@example.org\0Person {i}\0").as_bytes());
        i = i.wrapping_mul(7).wrapping_add(13) % 5000;
    }
    out.truncate(len);
    out
}

fn round_trip(data: &[u8], opts: &Options) {
    let packed = encode(data, opts);
    let unpacked = decode(&packed, &[], opts.window_bits, data.len()).unwrap();
    assert!(unpacked == data, "{opts:?}: {} bytes differ", data.iter().zip(&unpacked).filter(|(a, b)| a != b).count());
}

#[test]
fn every_kind_of_block_round_trips_over_several_chunks() {
    let data = sample(100_000);
    for kind in [Kind::Verbatim, Kind::Aligned, Kind::Uncompressed] {
        for runs in [true, false] {
            for repeats in [true, false] {
                round_trip(&data, &Options { blocks: vec![(kind, 1 << 20)], runs, repeats, ..Options::default() });
            }
        }
    }
}

/// A whole address list, written, packed in blocks of 256 KB (one in three stored) and read.
#[test]
fn a_compressed_details_file_reads_back() {
    let def = |tag: u32| PropDef { tag, primary_key: false, anr: false };
    let header_schema = [def(0x6800_001F), def(0x6804_001E), def(0x6801_0003), def(0x6802_001E)];
    let schema = [
        PropDef { tag: 0x3003_001E, primary_key: true, anr: false },
        PropDef { tag: 0x39FE_001F, primary_key: true, anr: false },
        PropDef { tag: 0x3001_001F, primary_key: false, anr: true },
        def(0x3900_0003),
        def(0x3A08_001F),
        def(0x800F_101F),
        def(0x8C6A_1102),
        def(0x3A40_000B),
        def(0x6805_1003),
        def(0x8C6D_0102),
    ];
    let header = Record {
        values: vec![
            (0x6800_001F, Value::Text("Address list".into())),
            (0x6804_001E, Value::Text("/".into())),
            (0x6801_0003, Value::Integer(4242)),
            (0x6802_001E, Value::Text("00000000-0000-0000-0000-000000000001".into())),
        ],
    };
    let records: Vec<Record> = (0..6_000u32)
        .map(|i| {
            let mut values = vec![
                (0x3003_001E, Value::Text(format!("/o=Example/cn=Recipients/cn=p{i}"))),
                (0x39FE_001F, Value::Text(format!("p{i}@example.org"))),
                (0x3001_001F, Value::Text(format!("Persön {i}"))),
                (0x3900_0003, Value::Integer(i % 7)),
            ];
            if i % 3 == 0 {
                values.push((0x3A08_001F, Value::Text(format!("+1 555 0100 {i}"))));
            }
            values.push((0x800F_101F, Value::Texts(vec![format!("SMTP:p{i}@example.org"), format!("smtp:alias{i}@example.org")])));
            if i % 50 == 0 {
                values.push((0x8C6A_1102, Value::Binaries(vec![vec![0x30, 0x82, i as u8], vec![]])));
            }
            values.push((0x3A40_000B, Value::Boolean(i % 2 == 0)));
            if i % 10 == 0 {
                values.push((0x6805_1003, Value::Integers(vec![0x8C9E_0102, 300, 70_000, 0x0100_0000])));
            }
            values.push((0x8C6D_0102, Value::Binary(i.to_le_bytes().to_vec())));
            Record { values }
        })
        .collect();
    let file = details(&header_schema, &schema, &header, &records);
    assert!(file.len() > 3 * 0x40000, "{} bytes: want several blocks", file.len());
    let packed = compressed(&file, 0x40000, 3, &Options { window_bits: 18, ..Options::default() });
    assert!(packed.len() < file.len() / 2);
    let read_back = read(&packed, &Limits::default()).unwrap();
    assert_eq!(read_back.name(), Some("Address list"));
    assert_eq!(read_back.sequence(), Some(4242));
    assert_eq!(read_back.records, records);
    assert_eq!(read_back.records[3].text(tag::BUSINESS_PHONE), Some("+1 555 0100 3"));
    assert_eq!(read_back.records[3].texts(tag::PROXY_ADDRESSES)[1], "smtp:alias3@example.org");
}
