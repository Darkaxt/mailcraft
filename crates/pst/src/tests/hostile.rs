// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Damaged files: checksums, offsets, trees that lead back to themselves. Each ends in an
//! error value, never a panic.

use std::io::Cursor;

use super::writer::{Layout, build};
use super::{exercise, sample};
use crate::crc::crc32;
use crate::header::Header;
use crate::{Encryption, Error, Format, Limits, Pst};

fn base(format: Format) -> Vec<u8> {
    build(&sample(Layout::tiny(format, Encryption::Cyclic), None))
}

fn open(bytes: &[u8]) -> crate::Result<Pst<Cursor<&[u8]>>> {
    Pst::open(Cursor::new(bytes))
}

/// Puts a page's CRC right after it has been changed.
fn fix_page(bytes: &mut [u8], format: Format, ib: usize) {
    let t = 512 - format.trailer_size();
    let crc = crc32(&bytes[ib..ib + t]);
    let at = ib + t + if format == Format::Unicode { 4 } else { 8 };
    bytes[at..at + 4].copy_from_slice(&crc.to_le_bytes());
}

#[test]
fn not_a_pst_file() {
    assert_eq!(open(b"").err(), Some(Error::NotPst));
    assert_eq!(open(b"!BDN").err(), Some(Error::NotPst));
    assert_eq!(open(&[0u8; 600]).err(), Some(Error::NotPst));
    let mut b = base(Format::Unicode);
    b[10] = 20; // wVer
    assert_eq!(open(&b).err(), Some(Error::UnsupportedVersion(20)));
}

#[test]
fn a_damaged_block_or_page_is_found_by_its_checksum() {
    for format in [Format::Unicode, Format::Ansi] {
        let clean = base(format);
        let h = Header::parse(&clean).unwrap();
        // A byte of the first data block (the store's first heap block, written first).
        let mut b = clean.clone();
        b[0x4400 + 3] ^= 0xFF;
        assert!(matches!(open(&b).err(), Some(Error::BadChecksum(_))), "{format:?}");
        // A byte of the node tree's root page.
        let mut b = clean.clone();
        b[h.nbt.ib as usize + 5] ^= 0xFF;
        assert_eq!(open(&b).err(), Some(Error::BadChecksum("a B-tree page")));
        // The page's id.
        let mut b = clean.clone();
        let t = h.nbt.ib as usize + 512 - format.trailer_size();
        b[t + 2] ^= 1; // its signature
        assert_eq!(open(&b).err(), Some(Error::BadChecksum("a B-tree page's id")));
    }
}

#[test]
fn a_node_tree_that_points_at_itself_is_refused() {
    for format in [Format::Unicode, Format::Ansi] {
        let mut b = base(format);
        let h = Header::parse(&b).unwrap();
        let root = h.nbt.ib as usize;
        let meta = if format == Format::Unicode { 488 } else { 496 };
        assert!(b[root + meta + 3] >= 1, "the tiny layout gives the node tree several levels");
        // Its first entry's child is the root page itself.
        let n = format.id_size();
        let me: Vec<u8> = match format {
            Format::Unicode => [h.nbt.bid.to_le_bytes(), h.nbt.ib.to_le_bytes()].concat(),
            Format::Ansi => [(h.nbt.bid as u32).to_le_bytes(), (h.nbt.ib as u32).to_le_bytes()].concat(),
        };
        b[root + n..root + 3 * n].copy_from_slice(&me);
        fix_page(&mut b, format, root);
        assert!(matches!(open(&b).err(), Some(Error::Corrupt(_) | Error::NotFound(_))), "{format:?}");
        exercise(&b, Limits::default());
    }
}
