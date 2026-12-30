// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a review of the phone's fetching found (MB3.17): shutdown with a call waiting, the queue
//! of an account, the results of a search, what "whole" says, an attachment asked for in another
//! mailbox, and a connection that can't be told from a metered one. Nothing here leaves this
//! machine; every message is invented.

use std::sync::Arc;
use std::time::Duration;

use mailcraft_engine::cmd::graph_mail::apply_graph_mail;
use mailcraft_model::sync::{
    DraftDone, FolderListing, GraphFolder, GraphMailResult, GraphMessage, GraphSearchResult, MessagePage, SendDone, SendOutcome, ServerDraft,
    ServerMessage,
};
use mailcraft_model::{FlagStatus, FolderKind, Mailbox, Message};
use serde_json::json;

use crate::fake_tests::{block_on, now};
use crate::fetch_tests::{EMAIL, core_with, id_of, message, nothing_found, runner, session, whole};
use crate::{Core, CoreError};

#[test]
fn a_call_that_waits_for_a_message_when_the_core_shuts_down_ends_and_does_not_wait_for_ever() {
    let (run, fake) = runner(Arc::new(whole), nothing_found(), false);
    let (core, _, _) = core_with(run, false);
    let m1 = id_of(&core, "m1");
    // Everything is called off (as `shutdown` does first) and an attachment is asked for after.
    core.sync.cancel_fetches(None);
    let (tx, rx) = std::sync::mpsc::channel();
    let asking = core.clone();
    std::thread::spawn(move || {
        let _ = tx.send(block_on(asking.attachment(m1, 0)));
    });
    let answer = rx.recv_timeout(Duration::from_secs(5)).expect("the call waits for ever");
    assert!(matches!(answer, Err(CoreError::Cancelled)), "{answer:?}");
    fake.release();
}

#[test]
fn a_message_is_whole_only_when_nothing_of_it_is_missing() {
    let (run, _fake) = runner(Arc::new(whole), nothing_found(), true);
    let (core, _, _) = core_with(run, false);
    let m1 = id_of(&core, "m1");
    block_on(core.call(move |s| {
        let m = s.mailbox.messages.get_mut(&m1).map(Arc::make_mut).unwrap();
        m.unfetched = false;
        m.incomplete = true;
        Ok(())
    }))
    .unwrap();
    assert!(!block_on(core.message(m1, 360.0, false)).unwrap().whole, "still incomplete");
    block_on(core.call(move |s| {
        let m = s.mailbox.messages.get_mut(&m1).map(Arc::make_mut).unwrap();
        (m.incomplete, m.not_downloaded) = (false, 10_000);
        Ok(())
    }))
    .unwrap();
    assert!(!block_on(core.message(m1, 360.0, false)).unwrap().whole, "too large to download");
    block_on(core.call(move |s| {
        let m = s.mailbox.messages.get_mut(&m1).map(Arc::make_mut).unwrap();
        m.not_downloaded = 0;
        Ok(())
    }))
    .unwrap();
    assert!(block_on(core.message(m1, 360.0, false)).unwrap().whole);
}

#[test]
fn an_attachment_is_never_read_from_another_mailbox_than_the_one_it_was_asked_in() {
    let mut s = session();
    let opening = s.openings();
    let m1 = s.mailbox.messages.values().find(|m| m.server.as_ref().is_some_and(|sv| sv.id == "m1")).map(|m| m.id).unwrap();
    // The same mailbox: the message is looked at (and has no such attachment).
    assert!(
        matches!(crate::fetch_api::in_opening(&s, opening, |s| crate::attachments::read_in(s, m1, 0, usize::MAX, None)), Err(e) if !matches!(e, CoreError::Cancelled))
    );
    // Another mailbox is opened (File › Open) while the call waited.
    s.replace_mailbox(Mailbox::with_local_account("", ""), None);
    assert!(matches!(
        crate::fetch_api::in_opening(&s, opening, |s| crate::attachments::read_in(s, m1, 0, usize::MAX, None)),
        Err(CoreError::Cancelled)
    ));
}

/// The copy in Sent Items of the draft sent from here, as the server lists it and its search finds it.
fn filed() -> GraphMessage {
    GraphMessage { message_id: "<D1@mail.example>".into(), ..message("s9", "Figures", now(), "sent") }
}

/// A draft sent from here just now, then flagged and moved to Archive, Drafts not read since: its id here,
/// and that of Archive.
fn sent_flagged_and_moved(core: &Core, account: u64) -> (u64, u64) {
    block_on(core.call(move |s| {
        let folder = |id: &str, kind| GraphFolder { id: id.into(), name: format!("{kind:?}"), kind, ..Default::default() };
        let folders = vec![
            folder("in", FolderKind::Inbox),
            folder("arch", FolderKind::Archive),
            folder("drafts", FolderKind::Drafts),
            folder("sent", FolderKind::Sent),
        ];
        let listing = Some(FolderListing { folders, complete: true });
        apply_graph_mail(s, GraphMailResult { account, email: EMAIL.into(), listing, ..Default::default() }).unwrap();
        let outbox = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
        let id = s
            .mailbox
            .add_message(Message {
                folder: outbox,
                message_id: "d1@here.example".into(),
                subject: "Figures".into(),
                date: now(),
                read: true,
                server: Some(ServerMessage { id: "d1".into(), folder: "drafts".into(), read: Some(true), ..Default::default() }),
                server_draft: Some(ServerDraft { marker: "mc-1".into(), ..Default::default() }),
                ..Default::default()
            })
            .unwrap();
        let draft = Some(DraftDone { id: "d1".into(), message_id: "D1@mail.example".into(), ..Default::default() });
        let sent = vec![SendDone { message: id, outcome: SendOutcome::Sent, draft, ..Default::default() }];
        apply_graph_mail(s, GraphMailResult { account, email: EMAIL.into(), sent, ..Default::default() }).unwrap();
        let archive = s.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
        s.run("mail.flag", &json!({"ids": [id], "flag": "flagged"})).unwrap();
        s.run("mail.move", &json!({"ids": [id], "folder": archive})).unwrap();
        Ok((id, archive))
    }))
    .unwrap()
}

/// #177: the server's search finds the copy of a message just sent before it is known that its draft left
/// Drafts, on the first page or a later one: it is left out, and the answer says to ask again. The message
/// then becomes that copy, with what was done to it, and the same search names it.
#[test]
fn a_search_never_adds_a_second_copy_of_a_message_just_sent() {
    for later in [false, true] {
        let found = move |_: &str, next: &str| {
            let first = GraphSearchResult {
                messages: vec![message("o1", "Old figures", now() - 90 * 86_400, "in")],
                next: "p2".into(),
                ..Default::default()
            };
            if later && next.is_empty() { first } else { GraphSearchResult { messages: vec![filed()], ..Default::default() } }
        };
        let (run, _fake) = runner(Arc::new(whole), Arc::new(found), true);
        let (core, _, account) = core_with(run, false);
        let (id, archive) = sent_flagged_and_moved(&core, account);
        let search = || {
            let first = block_on(core.search_server(account, "figures".into())).unwrap();
            if !later {
                return first;
            }
            assert!(first.more && first.messages.len() == 1 && first.left_out == 0 && first.errors.is_empty(), "{first:?}");
            block_on(core.search_server_more(account)).unwrap()
        };
        let here = || {
            block_on(core.call(|s| {
                let row = |m: &Message| (m.id, m.folder, m.flag, m.server.as_ref().map(|s| s.id.clone()).unwrap_or_default());
                Ok(s.mailbox.messages.values().filter(|m| m.subject == "Figures").map(|m| row(m)).collect::<Vec<_>>())
            }))
            .unwrap()
        };

        let answer = search();
        assert!(answer.messages.is_empty() && answer.left_out == 1 && !answer.more, "later {later}: {answer:?}");
        assert!(answer.errors.len() == 1 && answer.errors[0].contains("try again in a few minutes"), "later {later}: {answer:?}");
        assert_eq!(here(), [(id, archive, FlagStatus::Flagged, "d1".to_string())], "later {later}");

        block_on(core.call(move |s| {
            let page = |folder: &str| MessagePage { folder: folder.into(), link: format!("{folder}-link"), caught_up: true, ..Default::default() };
            let pages = vec![MessagePage { messages: vec![filed()], ..page("sent") }, MessagePage { removed: vec!["d1".into()], ..page("drafts") }];
            apply_graph_mail(s, GraphMailResult { account, email: EMAIL.into(), pages, whole: true, ..Default::default() }).unwrap();
            Ok(())
        }))
        .unwrap();
        assert_eq!(here(), [(id, archive, FlagStatus::Flagged, "s9".to_string())], "later {later}");
        let answer = search();
        assert_eq!((answer.messages, answer.left_out, answer.errors), (vec![id], 0, vec![]), "later {later}");
    }
}
