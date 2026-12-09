// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The bytes a Digitally signed or Encrypted message came as (#30): written and read back with
//! the message, capped, and told apart from a message without them; and telling such a message
//! by what was read of it.

use std::sync::Arc;

use crate::{ContentRef, Message, Original};

#[test]
fn the_original_round_trips_and_none_is_not_written() {
    let bytes = b"Content-Type: multipart/signed; boundary=b\r\n\r\n--b--\r\n".to_vec();
    let m = Message { id: 3, subject: "Signed".into(), original: Original::new(bytes.clone()), ..Default::default() };
    let json = serde_json::to_string(&m).unwrap();
    assert!(json.contains("\"original\":{\"data\":\""), "{json}");
    let back: Message = serde_json::from_str(&json).unwrap();
    assert_eq!(back.original_bytes(), Some(bytes.as_slice()));
    assert_eq!(back, m);
    // Where it is kept outside is never written: the mailbox file names it in its own way.
    let kept = Message { original: Some(Original { data: Arc::default(), kept: Some(ContentRef { sha256: [7; 32], len: 9 }) }), ..m.clone() };
    let back: Message = serde_json::from_str(&serde_json::to_string(&kept).unwrap()).unwrap();
    assert!(back.original.as_ref().is_some_and(|o| o.kept.is_none()) && !back.has_original());
    // A message without one writes nothing of it, and a file from before reads as none.
    let plain = Message { id: 4, ..Default::default() };
    assert!(!serde_json::to_string(&plain).unwrap().contains("original"));
    let old: Message = serde_json::from_str(r#"{"id":4,"subject":"Before"}"#).unwrap();
    assert!(old.original.is_none());
    // Debug says how large it is, not what it holds.
    assert_eq!(format!("{:?}", m.original.unwrap()), format!("Original({} bytes)", bytes.len()));
}

#[test]
fn a_message_to_fetch_again_lets_its_original_go() {
    let mut m = Message { original: Original::new(b"x".to_vec()), ..Default::default() };
    m.to_fetch_again();
    assert!(m.original.is_none());
}

#[test]
fn a_mailbox_keeps_originals_within_its_cap() {
    let mut mb = crate::Mailbox::with_local_account("Avery", "avery@example.org");
    let inbox = mb.inbox().unwrap();
    assert!(mb.room_for_original(crate::MAX_ORIGINALS));
    assert!(!mb.room_for_original(crate::MAX_ORIGINALS + 1));
    // Originals named on disk count with their length, without their bytes in memory.
    let big = ContentRef { sha256: [1; 32], len: crate::MAX_ORIGINALS - 10 };
    let first = Message { folder: inbox, original: Some(Original { data: Arc::default(), kept: Some(big) }), ..Default::default() };
    let first = mb.add_message(first).unwrap();
    assert!(mb.message(first).unwrap().has_original());
    // One more past the cap is kept without its original; one that fits, with it.
    let over = mb.add_message(Message { folder: inbox, original: Original::new(vec![b'x'; 11]), ..Default::default() }).unwrap();
    assert!(mb.message(over).unwrap().original.is_none());
    // But one kept Encrypted, whose bytes are all it holds, is refused (CodeRabbit on #1116).
    let sealed = Message { folder: inbox, original: Original::new(vec![b'x'; 11]), sealed_draft: true, ..Default::default() };
    assert!(mb.add_message(sealed).is_err());
    let fits = mb.add_message(Message { folder: inbox, original: Original::new(vec![b'x'; 10]), ..Default::default() }).unwrap();
    assert!(mb.message(fits).unwrap().has_original());
}
