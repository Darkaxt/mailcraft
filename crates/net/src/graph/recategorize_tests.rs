// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A renamed category given to the mail and the events that only the server has (#851), through
//! the strict Graph stand-in. Nothing leaves this machine and everything is invented.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use mailcraft_model::remote::{CategoryRename, CategoryRenamed};
use mailcraft_model::sync::GraphMailRequest;

use super::mail::whole_run;
use super::pace::{Gate, Retry};
use super::recategorize::renamed_list;
use super::standin::{StandIn, TOKEN};

const QUICK: Retry = Retry { tries: 4, first_wait: Duration::from_millis(5), longest_wait: Duration::from_secs(60) };
const NOW: i64 = 1_790_000_000;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|n| n.to_string()).collect()
}

fn rename(from: &str, to: &str) -> CategoryRename {
    CategoryRename { from: from.into(), to: to.into(), calendars: Vec::new() }
}

/// A message in `folder` (a well-known name) that carries `categories`: its id.
fn message(server: &StandIn, folder: &str, subject: &str, categories: &[&str]) -> String {
    let mut state = server.state();
    let folder = state.well_known(folder);
    let id = state.mailbox.add(&folder, subject, NOW);
    state.mailbox.messages.get_mut(&id).unwrap().categories = names(categories);
    id
}

fn categories_of(server: &StandIn, id: &str) -> Vec<String> {
    server.state().mailbox.messages.get(id).unwrap().categories.clone()
}

/// A whole mail run that carries `rename`: what the server made of it.
fn mail_run(server: &StandIn, rename: Option<CategoryRename>) -> Option<CategoryRenamed> {
    let request = GraphMailRequest { account: 3, email: "owner@example.org".into(), rename, ..Default::default() };
    let pieces = whole_run(&server.url(), TOKEN, &request, Arc::new(Gate::new()), QUICK, &AtomicBool::new(false));
    pieces.into_iter().filter_map(|piece| piece.renamed).next_back()
}

#[test]
fn the_new_name_stands_where_the_old_one_stood_and_only_once() {
    assert_eq!(renamed_list(&names(&["Red", "Holiday", "Blue"]), "Holiday", "Holiday 2026"), names(&["Red", "Holiday 2026", "Blue"]));
    assert_eq!(renamed_list(&names(&["holiday 2026", "HOLIDAY"]), "Holiday", "Holiday 2026"), names(&["Holiday 2026"]));
    assert_eq!(renamed_list(&names(&["Red"]), "Holiday", "Holiday 2026"), names(&["Red"]));
}

#[test]
fn mail_in_every_folder_takes_the_new_name_and_other_mail_is_left_alone() {
    let server = StandIn::start().unwrap();
    let old = message(&server, "inbox", "Flights", &["Red", "Holiday"]);
    let deleted = message(&server, "deleteditems", "Old hotel", &["Holiday"]);
    let junk = message(&server, "junkemail", "Cheap trips", &["Holiday", "Holiday 2026"]);
    let other = message(&server, "inbox", "Invoice", &["Holidays", "Red"]);
    let came = mail_run(&server, Some(rename("Holiday", "Holiday 2026"))).unwrap();
    assert!(came.done && !came.denied && !came.refused, "{came:?}");
    assert_eq!((came.changed, came.skipped), (3, 0));
    assert_eq!(categories_of(&server, &old), names(&["Red", "Holiday 2026"]));
    assert_eq!(categories_of(&server, &deleted), names(&["Holiday 2026"]));
    assert_eq!(categories_of(&server, &junk), names(&["Holiday 2026"]));
    assert_eq!(categories_of(&server, &other), names(&["Holidays", "Red"]), "a name that only begins the same is another category");
    // Nothing carries the old name any more: a second run changes nothing and is done.
    let again = mail_run(&server, Some(rename("Holiday", "Holiday 2026"))).unwrap();
    assert!(again.done && again.changed == 0, "{again:?}");
}

#[test]
fn a_refused_sign_in_leaves_the_rename_for_a_later_run() {
    let server = StandIn::start().unwrap();
    let kept = message(&server, "inbox", "Flights", &["Holiday"]);
    let graph =
        super::Graph::for_mail(&server.url(), "not-the-token-0123456789", Arc::new(Gate::new()), super::pace::Priority::Owner, QUICK).unwrap();
    let items = super::recategorize::Items { lists: vec![graph.mail_path("/messages")], item: graph.batch_path("/messages/") };
    let came = super::recategorize::rename(&graph, &items, &rename("Holiday", "Holiday 2026"), None, &mut |_, _| {});
    assert!(came.token_refused && !came.renamed.done && !came.renamed.denied && !came.renamed.refused);
    assert_eq!(categories_of(&server, &kept), names(&["Holiday"]));
    // A mail run says so, as for any other part of it that the sign-in stops.
    let mut last = mailcraft_model::sync::GraphMailResult::default();
    let request =
        GraphMailRequest { account: 3, email: "owner@example.org".into(), rename: Some(rename("Holiday", "Holiday 2026")), ..Default::default() };
    super::mail::renamed_into(&graph, &request, &AtomicBool::new(false), &mut last, &mut |_| {});
    assert!(last.errors.iter().any(|e| e.contains("Couldn't rename the category on Microsoft's server")), "{:?}", last.errors);
}

// ---- what the server refuses or puts off, against a scripted server ----

#[test]
fn an_item_with_many_categories_keeps_them_all_and_one_too_long_to_write_back_is_left_and_said() {
    let server = StandIn::start().unwrap();
    // Thirty names, the old one among them: each is there afterwards, the old one renamed.
    let mut many: Vec<String> = (0..29).map(|n| format!("C{n}")).collect();
    many.insert(27, "Holiday".into());
    let id = message(&server, "inbox", "Many", &many.iter().map(String::as_str).collect::<Vec<_>>());
    // More than is written back (the stand-in keeps a hundred at most): left whole, and counted.
    let mut long: Vec<String> = (0..100).map(|n| format!("L{n}")).collect();
    long[99] = "Holiday".into();
    let kept = message(&server, "inbox", "Long", &long.iter().map(String::as_str).collect::<Vec<_>>());
    server.state().mailbox.messages.get_mut(&kept).unwrap().categories.push("One more".into());
    let came = mail_run(&server, Some(rename("Holiday", "Holiday 2026"))).unwrap();
    many[27] = "Holiday 2026".into();
    assert_eq!(categories_of(&server, &id), many);
    assert_eq!(categories_of(&server, &kept).len(), 101, "a cut copy was written");
    assert!(categories_of(&server, &kept).iter().any(|c| c == "Holiday"));
    assert_eq!((came.done, came.changed, came.skipped, came.passed), (true, 1, 0, 1), "{came:?}");
    // One whose list holds what isn't a plain name is left as it is too: no change is sent.
    let server = StandIn::start().unwrap();
    let odd = message(&server, "inbox", "Odd", &["Holiday", "Bell\u{7}"]);
    let wide = message(&server, "inbox", "Wide", &["Holiday", &"w".repeat(256)]);
    let came = mail_run(&server, Some(rename("Holiday", "Holiday 2026"))).unwrap();
    assert_eq!((came.done, came.changed, came.skipped, came.passed), (true, 0, 0, 2), "{came:?}");
    assert_eq!(categories_of(&server, &odd), names(&["Holiday", "Bell\u{7}"]));
    assert_eq!(categories_of(&server, &wide).len(), 2);
}

// ---- a category changed on the server while the rename is under way ----
