// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bytes nobody meant: never a panic, and what is wrong named.

use proptest::prelude::*;

use super::encoder::Options;
use super::packed::compressed;
use crate::lzxd::decode;
use crate::test_writer::spec_sample;
use crate::{Error, Limits, crc32, decompress, read, read_details};

fn small() -> Limits {
    Limits {
        max_output: 1 << 20,
        max_block: 1 << 18,
        max_records: 10_000,
        max_record: 1 << 16,
        max_properties: 256,
        max_values: 100_000,
        max_kept_bytes: 1 << 20,
        keep_first: None,
    }
}

fn text(len: usize) -> Vec<u8> {
    (0..len).map(|i| b"Exchange address list "[i % 22] ^ (i / 997) as u8).collect()
}

/// A block's CRC and the details file's.
#[test]
fn checksums_are_checked() {
    let data = text(5000);
    let mut file = compressed(&data, 0x40000, 0, &Options::default());
    assert_eq!(decompress(&file, &small()).unwrap(), data);
    file[16 + 12] ^= 1;
    assert_eq!(decompress(&file, &small()), Err(Error::BadChecksum("LZX_BLK")));
    let mut details = spec_sample();
    details[40] ^= 1;
    assert_eq!(read_details(&details, &small()), Err(Error::BadChecksum("OAB_HDR")));
}

/// A details file whose CRC has been put right after a change, as a writer that means harm
/// would.
fn with_crc(mut file: Vec<u8>) -> Vec<u8> {
    let crc = crc32(&file[12..]);
    file[4..8].copy_from_slice(&crc.to_le_bytes());
    file
}

#[test]
fn records_that_overrun_are_refused() {
    let mut file = spec_sample();
    // The second entry says it is longer than the file.
    let at = file.len() - 0x8c;
    file[at..at + 4].copy_from_slice(&0x1000u32.to_le_bytes());
    assert_eq!(read_details(&with_crc(file), &small()), Err(Error::Truncated("OAB_V4_REC")));
    // More entries than there are.
    let mut file = spec_sample();
    file[8] = 3;
    assert_eq!(read_details(&with_crc(file), &small()), Err(Error::Truncated("OAB_V4_REC")));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn any_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..4096), window_bits in 15u32..27, len in 0usize..70_000) {
        let _ = decode(&bytes, &[], window_bits, len);
        let _ = decode(&bytes, &bytes, window_bits, len);
        let _ = decompress(&bytes, &small());
        let _ = read(&bytes, &small());
        let _ = read_details(&bytes, &small());
        if bytes.len() >= 12 {
            let fixed = with_crc(bytes.clone());
            let _ = read_details(&fixed, &small());
            let _ = read_details(&fixed, &Limits { keep_first: Some(1000), ..small() });
        }
    }
}
