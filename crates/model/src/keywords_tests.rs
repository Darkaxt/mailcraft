// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Categories as the keywords of an IMAP server.

use proptest::prelude::*;

use crate::Message;
use crate::keywords::*;

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|w| w.to_string()).collect()
}

/// A message with the categories `here`, whose server last said `there`.
fn message(here: &[&str], there: &[&str]) -> Message {
    Message { categories: words(here), keywords: ServerKeywords { words: words(there), ..Default::default() }, ..Default::default() }
}

fn unlisted(_: &str) -> Option<String> {
    None
}

#[test]
fn only_the_difference_goes_up() {
    let m = message(&["Work", "Project Red"], &["work", "old", "$forwarded"]);
    assert_eq!(changes(&m, |_| true), (words(&["Project&20Red"]), words(&["old", "$forwarded"])));
    // Not a name the message came with, which isn't on the list.
    assert_eq!(changes(&m, |name| name == "Work").0, words(&[]));
    let m = Message { forwarded: true, ..message(&[], &[]) };
    assert_eq!(changes(&m, |_| false), (words(&["$Forwarded"]), words(&[])));
    assert_eq!(changes(&message(&["R&D"], &["R&D"]), |_| true), Default::default(), "however the server writes it");
}

#[test]
fn what_changed_there_comes_down_and_what_changed_here_stays() {
    // Here: Red added, Blue taken off. There: Green added, Old taken off.
    let mut m = message(&["Same", "Old", "Red"], &["same", "old", "blue"]);
    let seen = take_in(&mut m, &words(&["same", "blue", "green"]), false, |name| (name == "green").then(|| "Green".to_string()));
    assert!(seen);
    assert_eq!(m.categories, words(&["Same", "Red", "Green"]));
    assert_eq!(changes(&m, |_| true), (words(&["Red"]), words(&["blue"])));
    // The same again says nothing new, in any letter case.
    assert!(as_known(&m, &words(&["GREEN", "Same", "Blue"])));
    assert!(!take_in(&mut m, &words(&["SAME", "blue", "green"]), false, unlisted));
}

#[test]
fn categories_a_message_came_with_are_not_sent() {
    let mut m = message(&["Sale", "Work"], &[]);
    arrived(&mut m, &words(&["work", "red"]), unlisted);
    assert_eq!(m.categories, words(&["Sale", "Work", "red"]));
    assert_eq!(changes(&m, |_| true), Default::default());
    // However many it came with.
    let mut names: Vec<String> = (0..499).map(|n| format!("filler {n}")).collect();
    names.push("Red category".into());
    let mut m = Message { categories: names, ..Default::default() };
    arrived(&mut m, &[], unlisted);
    assert_eq!(changes(&m, |_| true), Default::default());
}

proptest! {
    /// Whatever a server lists, twice, the message settles: nothing is left to send.
    #[test]
    fn whatever_a_server_says_settles(a in prop::collection::vec("[ -~]{0,12}|&[0-9a-f]{2}|\\PC{0,6}", 0..80), b in prop::collection::vec("[ -~]{0,12}", 0..80)) {
        let mut m = Message::default();
        for list in [&a, &b, &a] {
            take_in(&mut m, &known(list), false, unlisted);
            prop_assert_eq!(changes(&m, |_| true), Default::default());
        }
    }
}
