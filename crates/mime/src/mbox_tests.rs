// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The mbox file read as a stream (#3366): the same messages as a reader with the whole file in
//! memory finds, whatever pieces the file comes in; a message over the cap passed over without its
//! neighbours; an error of the file said.

use std::io::{BufReader, Cursor, Read};

use proptest::prelude::*;

use crate::{MboxItem, MboxReader};

/// The rule written a second time, over the whole file in memory: the messages it holds.
fn whole(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let (mut open, mut blank_before) = (false, true);
    for whole in bytes.split_inclusive(|b| *b == b'\n') {
        let line = whole.strip_suffix(b"\n").unwrap_or(whole);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let timed = line.windows(5).any(|w| w[2] == b':' && [0, 1, 3, 4].iter().all(|i| w[*i].is_ascii_digit()));
        if line.starts_with(b"From ") && (blank_before || timed) {
            out.push(Vec::new());
            open = true;
        } else if open || !line.is_empty() {
            if !open {
                out.push(Vec::new());
                open = true;
            }
            let unquoted = line.starts_with(b">") && line.iter().skip_while(|b| **b == b'>').copied().take(5).eq(*b"From ");
            out.last_mut().unwrap().extend_from_slice(&whole[usize::from(unquoted)..]);
        }
        blank_before = line.is_empty();
    }
    for m in &mut out {
        let cut = if m.ends_with(b"\n\r\n") { 2 } else { usize::from(m.ends_with(b"\n\n")) };
        m.truncate(m.len() - cut);
    }
    out.retain(|m| !m.iter().all(u8::is_ascii_whitespace));
    out
}

/// The messages read through a buffer of `piece` bytes.
fn streamed(bytes: &[u8], piece: usize) -> Vec<Vec<u8>> {
    let items = MboxReader::new(BufReader::with_capacity(piece, Cursor::new(bytes)), usize::MAX);
    items
        .map(|item| match item.unwrap() {
            MboxItem::Message(bytes) => bytes,
            MboxItem::TooLarge(n) => panic!("no message is over the cap ({n})"),
        })
        .collect()
}

proptest! {
    #[test]
    fn a_stream_finds_what_a_reader_of_the_whole_file_finds(s in "(From |>From |>|\n|\r\n|\r|a|12:34| |: ){0,60}", piece in 1usize..9) {
        prop_assert_eq!(streamed(s.as_bytes(), piece), whole(s.as_bytes()));
    }

    #[test]
    fn any_bytes_stream(data in proptest::collection::vec(any::<u8>(), 0..600), piece in 1usize..9) {
        prop_assert_eq!(streamed(&data, piece), whole(&data));
    }
}

const SEPARATOR: &[u8] = b"From a@example.org Tue Jul  1 08:52:37 2003\n";

#[test]
fn a_message_over_the_cap_is_passed_over_and_its_neighbours_are_read() {
    // One long line, and one that looks like a separator far into it.
    let mut long = vec![b'x'; 300_000];
    long.extend_from_slice(b"From b@example.org 12:34\n");
    let mbox = [SEPARATOR, b"Subject: one\n\n1\n\n", SEPARATOR, b"Subject: big\n\n", &long, b"\n", SEPARATOR, b"Subject: two\n\n2\n"].concat();
    let got: Vec<MboxItem> = MboxReader::new(&mbox[..], 1000).map(Result::unwrap).collect();
    let size = b"Subject: big\n\n".len() + long.len() + 1;
    assert_eq!(
        got,
        [MboxItem::Message(b"Subject: one\n\n1\n".to_vec()), MboxItem::TooLarge(size as u64), MboxItem::Message(b"Subject: two\n\n2\n".to_vec())]
    );
    assert_eq!(streamed(&mbox, 7), whole(&mbox), "and whole without a cap, its long line in one piece");
}
