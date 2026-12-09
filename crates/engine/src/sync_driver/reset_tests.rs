// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A mailbox that takes the place of the open one starts the sync driver afresh: none of what it
//! remembered of the old mailbox's accounts is kept (their ids may name other accounts). An
//! account that is removed takes with it what the driver remembered of it, whatever job it was for.

use mailcraft_model::{Id, Mailbox};

use super::auto_replies::Trouble;
use super::free_busy::Key;
use super::{Driver, Note};
use crate::Session;

/// What the driver remembers that belongs to no account.
fn global(driver: &mut Driver) {
    driver.thinning.started(1, 10.0);
    driver.thinning.now = true;
    driver.calendar.directory = true;
    driver.calendar.due = true;
    driver.calendar.last_check.push("a line".into());
    driver.calendar.opened = Some((3, None));
    driver.calendar.settled(4);
    driver.calendar.shared_done(4);
    driver.fetch.idle_until = 9.0;
    driver.fetch.offline = true;
}

/// What the driver remembers of `account`, in every part of it.
fn busy_for(driver: &mut Driver, account: Id) {
    driver.calendar.by_hand.insert(account);
    driver.calendar.due_for.insert(account);
    driver.calendar.extras_missing.insert(account);
    driver.calendar.send_waits.insert(account);
    driver.calendar.settings_asked.insert(account, 5.0);
    driver.calendar.book.started(account, 5.0);
    driver.calendar.book.failed(account, 5.0);
    driver.calendar.book.waiting_since(account, 2, 5.0);
    driver.calendar.consent_needed.insert(account);
    driver.calendar.checked.insert(account, 4.0);
    driver.calendar.shared_perm.insert(account, super::SharedPermission::Needed);
    driver.favorites.missing.insert(account, 1.0);
    driver.favorites.notes.insert(account, Note::Offer);
    driver.favorites.connected.insert(account);
    driver.favorites.directories.insert(account, mailcraft_model::Directory::Personal);
    driver.favorites.tenants.insert(account, "t".into());
    driver.fetch.stuck.insert(account, (2, 9.0));
    driver.tasks.perm.insert(account, super::Permission::Needed);
    driver.tasks.settling.insert(account, 2);
    driver.tasks.book.started(account, 5.0);
    driver.rules.perm.insert(account, super::Permission::Needed);
    driver.rules.settling.insert(account, 2);
    driver.rules.read.insert(account);
    driver.rules.unreadable.insert(account);
    driver.rules.book.started(account, 5.0);
    driver.auto_replies.asking(account);
    driver.auto_replies.hold(account, Default::default());
    driver.auto_replies.waiting.insert(account, Default::default());
    driver.auto_replies.trouble.insert(account, Trouble::SignInToRead);
    driver.auto_replies.started(account, 5.0);
    driver.free_busy.note(
        Key { account, day: mailcraft_time::Date::new(2026, 10, 14).unwrap(), people: vec!["a@b.example".into()] },
        1.0,
        None,
        "x".into(),
    );
    driver.sending.waits.insert(account);
}

#[test]
fn another_mailbox_takes_the_place_with_a_driver_that_remembers_nothing() {
    let mut session = Session::new(Mailbox::with_local_account("", ""));
    global(&mut session.driver);
    busy_for(&mut session.driver, 7);
    assert_ne!(format!("{:?}", session.driver), format!("{:?}", Driver::default()), "the test fills it");
    session.replace_mailbox(Mailbox::with_local_account("", ""), None);
    assert_eq!(format!("{:?}", session.driver), format!("{:?}", Driver::default()));
}

#[test]
fn what_the_host_set_is_not_the_mailboxs_and_stays() {
    let mut session = Session::new(Mailbox::with_local_account("", ""));
    assert!(session.driver.auto_sync());
    session.driver.set_auto_sync(false);
    session.replace_mailbox(Mailbox::with_local_account("", ""), None);
    assert!(!session.driver.auto_sync());
    session.driver.set_auto_sync(true);
    session.replace_mailbox(Mailbox::with_local_account("", ""), None);
    assert!(session.driver.auto_sync());
}
