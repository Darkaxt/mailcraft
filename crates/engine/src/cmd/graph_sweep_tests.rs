// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #276: the counts kept with each folder's delta link, and when a Graph run is a full sweep.

use mailcraft_model::FolderKind;
use mailcraft_model::sync::{GraphFolder, GraphMailResult};
use serde_json::json;

use super::*;

const ACCOUNT_EMAIL: &str = "owner@example.org";
const T: i64 = 1_790_000_000;

/// A session with one Microsoft account whose folders were listed once, with the clock at `T`.
fn session() -> (Session, Id) {
    let mut s = Session::empty();
    s.clock.now = Some(T);
    let added = s.run("account.add", &json!({"email": ACCOUNT_EMAIL, "kind": "microsoft"})).unwrap();
    let account = added["id"].as_u64().unwrap();
    let folder = |id: &str, name: &str, kind| GraphFolder { id: id.into(), name: name.into(), kind, ..Default::default() };
    let folders = vec![folder("in", "Inbox", FolderKind::Inbox), folder("pr", "Projects", FolderKind::Custom)];
    take(&mut s, account, GraphMailResult { listing: Some(FolderListing { folders, complete: true }), partial: true, ..Default::default() });
    (s, account)
}

fn take(s: &mut Session, account: Id, mut result: GraphMailResult) -> Value {
    result.account = account;
    result.email = ACCOUNT_EMAIL.into();
    apply_graph_mail(s, result).unwrap()
}

/// The last piece of a run that read every folder to its end, `skipped` of them passed over.
fn ended(skipped: u32) -> GraphMailResult {
    let mut last = GraphMailResult { whole: true, ..Default::default() };
    last.timings.skipped = skipped;
    last
}

fn full(s: &Session, account: Id) -> bool {
    graph_mail_request(s, account).unwrap().full
}

#[test]
fn the_first_run_after_opening_is_a_full_sweep_then_one_an_hour() {
    let (mut s, account) = session();
    assert!(full(&s, account), "nothing read whole since the mailbox was opened");
    take(&mut s, account, ended(0));
    assert!(!full(&s, account));
    s.clock.now = Some(T + FULL_SWEEP_EVERY - 1);
    assert!(!full(&s, account));
    s.clock.now = Some(T + FULL_SWEEP_EVERY);
    assert!(full(&s, account), "an hour on");
    // Opening a mailbox starts over.
    take(&mut s, account, ended(0));
    assert!(!full(&s, account));
    let mailbox = s.mailbox.clone();
    s.replace_mailbox(mailbox, None);
    assert!(full(&s, account));
}

#[test]
fn a_run_that_passed_folders_over_or_wasnt_whole_is_not_a_sweep() {
    let (mut s, account) = session();
    take(&mut s, account, ended(1));
    assert!(full(&s, account));
    take(&mut s, account, GraphMailResult { stopped: true, ..Default::default() });
    assert!(full(&s, account));
    // Nor is the Inbox pass, nor a piece of a run under way.
    take(&mut s, account, GraphMailResult { inbox_pass: true, partial: true, ..ended(0) });
    assert!(full(&s, account));
}
