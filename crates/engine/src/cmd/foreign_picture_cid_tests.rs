// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A draft or a sent message another program wrote, opened to be written again (#2579): a picture
//! its HTML shows by `cid:` stays in the text whatever its Content-ID looks like (Outlook's
//! `image001.png@…`), checked as any picture a draft hands back is, and goes out again under a
//! Content-ID of this program's.

use mailcraft_model::{Attachment, Body, FolderKind, Id, Message};
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::{Compose, Session, sample};

/// A Content-ID as Outlook writes one for a picture in the text.
const OUTLOOK_CID: &str = "image001.png@01DA2B3C.4D5E6F70";

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn compose(s: &Session) -> &Compose {
    s.compose.as_ref().unwrap()
}

/// The bytes of a PNG file (as far as its first bytes say), `extra` of `fill` after them.
fn png(extra: usize, fill: u8) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\nIHDR....".to_vec();
    v.resize(v.len() + extra, fill);
    v
}

fn inline(cid: &str, name: &str, data: Vec<u8>) -> Attachment {
    Attachment { content_id: cid.into(), inline: true, ..Attachment::new(name, "image/png", data) }
}

/// A message another program wrote, with `html` and `parts`, in the default account's folder of
/// `kind` (a draft in Drafts).
fn written_elsewhere(s: &mut Session, kind: FolderKind, html: &str, parts: Vec<Attachment>) -> Id {
    let account = s.mailbox.default_account().unwrap();
    let (account, from) = (account.id, account.email.clone());
    let folder = s.mailbox.folder_of_kind(account, kind).unwrap();
    let m = Message {
        account,
        folder,
        draft: kind == FolderKind::Drafts,
        from: mailcraft_model::Address::new("", &from),
        to: vec![mailcraft_model::Address::new("", "maya@lumen.example")],
        subject: "Chart".into(),
        message_id: "elsewhere.1@example.org".into(),
        body: Body { text: "See the chart".into(), html: Some(format!("<html><body>{html}</body></html>")) },
        attachments: parts,
        ..Default::default()
    };
    s.mailbox.add_message(m).unwrap()
}

/// The saved draft of the message being written.
fn saved(s: &mut Session) -> Message {
    run(s, "compose.saveDraft", json!({}));
    let id = compose(s).draft.expect("saved");
    s.mailbox.message(id).unwrap().clone()
}

/// What a picture may not be is refused under any Content-ID, as under this program's own: bytes
/// that are not a picture, a part that is not inline, and an inline part the HTML doesn't show.
/// They stay attachments.
#[test]
fn a_part_under_another_programs_content_id_is_checked_as_any_picture() {
    let mut s = session();
    let script = inline("image001.png@01DA2B3C.4D5E6F70", "a.png", b"<html><script>alert(1)</script>".to_vec());
    let attached = Attachment { content_id: "image002.png@01DA2B3C.4D5E6F70".into(), ..Attachment::new("b.png", "image/png", png(8, 7)) };
    let unshown = inline("image003.png@01DA2B3C.4D5E6F70", "c.png", png(8, 9));
    let html = format!("<div>x<img src=\"cid:{}\"><img src=\"cid:{}\"></div>", script.content_id, attached.content_id);
    let id = written_elsewhere(&mut s, FolderKind::Drafts, &html, vec![script, attached, unshown]);
    run(&mut s, "mail.editDraft", json!({"id": id}));
    let c = compose(&s);
    assert!(c.pictures.is_empty() && c.body.text().pictures().is_empty(), "none is taken as a picture: {:?}", c.pictures);
    assert_eq!(c.attachments.len(), 3, "all stay attachments");
}

/// The bytes of each part of `m`, in order.
fn parts_of(m: &Message) -> Vec<Vec<u8>> {
    m.attachments.iter().map(|a| a.data.to_vec()).collect()
}

/// The draft another program wrote with `html` and `parts`, opened in the editor and saved again:
/// what the editor had (its pictures, its attachments), and the parts the saved draft has.
fn opened_and_saved(html: &str, parts: Vec<Attachment>) -> (Compose, Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let mut s = session();
    let id = written_elsewhere(&mut s, FolderKind::Drafts, html, parts);
    let before = parts_of(s.mailbox.message(id).unwrap());
    run(&mut s, "mail.editDraft", json!({"id": id}));
    let c = compose(&s).clone();
    (c, before, parts_of(&saved(&mut s)))
}

/// Two parts under one Content-ID another program gave (a picture and a different picture or a
/// file, as a hand-made or broken message can have): the text can't take one without the other
/// leaving the attachments with it, so both stay attachments and every part is saved again.
#[test]
fn a_part_sharing_its_content_id_with_another_is_not_lost() {
    let other = Attachment { content_id: OUTLOOK_CID.into(), ..Attachment::new("notes.pdf", "application/pdf", b"%PDF-1.4 notes".to_vec()) };
    let parts = vec![inline(OUTLOOK_CID, "image001.png", png(8, 1)), inline(OUTLOOK_CID, "image001.png", png(8, 2)), other];
    let (c, before, after) = opened_and_saved(&format!("<p>See<img src=\"cid:{OUTLOOK_CID}\"></p>"), parts);
    assert_eq!(after, before, "every part is saved again");
    assert!(c.pictures.is_empty(), "{:?}", c.pictures);
    assert_eq!(c.attachments.len(), 3, "{:?}", c.attachments);
}
