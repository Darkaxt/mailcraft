// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The To-Do List: the tasks and the flagged messages in one list (#2369).

use mailcraft_model::sync::ServerMessage;
use mailcraft_model::{FlagStatus, FolderKind, Id};
use serde_json::{Value, json};

use super::todo::{self, Item};
use crate::{Session, TaskFilter};

const NOW: i64 = 1_790_000_000;

fn session() -> Session {
    Session::at(crate::sample::mailbox(NOW, 0), NOW, 0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// The sample's flagged messages.
fn flagged(s: &Session) -> Vec<Id> {
    let mut ids: Vec<Id> = s.mailbox.messages.values().filter(|m| m.flag == FlagStatus::Flagged).map(|m| m.id).collect();
    ids.sort_unstable();
    ids
}

/// The flagged messages among the rows Tasks shows for `filter`, in their order.
fn listed_messages(s: &Session, filter: TaskFilter) -> Vec<Id> {
    todo::sorted(s, filter)
        .into_iter()
        .filter_map(|r| match r {
            Item::Message(id) => Some(id),
            Item::Task(_) => None,
        })
        .collect()
}

#[test]
fn flagged_messages_are_listed_with_the_tasks() {
    let s = session();
    let ids = flagged(&s);
    assert_eq!(ids.len(), 2, "the sample has two flagged messages");
    let rows = todo::sorted(&s, TaskFilter::Active);
    let tasks: Vec<Id> = rows.iter().filter_map(|r| if let Item::Task(id) = r { Some(*id) } else { None }).collect();
    assert_eq!(tasks, super::tasks::sorted(&s, TaskFilter::Active), "the tasks, in their own order");
    let mut mail = listed_messages(&s, TaskFilter::Active);
    mail.sort_unstable();
    assert_eq!(mail, ids);
    let f = todo::flagged(&s, mailcraft_model::AccountChoice::All);
    let one = f.iter().find(|f| f.id == ids[0]).unwrap();
    assert!(!one.complete && one.due.is_none());
    assert_eq!(s.mailbox.folder(one.folder).unwrap().kind, FolderKind::Inbox);
}

#[test]
fn mark_complete_and_clear_flag_go_through_the_flag_commands() {
    let mut s = session();
    let ids = flagged(&s);
    let (a, b) = (ids[0], ids[1]);
    run(&mut s, "mail.complete", json!({"ids": [a]}));
    assert_eq!(listed_messages(&s, TaskFilter::Active), [b]);
    assert_eq!(listed_messages(&s, TaskFilter::Completed), [a]);
    // Flagged again, it is open again.
    run(&mut s, "mail.flag", json!({"ids": [a]}));
    assert!(listed_messages(&s, TaskFilter::Active).contains(&a));
    run(&mut s, "mail.clearFlag", json!({"ids": [a]}));
    assert_eq!(listed_messages(&s, TaskFilter::All), [b]);
    // And it is undone as a flag change is.
    run(&mut s, "edit.undo", json!({}));
    assert!(listed_messages(&s, TaskFilter::All).contains(&a));
}
