// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a message says in place of a text that can't be read here ([`UNAVAILABLE`]) is never the
//! message: with its text, its HTML, a file or the bytes it is kept as missing from the content
//! folder, it isn't sent, goes over nothing on a server, isn't opened to be written again and isn't
//! exported. It names its content still, so that a folder that comes back makes it whole again.

use mailcraft_model::sync::{SendUp, ServerDraft, ServerMessage};
use mailcraft_model::{AccountKind, FolderKind, Original};

use super::*;
use crate::cmd::graph_send::{KEPT_ENCRYPTED_HELD, UNREADABLE_COPY_HELD, UNREADABLE_HELD};

const KINDS: [AccountKind; 4] = [AccountKind::Imap, AccountKind::Microsoft, AccountKind::Exchange, AccountKind::Jmap];

/// Which part of the message is missing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gone {
    Text,
    Html,
    File,
}
const PARTS: [Gone; 3] = [Gone::Text, Gone::Html, Gone::File];

/// A message with a part of every kind, each large enough for a content file of its own.
fn letter() -> Message {
    Message {
        subject: "Quarter".into(),
        from: Address::new("Avery Quinn", "avery@example.org"),
        to: vec![Address::new("Ada Aldrin", "ada@example.org")],
        date: 1_700_000_500,
        body: mailcraft_model::Body { text: long_text(901), html: Some(format!("<p>{}</p>", long_text(902))) },
        attachments: vec![Attachment::new("figures.bin", "application/octet-stream", noise(903, 6_000))],
        ..Default::default()
    }
}

/// A session on a mailbox whose account is of `kind`, with [`letter`] as `change` makes it in the
/// folder of kind `folder`, saved in `tmp` and opened again with the content files of `gone`
/// removed: `noticed` while opening, or not looked for yet. The account, the message, and the
/// files taken away.
fn with_gone(tmp: &Temp, kind: AccountKind, folder: FolderKind, gone: &[Vec<u8>], noticed: bool, change: impl Fn(&mut Message)) -> (Session, Id, Id) {
    let path = tmp.file();
    let mut mb = mailbox(2);
    let account = mb.accounts[0].id;
    mb.account_mut(account).unwrap().kind = kind;
    let mut m = letter();
    m.folder = mb.folder_of_kind(account, folder).unwrap();
    change(&mut m);
    let id = mb.add_message(m).unwrap();
    save(&path, &mb).unwrap();
    clear_cache();
    for bytes in gone {
        fs::remove_file(blob_file(&path, bytes)).unwrap();
    }
    *lock(&shared(&path).state) = State::default();
    let launch = if noticed { Launch::default() } else { Launch { checks_later: true, rows: Some(0), park: false } };
    let mut s = Session::new(open_as(&path, &OpenProgress::default(), launch).unwrap().mailbox);
    s.path = Some(path);
    (s, account, id)
}

fn bytes_of(gone: Gone) -> Vec<u8> {
    let m = letter();
    match gone {
        Gone::Text => m.body.text.into_bytes(),
        Gone::Html => m.body.html.unwrap().into_bytes(),
        Gone::File => m.attachments[0].data.to_vec(),
    }
}

/// The content file of `bytes` is back in its folder.
fn put_back(s: &Session, bytes: &[u8]) {
    let file = blob_file(s.path.as_deref().unwrap(), bytes);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
    clear_cache();
}

/// What the next run of `account` would send, whichever way it goes.
fn goes(s: &Session, account: Id) -> Vec<Message> {
    if s.mailbox.account(account).unwrap().kind == AccountKind::Imap {
        return crate::cmd::account::sync_request(s, account).unwrap().outbox;
    }
    let mime = |up: SendUp| *up.mime.expect("no draft of a server's here");
    crate::cmd::graph_send::sends(s, account).into_iter().map(mime).collect()
}

#[test]
fn a_message_that_cannot_be_read_whole_is_never_sent() {
    let mut went = Vec::new();
    for kind in KINDS {
        for gone in PARTS {
            for noticed in [true, false] {
                let tmp = Temp::new("unreadable-sent");
                let (s, a, _) = with_gone(&tmp, kind, FolderKind::Outbox, &[bytes_of(gone)], noticed, |_| ());
                if !goes(&s, a).is_empty() {
                    went.push(format!("{kind:?}, {gone:?}, noticed: {noticed}"));
                }
            }
        }
    }
    assert!(went.is_empty(), "sent all the same: {went:#?}");
}

#[test]
fn a_message_handed_to_a_server_already_is_not_let_go_again_by_its_file_coming_back() {
    let tmp = Temp::new("unreadable-sending");
    let (mut s, a, id) = with_gone(&tmp, AccountKind::Microsoft, FolderKind::Outbox, &[bytes_of(Gone::Text)], true, |m| m.sending = true);
    s.send_hold_unanswered(a);
    let held = s.mailbox.message(id).unwrap().held.clone();
    assert!(held != UNREADABLE_HELD && !held.is_empty(), "{held}");
    put_back(&s, &bytes_of(Gone::Text));
    s.send_hold_unanswered(a);
    assert_eq!(s.mailbox.message(id).unwrap().held, held);
    assert!(goes(&s, a).is_empty());
}

#[test]
fn a_draft_that_cannot_be_read_whole_goes_over_nothing_on_its_server() {
    let mut went = Vec::new();
    for kind in [AccountKind::Microsoft, AccountKind::Exchange] {
        for gone in PARTS {
            for noticed in [true, false] {
                let why = format!("{kind:?}, {gone:?}, noticed: {noticed}");
                let tmp = Temp::new("unreadable-draft");
                let (s, a, _) = with_gone(&tmp, kind, FolderKind::Drafts, &[bytes_of(gone)], noticed, |m| {
                    m.draft = true;
                    m.server = Some(ServerMessage { id: "D1".into(), folder: "F".into(), ..Default::default() });
                    m.server_draft = Some(ServerDraft { pending: true, marker: "marker".into(), ..Default::default() });
                });
                let (ups, waiting) = crate::cmd::graph_drafts::draft_changes(&s, a, 10);
                assert_eq!(waiting, 1, "{why}");
                if !ups.is_empty() {
                    went.push(why);
                    continue;
                }
                put_back(&s, &bytes_of(gone));
                let (ups, _) = crate::cmd::graph_drafts::draft_changes(&s, a, 10);
                assert_eq!(ups.len(), 1, "{why}");
                assert_eq!(ups[0].body, Some(mailcraft_model::sync::DraftBody::of(&letter())), "{why}");
            }
        }
    }
    assert!(went.is_empty(), "went up all the same: {went:#?}");
}

#[test]
fn a_message_that_cannot_be_read_whole_is_not_exported_as_what_it_says_instead() {
    for gone in PARTS {
        for noticed in [true, false] {
            let why = format!("{gone:?}, noticed: {noticed}");
            let tmp = Temp::new("unreadable-export");
            let (mut s, a, id) = with_gone(&tmp, AccountKind::Imap, FolderKind::Sent, &[bytes_of(gone)], noticed, |_| ());
            let folder = s.mailbox.folder_of_kind(a, FolderKind::Sent).unwrap();
            assert!(s.run("file.exportMessage", &json!({"id": id})).is_err(), "{why}");
            let e = s.run("file.exportFolder", &json!({"id": folder})).unwrap_err().to_string();
            assert!(e.contains("can't be read on this computer: 1. The first is “Quarter”") && !e.contains("online"), "{why}: {e}");
            put_back(&s, &bytes_of(gone));
            let mbox = s.run("file.exportFolder", &json!({"id": folder})).unwrap();
            let all = mailcraft_mime_model::parse_mbox(&crate::cmd::base64_decode(mbox["data"].as_str().unwrap()).unwrap());
            assert_eq!(all[0].body.text.trim(), letter().body.text.trim(), "{why}");
        }
    }
}

/// File › Save As of `s`, opened again: what the copy's file keeps of the messages.
fn copied(tmp: &Temp, s: &mut Session) -> Session {
    let copy = tmp.0.join("copy.mailcraft");
    s.run("file.saveAs", &json!({"path": copy.to_string_lossy()})).unwrap();
    let mut s = Session::new(whole(&copy));
    s.path = Some(copy);
    s
}

/// No HTML beside the text: the text is all it says.
fn plain(m: &mut Message) {
    m.body.html = None;
}

#[test]
fn a_copy_never_sends_what_a_message_says_in_place_of_its_text() {
    let mut went = Vec::new();
    for kind in KINDS {
        for change in [plain as fn(&mut Message), |_| ()] {
            for ran in [true, false] {
                let tmp = Temp::new("unreadable-copy-sent");
                let (mut s, a, id) = with_gone(&tmp, kind, FolderKind::Outbox, &[bytes_of(Gone::Text)], true, change);
                let why = format!("{kind:?}, HTML: {}, held before: {ran}", s.mailbox.message(id).unwrap().body.html.is_some());
                if ran {
                    assert_eq!(s.send_hold_unanswered(a).as_deref(), Some(UNREADABLE_HELD), "{why}");
                }
                let mut s = copied(&tmp, &mut s);
                // What a version from before this goes by, and Send Again of every version.
                let m = s.mailbox.message(id).unwrap();
                let marked = m.held == UNREADABLE_COPY_HELD && m.only_a_part_here();
                s.send_hold_unanswered(a);
                let again = s.run("mail.sendAgain", &json!({"id": id})).is_ok();
                if !marked || again || !goes(&s, a).is_empty() {
                    went.push(format!("{why}: marked: {marked}, Send Again: {again}"));
                }
            }
        }
    }
    assert!(went.is_empty(), "sent all the same: {went:#?}");
}

/// A message kept Encrypted, or sent so, is in the bytes it is kept as alone: its text is a note.
#[test]
fn a_note_is_never_taken_for_the_message_whose_bytes_cannot_be_read() {
    let bytes = mailcraft_mime_model::smime_enveloped(&noise(904, 3_000)).unwrap();
    let kept = |m: &mut Message| {
        m.original = Original::new(bytes.clone());
        m.body = mailcraft_model::Body { text: "This message was Encrypted when it was sent.".into(), html: None };
        m.attachments.clear();
        m.encrypt = Some(true);
    };
    let stored = {
        let mut m = letter();
        kept(&mut m);
        m.original_bytes().unwrap().to_vec()
    };
    let tmp = Temp::new("unreadable-note");
    let (mut s, a, id) = with_gone(&tmp, AccountKind::Imap, FolderKind::Sent, std::slice::from_ref(&stored), true, kept);
    let folder = s.mailbox.folder_of_kind(a, FolderKind::Sent).unwrap();
    assert!(s.run("mail.resend", &json!({"id": id})).is_err());
    assert!(s.run("mail.forward", &json!({"id": id})).is_err());
    assert!(s.run("file.exportFolder", &json!({"id": folder})).is_err());
    assert!(s.mailbox.message(id).unwrap().has_original(), "it is named still");
    for kind in KINDS {
        let tmp = Temp::new("unreadable-note-outbox");
        let (mut s, a, id) = with_gone(&tmp, kind, FolderKind::Outbox, std::slice::from_ref(&stored), true, |m| {
            kept(m);
            m.encrypt = None;
        });
        assert!(goes(&s, a).is_empty(), "{kind:?}");
        assert_eq!(s.send_hold_unanswered(a).as_deref(), Some(UNREADABLE_HELD), "{kind:?}");
        assert_eq!(s.mailbox.message(id).unwrap().held, UNREADABLE_HELD, "{kind:?}");
        // Nor from a copy of the mailbox, where the note is all there is of it.
        let mut copy = copied(&tmp, &mut s);
        copy.send_hold_unanswered(a);
        assert_eq!(copy.mailbox.message(id).unwrap().held, UNREADABLE_COPY_HELD, "{kind:?}");
        assert!(copy.run("mail.sendAgain", &json!({"id": id})).is_err() && goes(&copy, a).is_empty(), "{kind:?}");
        // Its bytes are back: it isn't sent still, and says why from the same run on.
        put_back(&s, &stored);
        assert_eq!(s.send_hold_unanswered(a).as_deref(), Some(KEPT_ENCRYPTED_HELD), "{kind:?}");
        assert_eq!(s.mailbox.message(id).unwrap().held, KEPT_ENCRYPTED_HELD, "{kind:?}");
        assert!(goes(&s, a).is_empty(), "{kind:?}");
        assert_eq!(s.send_hold_unanswered(a), None, "{kind:?}");
    }
}
