// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a review of the phone's fetching found (MB3.17): shutdown with a call waiting, the queue
//! of an account, the results of a search, what "whole" says, an attachment asked for in another
//! mailbox, and a connection that can't be told from a metered one. Nothing here leaves this
//! machine; every message is invented.

use std::sync::Arc;
use std::time::Duration;

use mailcraft_model::Mailbox;

use crate::CoreError;
use crate::fake_tests::block_on;
use crate::fetch_tests::{core_with, id_of, message, nothing_found, runner, session, whole};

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
