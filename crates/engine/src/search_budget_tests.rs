// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A search works out what the reading pane shows of each body it reads, and that costs: a sender
//! can make a body cost a third of a second (seventh review, GHSA-xh67-66vf-wmp6). One search reads
//! no more than [`Session::search_work`] of HTML (and no longer than [`Session::search_time`]),
//! newest first, and says how many it left; what it read is kept for the next one. Counted in
//! bodies worked out, not in time, so that these never depend on the machine.
use mailcraft_model::shown::remembered;
use mailcraft_model::{Body, Id};
use mailcraft_time::{Date, DateTime};

use crate::*;

fn now() -> i64 {
    DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0)
}

/// Bytes of HTML in each body, and the looks each is read in (wide or narrow, light or dark).
const KB: usize = 32;
const LOOKS: u64 = 4;
const MESSAGES: usize = 24;

/// The sample mailbox, with `MESSAGES` more messages in the Inbox, each a body of its own of `KB`
/// KB of HTML in four looks, saying "invoice" (one a minute older than the last); newest first.
/// The Inbox's other messages are text alone, so that the search's counts are these messages'.
/// The bodies are these tests' alone: what a body shows is remembered for the whole process
/// (`remembered`), and one that another file's test made too would be found without being read
/// whenever that test ran first (`rules_budget_tests` made "budget-e", "budget-h" and "budget-i").
fn mailbox(tag: &str) -> (Session, Vec<Id>) {
    let mut s = Session::at(sample::mailbox(now(), 0), now(), 0);
    let inbox = s.view.folder;
    for m in s.mailbox.messages.values_mut() {
        std::sync::Arc::make_mut(m).body.html = None;
    }
    let template = s.mailbox.messages.values().find(|m| m.folder == inbox && !m.draft).map(|m| (**m).clone()).unwrap();
    let sheet = "<style>@media (max-width:600px){.c{color:#123}} @media (prefers-color-scheme: dark){.c{color:#eee}}</style>";
    let para = "<p class=c>Autumn offers on everything in store, this week only.</p>";
    let mut ids = Vec::new();
    for i in 0..MESSAGES {
        let mut m = template.clone();
        m.id = 0;
        m.subject = format!("Statement {i}");
        (m.date, m.received) = (now() - 60 * (i as i64 + 1), 0);
        m.body = Body {
            text: String::new(),
            html: Some(format!("{sheet}<p>Your invoice {tag} {i} (a search's)</p>{}", para.repeat(KB * 1024 / para.len()))),
        };
        (m.attachments, m.hidden_text, m.kept) = (Vec::new(), String::new(), None);
        ids.push(s.mailbox.add_message(m).unwrap());
    }
    s.search_time = std::time::Duration::from_secs(3600);
    (s, ids)
}

/// Each search's bodies worked out, rows found among `ids`, and messages said not searched.
fn search(s: &mut Session, q: &str, ids: &[Id]) -> (usize, usize, usize) {
    let before = remembered::worked();
    s.view.search = q.into();
    let rows = s.rows();
    let found = rows.iter().filter(|r| ids.contains(&r.id)).count();
    (remembered::worked() - before, found, s.unsearched)
}

#[test]
fn a_search_reads_no_more_than_its_budget_and_says_what_it_left() {
    let (mut s, ids) = mailbox("budget-a");
    // Room for five bodies' reading.
    let each = (KB * 1024) as u64 * LOOKS;
    s.search_work = 5 * each + each / 2;
    let (worked, found, unsearched) = search(&mut s, "invoice", &ids);
    assert!(worked <= 6, "{worked} bodies worked out");
    assert!(found >= 5, "{found}");
    // Every message not found is said to be not searched: none is taken for no match.
    assert_eq!(found + unsearched, MESSAGES, "{found} found, {unsearched} not searched");
    // The newest are those searched.
    let rows = s.rows();
    assert!(ids.iter().take(found).all(|id| rows.iter().any(|r| r.id == *id)));
    // Searched again (as the owner types on), what was read is free, and the search goes further.
    let (worked, more, unsearched) = search(&mut s, "invoic", &ids);
    assert!(worked <= 6, "{worked} bodies worked out again");
    assert!(more > found && more + unsearched == MESSAGES, "{more} found, {unsearched} not searched");
    // And at last finds every one, saying nothing was left.
    for q in ["invoi", "invo", "inv", "in"] {
        search(&mut s, q, &ids);
    }
    let (worked, all, unsearched) = search(&mut s, "invoice ", &ids);
    assert_eq!((worked, all, unsearched), (0, MESSAGES, 0));
}

#[test]
fn a_search_with_no_budget_reads_only_what_it_has_read_before() {
    let (mut s, ids) = mailbox("budget-b");
    s.search_work = 0;
    let (worked, found, unsearched) = search(&mut s, "invoice", &ids);
    assert_eq!((worked, found, unsearched), (0, 0, MESSAGES));
    // Out of time comes to the same.
    let (mut late, ids) = mailbox("budget-c");
    late.search_time = std::time::Duration::ZERO;
    let (worked, found, unsearched) = search(&mut late, "invoice", &ids);
    assert_eq!((worked, found, unsearched), (0, 0, MESSAGES));
    // A word the rest of a message has needs no body read.
    let (worked, found, unsearched) = search(&mut s, "statement", &ids);
    assert_eq!((worked, found, unsearched), (0, MESSAGES, 0));
    // What it read once, it reads again for nothing: given the time, then none.
    s.search_work = u64::MAX;
    assert_eq!(search(&mut s, "invoice", &ids), (MESSAGES, MESSAGES, 0));
    s.search_work = 0;
    assert_eq!(search(&mut s, "invoice ", &ids), (0, MESSAGES, 0));
}

/// A list built again while a search is open (mail came in) is searched within the budget too.
#[test]
fn a_list_built_again_during_a_search_keeps_to_the_budget() {
    let (mut s, ids) = mailbox("budget-d");
    let each = (KB * 1024) as u64 * LOOKS;
    s.search_work = 2 * each;
    search(&mut s, "invoice", &ids);
    let builds = s.list_builds();
    s.run("mail.flag", &serde_json::json!({"id": ids[MESSAGES - 1]})).unwrap();
    let before = remembered::worked();
    let _ = s.rows();
    assert!(remembered::worked() - before <= 2);
    assert!(s.list_builds() > builds, "built again");
    assert!(s.unsearched > 0);
}
