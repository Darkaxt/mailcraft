// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::keep::*;

/// The browser's storage for one origin, shared by every tab; `full` refuses that many writes.
#[derive(Default)]
struct Fake {
    items: RefCell<HashMap<String, String>>,
    full: Cell<usize>,
    writes: Cell<usize>,
}

impl Store for Fake {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.items.borrow().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        if self.full.get() > 0 {
            self.full.set(self.full.get() - 1);
            return Err("full".into());
        }
        self.writes.set(self.writes.get() + 1);
        self.items.borrow_mut().insert(key.into(), value.into());
        Ok(())
    }
    fn remove(&self, key: &str) -> Result<(), String> {
        self.items.borrow_mut().remove(key);
        Ok(())
    }
    fn keys(&self) -> Result<Vec<String>, String> {
        Ok(self.items.borrow().keys().cloned().collect())
    }
}

impl Fake {
    fn with(text: &str) -> Fake {
        let fake = Fake::default();
        fake.put(text);
        fake
    }
    /// What a page that knows nothing of the keeper (an older version still open) writes.
    fn put(&self, text: &str) {
        self.items.borrow_mut().insert(MAILBOX_KEY.into(), text.into());
    }
    fn mailbox(&self) -> Option<String> {
        self.items.borrow().get(MAILBOX_KEY).cloned()
    }
}

/// A storage that can't be read (a browser without one for the page, or one that refuses).
struct Locked;

impl Store for Locked {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Err("denied".into())
    }
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn remove(&self, _: &str) -> Result<(), String> {
        Err("denied".into())
    }
    fn keys(&self) -> Result<Vec<String>, String> {
        Err("denied".into())
    }
}

/// Open as the page does: read, and taken as a mailbox.
fn opened(store: &impl Store) -> Keeper {
    let (mut tab, _) = Keeper::open(store, false);
    tab.readable();
    tab
}

#[test]
fn a_save_is_kept_and_opens_again() {
    let store = Fake::default();
    let (mut tab, text) = Keeper::open(&store, false);
    assert_eq!(text, Ok(None));
    tab.readable();
    tab.save(&store, "one").unwrap();
    tab.save(&store, "two").unwrap();
    let (mut again, text) = Keeper::open(&store, false);
    assert_eq!(text, Ok(Some("two".into())));
    again.readable();
    again.save(&store, "three").unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("three"));
    assert_eq!(again.state(), State::Kept);
}

#[test]
fn nothing_is_written_until_what_was_read_is_taken_as_a_mailbox() {
    // A page that read the text but never said it was a mailbox writes nothing.
    let store = Fake::with("{not a mailbox");
    let (mut tab, _) = Keeper::open(&store, false);
    assert_eq!(tab.state(), State::Held);
    assert_eq!(tab.save(&store, "sample"), Err(Unkept::Held));
    assert_eq!(store.writes.get(), 0);
}

#[test]
fn an_unreadable_mailbox_is_never_written_until_the_owner_replaces_it() {
    let store = Fake::with("{not a mailbox");
    let (mut tab, _) = Keeper::open(&store, false);
    tab.unreadable();
    assert_eq!(tab.state(), State::Held);
    for _ in 0..3 {
        assert_eq!(tab.save(&store, "sample"), Err(Unkept::Held));
    }
    assert_eq!(store.writes.get(), 0);
    tab.replace(&store, "fresh", Some(fingerprint("{not a mailbox"))).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("fresh"));
    tab.save(&store, "fresh 2").unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("fresh 2"));
    assert_eq!(tab.state(), State::Kept);
}

#[test]
fn a_storage_that_cant_be_read_is_never_written() {
    let (mut tab, text) = Keeper::open(&Locked, false);
    assert_eq!(text, Err("denied".into()));
    tab.readable();
    assert_eq!(tab.save(&Locked, "x"), Err(Unkept::Held));
    assert_eq!(tab.state(), State::Unreadable);
    // Nothing is known of what it holds: it isn't replaced either.
    assert_eq!(tab.replace(&Locked, "x", None), Err(Unkept::Unreadable));
}

#[test]
fn a_full_storage_changes_nothing_and_the_next_save_tries_again() {
    let store = Fake::with("old");
    let mut tab = opened(&store);
    store.full.set(1);
    assert_eq!(tab.save(&store, "new"), Err(Unkept::Failed("full".into())));
    assert_eq!(store.mailbox().as_deref(), Some("old"));
    assert_eq!(tab.state(), State::Kept);
    tab.save(&store, "new").unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("new"));
}

#[test]
fn a_stale_tab_never_writes_over_another_tabs_save() {
    let store = Fake::with("start");
    let mut a = opened(&store);
    let mut b = opened(&store);
    a.save(&store, "a's change").unwrap();
    assert_eq!(b.save(&store, "b's stale copy"), Err(Unkept::Behind));
    assert_eq!(store.mailbox().as_deref(), Some("a's change"));
    assert_eq!(b.state(), State::Behind);
    // And from then on, until the owner chooses.
    a.save(&store, "a's second").unwrap();
    assert_eq!(b.save(&store, "b again"), Err(Unkept::Behind));
    assert_eq!(store.mailbox().as_deref(), Some("a's second"));
    // The owner's choice in b, with a copy of what is there now: now a is the one behind.
    b.replace(&store, "b wins", Some(fingerprint("a's second"))).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("b wins"));
    assert_eq!(a.save(&store, "a stale"), Err(Unkept::Behind));
}

#[test]
fn a_save_by_an_older_version_of_the_page_is_never_written_over() {
    let store = Fake::with("start");
    let mut tab = opened(&store);
    tab.save(&store, "mine").unwrap();
    store.put("written by a tab with the old page");
    assert_eq!(tab.save(&store, "mine 2"), Err(Unkept::Behind));
    assert_eq!(store.mailbox().as_deref(), Some("written by a tab with the old page"));
}

#[test]
fn a_mailbox_stored_by_an_older_version_opens_and_saves() {
    let store = Fake::with("legacy");
    let mut tab = opened(&store);
    tab.save(&store, "saved").unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("saved"));
    assert_eq!(store.items.borrow().len(), 1, "nothing stored beside it");
}

#[test]
fn a_tab_another_keeps_the_mailbox_for_replaces_nothing_until_it_lets_go() {
    let store = Fake::with("start");
    let mut keeping = opened(&store);
    let mut late = opened(&store);
    late.elsewhere();
    assert_eq!(late.state(), State::Elsewhere);
    assert_eq!(late.save(&store, "late"), Err(Unkept::Elsewhere));
    assert_eq!(late.replace(&store, "late", Some(fingerprint("start"))), Err(Unkept::Elsewhere), "never races the other tab's saves");
    keeping.save(&store, "kept").unwrap();
    // The other tab is closed: the lock is this one's now, and what is stored changed meanwhile.
    late.granted(&store);
    assert_eq!(late.state(), State::Behind);
    late.replace(&store, "late", Some(fingerprint("kept"))).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("late"));
    // A tab held at the start, with the lock elsewhere, waits the same way.
    let (mut held, _) = Keeper::open(&Fake::with("{bad"), false);
    held.unreadable();
    held.elsewhere();
    assert_eq!(held.state(), State::Elsewhere);
    assert_eq!(held.replace(&store, "x", Some(fingerprint("late"))), Err(Unkept::Elsewhere));
}

#[test]
fn every_replace_compares_with_what_the_owner_was_shown() {
    let store = Fake::with("{bad");
    let (mut tab, _) = Keeper::open(&store, false);
    tab.unreadable();
    // "Nothing stored" while something is: never written over without its copy.
    assert_eq!(tab.replace(&store, "mine", None), Err(Unkept::Changed));
    assert_eq!(tab.replace(&store, "mine", Some(fingerprint("other"))), Err(Unkept::Changed));
    assert_eq!(store.writes.get(), 0);
    // Behind with nothing stored any more: replaced as "nothing stored".
    let store = Fake::with("start");
    let mut tab = opened(&store);
    store.items.borrow_mut().clear();
    tab.heard(&store);
    tab.replace(&store, "mine", None).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("mine"));
}
