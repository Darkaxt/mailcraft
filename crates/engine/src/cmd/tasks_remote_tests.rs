// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! To-dos kept in step with Microsoft To Do (#248): downloads merged, changes worked out, and
//! what the server made of them taken in. The server's side is written out by hand, as
//! `mailcraft-net` brings it.

use mailcraft_model::remote_tasks::{RemoteTask, RemoteTaskList, TasksDownload};
use mailcraft_model::{Id, Importance, Task};
use mailcraft_time::Date;
use serde_json::{Value, json};

use super::tasks_remote::{merge_tasks, task_upload};
use crate::Session;

const NOW: i64 = 1_790_000_000;

fn session() -> (Session, Id) {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let added = s.run("account.add", &json!({"email": "ada@example.org", "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"})).unwrap();
    (s, added["id"].as_u64().unwrap())
}

fn remote(id: &str, title: &str) -> RemoteTask {
    RemoteTask { id: id.into(), list: "L1".into(), change_key: format!("ck-{id}"), title: title.into(), ..Default::default() }
}

fn download(account: Id, tasks: Vec<RemoteTask>) -> TasksDownload {
    TasksDownload {
        account,
        email: "ada@example.org".into(),
        complete: true,
        lists: vec![RemoteTaskList { id: "L1".into(), complete: true, shared: false }],
        tasks,
    }
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn titled(s: &Session, title: &str) -> Task {
    s.mailbox.tasks.values().find(|t| t.title == title).map(|t| (**t).clone()).unwrap_or_else(|| panic!("no task {title}"))
}

#[test]
fn a_download_adds_updates_and_removes() {
    let (mut s, a) = session();
    let before = s.mailbox.tasks.len();
    let mut first = remote("t1", "Call Bo");
    first.due = Date::new(2026, 11, 1);
    first.importance = Importance::High;
    let merged = merge_tasks(&mut s.mailbox, &download(a, vec![first.clone(), remote("t2", "Send report")])).unwrap();
    assert_eq!((merged.added, merged.updated, merged.removed), (2, 0, 0));
    assert_eq!(s.mailbox.tasks.len(), before + 2);
    let t = titled(&s, "Call Bo");
    assert_eq!((t.origin.account, t.origin.id.as_str(), t.list.as_str(), t.importance), (a, "t1", "L1", Importance::High));
    assert_eq!(t.synced, Some(t.fields()));
    // Again: nothing changes.
    let again = merge_tasks(&mut s.mailbox, &download(a, vec![first, remote("t2", "Send report")])).unwrap();
    assert_eq!((again.added, again.updated, again.removed, again.unchanged), (0, 0, 0, 2));
    // t2 is gone from the server.
    let gone = merge_tasks(&mut s.mailbox, &download(a, vec![remote("t1", "Call Bo")])).unwrap();
    assert_eq!(gone.removed, 1);
    assert!(s.mailbox.tasks.values().all(|t| t.title != "Send report"));
    // Tasks that were made here are left alone.
    assert_eq!(s.mailbox.tasks.len(), before + 1);
    // What the server removed was not sent a deletion.
    assert!(s.mailbox.task_gone.is_empty());
}

#[test]
fn nothing_is_removed_for_a_download_that_is_not_whole() {
    let (mut s, a) = session();
    merge_tasks(&mut s.mailbox, &download(a, vec![remote("t1", "One"), remote("t2", "Two")])).unwrap();
    let mut partial = download(a, vec![remote("t1", "One")]);
    partial.complete = false;
    assert_eq!(merge_tasks(&mut s.mailbox, &partial).unwrap().removed, 0);
    let mut list = download(a, vec![remote("t1", "One")]);
    list.lists[0].complete = false;
    assert_eq!(merge_tasks(&mut s.mailbox, &list).unwrap().removed, 0);
    // A list that is gone takes its tasks with it.
    let mut none = download(a, Vec::new());
    none.lists.clear();
    assert_eq!(merge_tasks(&mut s.mailbox, &none).unwrap().removed, 2);
}

#[test]
fn a_field_changed_here_stays_and_the_rest_is_the_servers() {
    let (mut s, a) = session();
    merge_tasks(&mut s.mailbox, &download(a, vec![remote("t1", "Call Bo")])).unwrap();
    let id = titled(&s, "Call Bo").id;
    run(&mut s, "tasks.edit", json!({"id": id, "title": "Call Bo today"}));
    // The server changed the importance and the title meanwhile.
    let mut there = remote("t1", "Call Bo (server)");
    there.importance = Importance::High;
    let merged = merge_tasks(&mut s.mailbox, &download(a, vec![there])).unwrap();
    assert_eq!(merged.updated, 1);
    let t = s.mailbox.task(id).unwrap();
    assert_eq!((t.title.as_str(), t.importance), ("Call Bo today", Importance::High));
    // Only the title is left to tell the server.
    let patch = t.patch().unwrap();
    assert_eq!(patch.title.as_deref(), Some("Call Bo today"));
    assert_eq!((patch.importance, patch.due, patch.notes), (None, None, None));
}

#[test]
fn a_day_read_a_day_early_is_put_right_by_the_next_download_and_nothing_goes_up() {
    // Before #809 a to-do due on 10 November east of UTC came down as due on the 9th; the next
    // download, read right, brings the 10th, and nothing of it is told back to the server.
    let (mut s, a) = session();
    let mut early = remote("t1", "Call Bo");
    (early.start, early.due) = (Date::new(2026, 11, 9), Date::new(2026, 11, 9));
    merge_tasks(&mut s.mailbox, &download(a, vec![early])).unwrap();
    let mut right = remote("t1", "Call Bo");
    (right.start, right.due) = (Date::new(2026, 11, 10), Date::new(2026, 11, 10));
    assert_eq!(merge_tasks(&mut s.mailbox, &download(a, vec![right])).unwrap().updated, 1);
    let t = titled(&s, "Call Bo");
    assert_eq!((t.start, t.due), (Date::new(2026, 11, 10), Date::new(2026, 11, 10)));
    assert_eq!(t.patch(), None);
    assert!(task_upload(&s.mailbox, a).unwrap().ops.is_empty());
    // A due date changed here meanwhile stays, and is the one thing told.
    run(&mut s, "tasks.edit", json!({"id": t.id, "due": "2026-11-12"}));
    let mut again = remote("t1", "Call Bo");
    (again.start, again.due) = (Date::new(2026, 11, 10), Date::new(2026, 11, 10));
    merge_tasks(&mut s.mailbox, &download(a, vec![again])).unwrap();
    let t = titled(&s, "Call Bo");
    assert_eq!((t.start, t.due), (Date::new(2026, 11, 10), Date::new(2026, 11, 12)));
    let patch = t.patch().unwrap();
    assert_eq!((patch.due, patch.start), (Some(Date::new(2026, 11, 12)), None));
}

#[test]
fn explicit_private_task_placement_needs_no_consent() {
    // Manual placement does not opt the host into synchronization or grant OAuth.
    use crate::agent::{Access, Verdict, access, check};
    assert_eq!(access("tasks.sendLocal"), Some(Access::Safe));
    let (s, a) = session();
    assert_eq!(check(&s, "tasks.sendLocal", &json!({"account": a}), &[]), Verdict::Run);
}
