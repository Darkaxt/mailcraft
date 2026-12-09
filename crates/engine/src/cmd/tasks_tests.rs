// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Each account's tasks apart, and a new task in the place chosen (#632).

use mailcraft_model::remote_tasks::{RemoteTask, RemoteTaskList, TaskOpKind, TasksDownload};
use mailcraft_model::{AccountChoice, Id, Task};
use serde_json::{Value, json};

use super::tasks::{new_task_place, shown_account};
use super::tasks_remote::{merge_tasks, task_upload};
use crate::agent::{Access, Class, Verdict, check, classify, describe};
use crate::{Session, TaskFilter};

const NOW: i64 = 1_790_000_000;

fn add(s: &mut Session, email: &str) -> Id {
    s.run("account.add", &json!({"email": email, "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"})).unwrap()["id"].as_u64().unwrap()
}

/// The sample with two Microsoft accounts.
fn session() -> (Session, Id, Id) {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let (work, home) = (add(&mut s, "work@example.org"), add(&mut s, "home@example.org"));
    (s, work, home)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn titled<'a>(s: &'a Session, title: &str) -> &'a Task {
    s.mailbox.tasks.values().find(|t| t.title == title).unwrap_or_else(|| panic!("no task {title}"))
}

/// The titles of what `account`'s server is to make.
fn going_to(s: &Session, account: Id) -> Vec<String> {
    let ops = task_upload(&s.mailbox, account).unwrap().ops;
    ops.into_iter().filter(|op| op.kind == TaskOpKind::Create).filter_map(|op| op.patch.title).collect()
}

fn from_server(s: &mut Session, account: Id, email: &str, id: &str, title: &str) {
    let task = RemoteTask { id: id.into(), list: "L1".into(), title: title.into(), ..Default::default() };
    let lists = vec![RemoteTaskList { id: "L1".into(), complete: true, shared: false }];
    let download = TasksDownload { account, email: email.into(), complete: true, lists, tasks: vec![task] };
    merge_tasks(&mut s.mailbox, &download).unwrap();
}

#[test]
fn the_list_shows_one_accounts_tasks_or_those_on_this_computer_or_all() {
    let (mut s, work, home) = session();
    from_server(&mut s, work, "work@example.org", "w1", "Work task");
    from_server(&mut s, home, "home@example.org", "h1", "Home task");
    let listed = |s: &Session| -> Vec<String> {
        super::tasks::sorted(s, TaskFilter::All).into_iter().filter_map(|id| s.mailbox.task(id)).map(|t| t.title.clone()).collect()
    };
    let everything = listed(&s).len();
    run(&mut s, "view.taskAccount", json!({"value": work}));
    assert_eq!(listed(&s), ["Work task"]);
    run(&mut s, "view.taskAccount", json!({"value": "here"}));
    assert_eq!(listed(&s).len(), everything - 2);
    assert!(!listed(&s).contains(&"Home task".to_string()));
    run(&mut s, "view.taskAccount", json!({"value": "all"}));
    assert_eq!(listed(&s).len(), everything);
    // A command can ask for any of them, whatever the list shows, and says which it answers for.
    let answer = run(&mut s, "tasks.list", json!({"filter": "all", "account": home}));
    assert_eq!((&answer["account"], answer["tasks"].as_array().unwrap().len()), (&json!(home), 1));
    assert_eq!((&answer["tasks"][0]["account"], &answer["tasks"][0]["keptAt"]), (&json!(home), &json!("home@example.org")));
}

#[test]
fn the_choice_refuses_what_it_cant_show_and_lets_go_of_what_it_no_longer_lists() {
    let (mut s, work, _) = session();
    from_server(&mut s, work, "work@example.org", "w1", "Work task");
    for junk in [json!({}), json!({"value": null}), json!({"value": "somebody"}), json!({"value": 12_345}), json!({"value": null})] {
        assert!(s.run("view.taskAccount", &junk).is_err(), "{junk}");
    }
    let imap = run(&mut s, "account.add", json!({"email": "bo@example.org", "incoming": {"host": "imap.example.org"}}))["id"].as_u64().unwrap();
    assert!(s.run("view.taskAccount", &json!({"value": imap})).is_err());
    let id = titled(&s, "Work task").id;
    run(&mut s, "tasks.select", json!({"id": id}));
    run(&mut s, "view.taskAccount", json!({"value": work}));
    assert_eq!(s.sel.task, Some(id));
    run(&mut s, "view.taskAccount", json!({"value": "here"}));
    assert_eq!(s.sel.task, None);
    // 0 is this computer here too, as in `tasks.new`.
    run(&mut s, "view.taskAccount", json!({"value": work}));
    run(&mut s, "view.taskAccount", json!({"value": 0}));
    assert_eq!(shown_account(&s), AccountChoice::Here);
}

#[test]
fn a_new_task_goes_to_the_account_chosen_and_no_other() {
    let (mut s, work, home) = session();
    run(&mut s, "tasks.sendLocal", json!({"account": null}));
    let made = run(&mut s, "tasks.new", json!({"title": "For home", "account": home}));
    assert_eq!((&made["account"], &made["keptAt"]), (&json!(home), &json!("home@example.org")));
    assert_eq!(going_to(&s, home), ["For home"]);
    assert!(going_to(&s, work).is_empty());
    for junk in [json!("home"), json!(-1), json!(1.5), json!(12_345)] {
        assert!(s.run("tasks.new", &json!({"title": "x", "account": junk})).is_err(), "{junk}");
    }
    let imap = run(&mut s, "account.add", json!({"email": "bo@example.org", "incoming": {"host": "imap.example.org"}}))["id"].as_u64().unwrap();
    assert!(s.run("tasks.new", &json!({"title": "x", "account": imap})).is_err());
}

#[test]
fn a_new_task_goes_where_the_list_is_else_where_the_last_one_went() {
    let (mut s, work, home) = session();
    // Nobody has said anything: it stays here, and is offered like any other.
    assert_eq!(new_task_place(&s), None);
    run(&mut s, "tasks.new", json!({"title": "Unplaced"}));
    assert!(!titled(&s, "Unplaced").kept_here);
    assert_eq!(s.mailbox.task_place, None);
    // The list on an account.
    run(&mut s, "view.taskAccount", json!({"value": work}));
    assert_eq!(run(&mut s, "tasks.new", json!({"title": "One"}))["account"], json!(work));
    // All accounts: where the last one went.
    run(&mut s, "view.taskAccount", json!({"value": "all"}));
    assert_eq!(run(&mut s, "tasks.new", json!({"title": "Two"}))["account"], json!(work));
    assert_eq!(run(&mut s, "tasks.new", json!({"title": "Three", "account": home}))["account"], json!(home));
    assert_eq!(run(&mut s, "tasks.new", json!({"title": "Four"}))["account"], json!(home));
    // And the list on this computer.
    run(&mut s, "view.taskAccount", json!({"value": "here"}));
    assert_eq!(new_task_place(&s), Some(0));
    assert_eq!(run(&mut s, "tasks.new", json!({"title": "Five"}))["keptAt"], "this computer");
    assert!(titled(&s, "Five").kept_here);
}

#[test]
fn private_task_placement_needs_no_extra_account_prompt() {
    let (mut s, work, home) = session();
    run(&mut s, "tasks.sendLocal", json!({"account": null}));
    let ask = Access::Safe;
    let new_in = |account: Value| json!({"title": "From an agent", "account": account});
    assert_eq!(classify(&s, "tasks.new", &new_in(json!(home))), ask);
    assert_eq!(classify(&s, "tasks.new", &new_in(json!(0))), Access::Safe);
    assert_eq!(classify(&s, "tasks.new", &json!({"title": "From an agent"})), Access::Safe);
    // The window's question, for one that has no title yet, puts nothing anywhere.
    assert_eq!(classify(&s, "tasks.new", &json!({"account": home})), Access::Safe);
    // The list says nothing for the owner: anybody can move it.
    run(&mut s, "view.taskAccount", json!({"value": work}));
    assert_eq!(classify(&s, "tasks.new", &json!({"title": "From an agent"})), ask);
    assert_eq!(classify(&s, "tasks.new", &new_in(json!(work))), ask);
    // The account the owner sent their local tasks to does: only they answer that.
    run(&mut s, "tasks.sendLocal", json!({"account": work}));
    assert_eq!(classify(&s, "tasks.new", &json!({"title": "From an agent"})), Access::Safe);
    assert_eq!(classify(&s, "tasks.new", &new_in(json!(work))), Access::Safe);
    assert_eq!(classify(&s, "tasks.new", &new_in(json!(home))), ask);
    // Add to Tasks on a message of the other account.
    let message = s.mailbox.messages.keys().copied().next().unwrap();
    s.mailbox.message_mut(message).unwrap().account = home;
    assert_eq!(classify(&s, "tasks.fromMessage", &json!({"id": message})), ask);
    assert!(describe(&s, "tasks.fromMessage", &json!({"id": message})).contains("home@example.org"));
}

#[test]
fn private_task_placement_still_validates_named_messages() {
    let (mut s, work, home) = session();
    run(&mut s, "tasks.sendLocal", json!({"account": work}));
    let ask = Access::Safe;
    let mut ids = s.mailbox.messages.keys().copied();
    let (message, other) = (ids.next().unwrap(), ids.next().unwrap());
    s.mailbox.message_mut(message).unwrap().account = home;
    s.mailbox.message_mut(other).unwrap().account = work;
    s.sel.messages.clear();
    assert_eq!(classify(&s, "tasks.fromMessage", &json!({"id": message})), ask);
    assert_eq!(classify(&s, "tasks.fromMessage", &json!({"ids": [message]})), ask);
    // The message the owner is on says nothing for the one named.
    s.sel.messages = vec![other];
    assert_eq!(classify(&s, "tasks.fromMessage", &json!({"ids": [message]})), ask);
    assert_eq!(classify(&s, "tasks.fromMessage", &json!({})), Access::Safe);
    assert!(describe(&s, "tasks.fromMessage", &json!({"ids": [message]})).contains("home@example.org"));
    // Named wrongly, nothing can be said of where it goes: it isn't taken for the selection, and
    // the owner isn't asked about it.
    for wrong in [
        json!({"ids": [message, other]}),
        json!({"ids": []}),
        json!({"id": null}),
        json!({"id": message.to_string()}),
        json!({"id": other, "ids": [message]}),
    ] {
        assert_eq!(classify(&s, "tasks.fromMessage", &wrong), ask, "{wrong}");
        assert!(matches!(check(&s, "tasks.fromMessage", &wrong, &[Class::Send]), Verdict::Refuse(_)), "{wrong}");
        assert!(s.run("tasks.fromMessage", &wrong).is_err(), "{wrong}");
    }
}

#[test]
fn private_task_placement_undo_and_redo_need_no_extra_prompt() {
    let (mut s, work, home) = session();
    let ask = Access::Safe;
    // The owner's answer, which they took back: only they give it.
    run(&mut s, "tasks.sendLocal", json!({"account": work}));
    assert!(s.undo());
    assert_eq!(classify(&s, "edit.redo", &json!({})), ask);
    assert!(describe(&s, "edit.redo", &json!({})).contains("To Do"));
    assert!(s.redo());
    assert_eq!(classify(&s, "edit.undo", &json!({})), ask);
    // A task in another account than that one, which they took back.
    run(&mut s, "tasks.new", json!({"title": "Mine", "account": home}));
    assert!(s.undo());
    assert_eq!(classify(&s, "edit.redo", &json!({})), ask);
    // The account they sent their tasks to is free, as for a new task.
    run(&mut s, "tasks.new", json!({"title": "Also mine", "account": work}));
    assert!(s.undo());
    assert_eq!(classify(&s, "edit.redo", &json!({})), Access::Safe);
}

#[test]
fn private_task_placement_remains_prompt_free_when_the_list_changes() {
    let (mut s, _, home) = session();
    let ask = Access::Safe;
    assert_eq!(classify(&s, "view.taskAccount", &json!({"value": home})), Access::Safe);
    run(&mut s, "view.taskAccount", json!({"value": home}));
    assert_eq!(classify(&s, "tasks.new", &json!({"title": "From an agent"})), ask);
    // Nor by a task that exists, which moves the list to it.
    let message = s.mailbox.messages.keys().copied().next().unwrap();
    s.mailbox.message_mut(message).unwrap().account = home;
    run(&mut s, "tasks.fromMessage", json!({"id": message}));
    run(&mut s, "view.taskAccount", json!({"value": "here"}));
    assert_eq!(classify(&s, "tasks.fromMessage", &json!({"id": message})), Access::Safe);
    run(&mut s, "tasks.fromMessage", json!({"id": message}));
    assert_eq!(s.view.task_account, AccountChoice::Account(home));
    assert_eq!(classify(&s, "tasks.new", &json!({"title": "From an agent"})), ask);
}

/// Every `key` in `value`, at any depth, taken out: what a build that doesn't know it writes.
fn without(value: &mut Value, key: &str) {
    match value {
        Value::Object(map) => {
            map.remove(key);
            map.values_mut().for_each(|v| without(v, key));
        }
        Value::Array(items) => items.iter_mut().for_each(|v| without(v, key)),
        _ => {}
    }
}
