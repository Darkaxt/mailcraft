// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Header blocks packed (#1376): written into a few pack files rather than a file each, read back
//! checked, and the space of what nothing names given back by the whole rewrite.

use super::headers::{block_bytes, exchange_headers, packs, with_exchange_headers};
use super::*;

/// The mailbox at `path` read whole, each message's every header line as it is kept.
fn lines_of(path: &Path) -> BTreeMap<Id, Vec<(String, String)>> {
    whole(path).messages.iter().map(|(id, m)| (*id, m.all_headers())).collect()
}

fn lines(mb: &Mailbox) -> BTreeMap<Id, Vec<(String, String)>> {
    mb.messages.iter().map(|(id, m)| (*id, m.all_headers())).collect()
}

/// The pack in use beside `path`, and its bytes.
fn the_pack(path: &Path) -> (PathBuf, Vec<u8>) {
    let all = packs(path);
    assert_eq!(all.len(), 1, "{all:?}");
    let bytes = fs::read(&all[0]).unwrap();
    (all[0].clone(), bytes)
}

#[test]
fn header_blocks_go_into_one_pack_and_come_back_whole() {
    let mb = with_exchange_headers(40);
    let tmp = Temp::new("pack-round-trip");
    let path = tmp.file();
    save(&path, &mb).unwrap();
    let (file, bytes) = the_pack(&path);
    assert_eq!(file.file_name().unwrap(), "headers-1.pack");
    assert_eq!(bytes.len() as u64, block_bytes(&mb));
    // No content file of its own for any block.
    assert!(files(&blob_dir(&path)).iter().all(|(f, _)| f == &file || mailcraft_model::HeaderBlock::read(&fs::read(f).unwrap()).is_none()));
    // The record names where each is.
    let record = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
    assert!(record.contains(",1,0]"), "a block at the start of pack 1");
    clear_cache();
    assert_eq!(lines_of(&path), lines(&mb));
    // A message read and saved again writes nothing more into the pack.
    let opened = open(&path).unwrap();
    let mut changed = opened.mailbox.clone();
    let id = *changed.messages.keys().next().unwrap();
    let mut m = Message::clone(changed.message(id).unwrap());
    m.read = !m.read;
    changed.messages.insert(id, Arc::new(m));
    save(&path, &changed).unwrap();
    assert_eq!(the_pack(&path).1, bytes);
    clear_cache();
    assert_eq!(lines_of(&path), lines(&mb));
}

#[test]
fn a_missing_pack_leaves_every_block_unavailable_and_the_mailbox_opens() {
    let mb = with_exchange_headers(5);
    let tmp = Temp::new("pack-missing");
    let path = tmp.file();
    save(&path, &mb).unwrap();
    fs::remove_file(the_pack(&path).0).unwrap();
    clear_cache();
    let opened = open(&path).unwrap();
    assert_eq!(opened.unavailable, 0, "a header block is not the message's content");
    for (id, m) in &whole(&path).messages {
        let was = mb.message(*id).unwrap();
        assert_eq!(m.all_headers(), was.headers, "the lines read by name, and no more");
        assert_eq!(m.body.text, was.body.text);
    }
    // And it saves, naming what it named.
    save(&path, &opened.mailbox).unwrap();
    assert!(open(&path).is_ok());
}

#[test]
fn a_truncated_pack_loses_only_the_blocks_past_its_end() {
    let mb = with_exchange_headers(6);
    let tmp = Temp::new("pack-truncated");
    let path = tmp.file();
    save(&path, &mb).unwrap();
    let (file, bytes) = the_pack(&path);
    let dir = blob_dir(&path);
    // Cut short in the middle of the last block.
    let last = mb.messages.values().map(|m| pack::find(&dir, &Digest::of(&m.header_block.data)).unwrap()).max_by_key(|l| l.at).unwrap();
    fs::OpenOptions::new().write(true).open(&file).unwrap().set_len(last.at + 10).unwrap();
    assert!(fs::metadata(&file).unwrap().len() < bytes.len() as u64);
    clear_cache();
    let back = whole(&path);
    let mut lost = 0;
    for (id, m) in &back.messages {
        let was = mb.message(*id).unwrap();
        if m.all_headers() == was.all_headers() {
            continue;
        }
        lost += 1;
        assert_eq!(m.all_headers(), was.headers);
    }
    assert_eq!(lost, 1);
}

/// #1399: a block whose pack was cut short and which is written again is named where it went,
/// not at its old place: with the old place kept, the block read as gone and its header lines
/// were unreadable from then on.
#[test]
fn a_block_written_again_after_its_pack_was_cut_short_is_named_where_it_is_now() {
    let mb = with_exchange_headers(6);
    let tmp = Temp::new("pack-truncated-again");
    let path = tmp.file();
    save(&path, &mb).unwrap();
    let (file, bytes) = the_pack(&path);
    let dir = blob_dir(&path);
    // Cut short in the middle of the last block: its place is past the end now.
    let last = mb.messages.values().map(|m| pack::find(&dir, &Digest::of(&m.header_block.data)).unwrap()).max_by_key(|l| l.at).unwrap();
    fs::OpenOptions::new().write(true).open(&file).unwrap().set_len(last.at + 10).unwrap();
    assert!(fs::metadata(&file).unwrap().len() < bytes.len() as u64);
    // That message is changed, so its record is written again with its block in memory: the block
    // is placed again, and must be named where it went.
    let id = mb.messages.iter().find(|(_, m)| pack::find(&dir, &Digest::of(&m.header_block.data)) == Some(last)).map(|(id, _)| *id).unwrap();
    let mut changed = mb.clone();
    let mut m = Message::clone(changed.message(id).unwrap());
    m.read = !m.read;
    changed.messages.insert(id, Arc::new(m));
    save(&path, &changed).unwrap();
    // Read back through the map the save left, before the mailbox is opened again: a stale place
    // there is what made the block read as gone, and reopening may put the map right first.
    let again = Ref::of(&changed.message(id).unwrap().header_block.data);
    assert_ne!(pack::find(&dir, &again.hash), Some(last), "the block written again is still named at its old place");
    assert_eq!(
        pack::read(&dir, &again),
        Some(changed.message(id).unwrap().header_block.data.to_vec()),
        "the block written again reads back where it is named"
    );
    clear_cache();
    assert_eq!(lines_of(&path), lines(&changed), "the block written again reads back");
}

/// #1399: the header block is the one part a save never refuses for, told by the field it is kept
/// in. An attachment holding the very same bytes is checked like any other: a message carried
/// over from another mailbox whose attachment isn't here is refused, never saved unreadable.
#[test]
fn a_header_block_is_told_from_an_attachment_that_holds_the_same_bytes() {
    let bytes: &[u8] = b"Delivered-To: avery@example.org\r\nX-Spam-Status: no\r\n";
    let part = Part { r: Ref::of(bytes), held: false };
    let tmp = Temp::new("pack-header-same-bytes");
    let dir = blob_dir(&tmp.file());
    let folders = Folders::new();
    let state = State::default();
    // The header block alone, gone, is no reason to refuse a save (#1376).
    let headers = Parts { headers: Some(part), headers_at: None, ..Default::default() };
    assert!(on_disk_here(1, &headers, &state, &dir, &folders).is_ok());
    // An attachment with the same bytes as the header block, and not here, is.
    let both = Parts { headers: Some(part), headers_at: None, attachments: vec![Some(part)], ..Default::default() };
    let refused = on_disk_here(1, &both, &state, &dir, &folders).unwrap_err();
    assert!(refused.contains("isn't in this mailbox's folder"), "{refused}");
}

#[test]
fn a_block_whose_bytes_are_not_what_its_name_says_is_unavailable() {
    let mb = with_exchange_headers(3);
    let tmp = Temp::new("pack-wrong-hash");
    let path = tmp.file();
    save(&path, &mb).unwrap();
    let dir = blob_dir(&path);
    let (id, m) = mb.messages.iter().next().unwrap();
    let r = Ref::of(&m.header_block.data);
    let loc = pack::find(&dir, &r.hash).unwrap();
    assert_eq!(pack::read_at(&dir, loc, &r).as_deref(), Some(m.header_block.data.as_slice()));
    // Every hostile number is no block, never a panic.
    for (at, len) in [(u64::MAX, r.len), (u64::MAX - 3, 8), (loc.at + 1, r.len), (loc.at, r.len + 1), (loc.at, u64::MAX), (0, 0)] {
        assert_eq!(pack::read_at(&dir, pack::Loc { pack: loc.pack, at }, &Ref { hash: r.hash, len }), None, "{at} {len}");
    }
    assert_eq!(pack::read_at(&dir, pack::Loc { pack: 0, at: 0 }, &r), None);
    assert_eq!(pack::read_at(&dir, pack::Loc { pack: 77, at: loc.at }, &r), None);
    // The same length of other bytes where it was.
    let (file, mut bytes) = the_pack(&path);
    bytes[loc.at as usize + 5] ^= 1;
    fs::write(&file, bytes).unwrap();
    clear_cache();
    assert_eq!(whole(&path).message(*id).unwrap().all_headers(), m.headers);
}

#[test]
fn bytes_a_save_cut_short_left_at_the_end_of_the_pack_are_never_read() {
    let mut mb = with_exchange_headers(4);
    let tmp = Temp::new("pack-torn-tail");
    let path = tmp.file();
    save(&path, &mb).unwrap();
    let (file, before) = the_pack(&path);
    // A save that wrote half a block and stopped before the mailbox file named it.
    let torn = vec![0x5a; 777];
    fs::OpenOptions::new().append(true).open(&file).unwrap().write_all(&torn).unwrap();
    clear_cache();
    assert_eq!(lines_of(&path), lines(&mb));
    // The next save writes after them, and both what was and what is new read back.
    let opened = open(&path).unwrap();
    mb = opened.mailbox.clone();
    let id: Id = 9_000;
    let mut m = Message::clone(mb.messages.values().next().unwrap());
    m.id = id;
    m.headers = exchange_headers(9_000);
    m.header_block = Default::default();
    m.split_headers();
    let block = m.header_block.data.clone();
    let wanted = m.all_headers();
    mb.messages.insert(id, Arc::new(m));
    save(&path, &mb).unwrap();
    let loc = pack::find(&blob_dir(&path), &Digest::of(&block)).unwrap();
    assert_eq!(loc.at, before.len() as u64 + torn.len() as u64);
    clear_cache();
    let back = whole(&path);
    assert_eq!(back.message(id).unwrap().all_headers(), wanted);
    assert_eq!(back.messages.len(), 5);
}

#[test]
fn the_whole_rewrite_gives_back_what_nothing_names_and_survives_a_stop_before_it_is_done() {
    let all = with_exchange_headers(60);
    let tmp = Temp::new("pack-compact");
    let path = tmp.file();
    save(&path, &all).unwrap();
    let (old_pack, old_bytes) = the_pack(&path);
    assert_eq!(old_bytes.len() as u64, block_bytes(&all));
    let old_file = fs::read(&path).unwrap();
    // Most of the mail goes: its blocks are dead weight in the pack, and the save that finds it
    // mostly dead writes everything anew, into a fresh pack of only what is named.
    let mut few = all.clone();
    let ids: Vec<Id> = few.messages.keys().copied().collect();
    for id in &ids[5..] {
        few.messages.remove(id);
    }
    assert!(block_bytes(&all) - block_bytes(&few) > pack::PACK_SLACK);
    let saved = save(&path, &few).unwrap();
    assert!(saved.compacted);
    let (new_pack, new_bytes) = the_pack(&path);
    assert_ne!(new_pack, old_pack, "a fresh pack, under a new name, the old one gone");
    assert_eq!(new_bytes.len() as u64, block_bytes(&few));
    clear_cache();
    assert_eq!(lines_of(&path), lines(&few));
    // Had it stopped before the new file was renamed over the old one: the old file, the old pack,
    // and the fresh pack nothing names. The old file reads as it did.
    fs::write(&path, &old_file).unwrap();
    fs::write(&old_pack, &old_bytes).unwrap();
    clear_cache();
    assert_eq!(lines_of(&path), lines(&all));
    // The sweep takes the pack nothing names, and leaves the one named.
    a_day_old_packs(&path);
    sweep(&path, Duration::ZERO).unwrap();
    assert_eq!(the_pack(&path).0, old_pack);
    clear_cache();
    assert_eq!(lines_of(&path), lines(&all));
}

/// Every pack beside `path`, made a day old.
fn a_day_old_packs(path: &Path) {
    for file in packs(path) {
        fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(SystemTime::now() - Duration::from_secs(86_400)).unwrap();
    }
}
