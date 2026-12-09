// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A Microsoft draft brought down keeps the delivery receipt the server has for it. Mail that
//! comes in never takes one, and a change still waiting to go up stays.

use mailcraft_model::sync::ServerMessage;
use mailcraft_model::{AccountKind, Folder, FolderKind, Mailbox, Message, ServerFolder};

use super::*;

/// A Microsoft account with one folder of `kind`, and one message in it when `present`.
fn mailbox(kind: FolderKind, present: bool) -> (Mailbox, Id, Id) {
    let mut mb = Mailbox::with_local_account("avery@mail.example", "Avery");
    let account = mb.accounts[0].id;
    mb.accounts[0].kind = AccountKind::Microsoft;
    let folder = mb.alloc_id();
    let server = Some(ServerFolder { id: "F".into(), ..Default::default() });
    let name = if kind == FolderKind::Drafts { "Drafts" } else { "Inbox" };
    mb.folders.push(Folder { id: folder, account, name: name.into(), kind, server, ..Default::default() });
    if present {
        let server = ServerMessage { id: "E1".into(), folder: "F".into(), change_key: "CK1".into(), ..Default::default() };
        let m = Message { folder, draft: kind == FolderKind::Drafts, server: Some(server), subject: "Plans".into(), ..Default::default() };
        mb.add_message(m).unwrap();
    }
    (mb, account, folder)
}

fn page(draft: Option<bool>, asked: Option<bool>) -> MessagePage {
    let server = ServerMessage { id: "E1".into(), folder: "F".into(), change_key: "CK1".into(), ..Default::default() };
    MessagePage {
        folder: "F".into(),
        messages: vec![GraphMessage { server, draft, delivery_receipt: asked, subject: "Plans".into(), ..Default::default() }],
        ..Default::default()
    }
}

fn brought(mb: &Mailbox) -> &Message {
    mb.messages.values().find(|m| m.subject == "Plans").unwrap()
}

#[test]
fn a_draft_brought_down_keeps_the_delivery_receipt_the_server_has() {
    let (mut mb, account, _) = mailbox(FolderKind::Drafts, false);
    take_page(&mut mb, &mut ServerIndex::default(), account, &page(Some(true), Some(true)), &mut Down::default());
    let m = brought(&mb);
    assert!(m.draft && m.delivery_receipt);
}

#[test]
fn mail_that_comes_in_never_takes_a_delivery_receipt() {
    let (mut mb, account, _) = mailbox(FolderKind::Inbox, false);
    take_page(&mut mb, &mut ServerIndex::default(), account, &page(Some(false), Some(true)), &mut Down::default());
    let m = brought(&mb);
    assert!(!m.draft && !m.delivery_receipt);
    // Left unsaid, the same: nothing is set.
    let (mut mb, account, _) = mailbox(FolderKind::Inbox, false);
    take_page(&mut mb, &mut ServerIndex::default(), account, &page(None, None), &mut Down::default());
    assert!(!brought(&mb).delivery_receipt);
}
