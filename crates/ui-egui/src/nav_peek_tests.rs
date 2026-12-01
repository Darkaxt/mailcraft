// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The hidden folder pane opening over the list while the pointer rests on its strip.

use super::*;

#[test]
fn passing_over_the_strip_does_not_open_it() {
    assert!(!peek_opens(false, false, true, Some(10.0), 10.1));
    assert!(!peek_opens(false, false, true, None, 10.0));
}

#[test]
fn resting_on_its_empty_space_opens_it() {
    assert!(peek_opens(false, false, true, Some(10.0), 10.0 + PEEK_DELAY));
}

#[test]
fn its_buttons_do_not_open_it() {
    assert!(!peek_opens(false, false, false, Some(10.0), 20.0));
}

#[test]
fn it_stays_open_while_the_pointer_is_on_it_and_closes_once_it_leaves() {
    assert!(peek_opens(true, true, false, None, 20.0));
    assert!(!peek_opens(true, false, true, Some(10.0), 20.0));
}
