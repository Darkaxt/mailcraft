// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Microsoft To Do through Graph (#248), against a small stand-in on loopback that keeps lists of
//! tasks and answers as the documented service does. Nothing here leaves this machine.

use std::sync::{Arc, Mutex};

use mailcraft_model::remote_tasks::{TaskOp, TaskOpKind, TaskResult, TasksUpload};
use mailcraft_model::{Importance, TaskPatch};
use mailcraft_time::{Date, Zone};
use serde_json::{Value, json};

use super::tasks::{push_tasks_at, tasks_at};
use crate::fake::{FakeHttp, json_answer};

const TOKEN: &str = "graph.acc-ess_tok.en-0123456789";

#[derive(Default)]
struct Todo {
    /// Lists: id, well-known name, tasks.
    lists: Vec<(String, String, Vec<Value>)>,
    /// Answer every write with this status instead of doing it.
    write_status: Option<u16>,
    /// Answer every request with this status.
    all_status: Option<u16>,
    next: u32,
}

fn raw(status: &str) -> Vec<u8> {
    format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes()
}

/// A server of lists and tasks. `Arc<Mutex<Todo>>` is what a test sets up and looks at.
fn serve(todo: &Arc<Mutex<Todo>>) -> FakeHttp {
    let todo = todo.clone();
    FakeHttp::start(move |_, request| {
        let mut todo = todo.lock().unwrap();
        let (head, body) = request.split_once("\r\n\r\n").unwrap_or((request, ""));
        let line = head.lines().next().unwrap_or("");
        let mut parts = line.split(' ');
        let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        if let Some(status) = todo.all_status {
            return raw(&format!("{status} Other"));
        }
        let path = target.split('?').next().unwrap_or("");
        let pieces: Vec<&str> = path.split('/').collect();
        // ["", "v1.0", "me", "todo", "lists", {list}, "tasks", {task}]
        if pieces.get(1..5) != Some(&["v1.0", "me", "todo", "lists"]) {
            return raw("404 Not Found");
        }
        let json = serde_json::from_str::<Value>(body).unwrap_or(Value::Null);
        match (method, pieces.get(5), pieces.get(6), pieces.get(7)) {
            ("GET", None, ..) => {
                let value: Vec<Value> = todo
                    .lists
                    .iter()
                    .map(|(id, well, _)| json!({"id": id, "wellknownListName": well, "displayName": "x", "isShared": *id == "L2"}))
                    .collect();
                json_answer("200 OK", &json!({"value": value}).to_string())
            }
            ("GET", Some(list), Some(&"tasks"), None) => match todo.lists.iter().find(|l| l.0 == *list) {
                Some(l) => json_answer("200 OK", &json!({"value": l.2}).to_string()),
                None => raw("404 Not Found"),
            },
            (write, Some(list), Some(&"tasks"), id) => {
                if let Some(status) = todo.write_status {
                    return raw(&format!("{status} Other"));
                }
                todo.next += 1;
                let made = format!("T{}", todo.next);
                let Some(l) = todo.lists.iter_mut().find(|l| l.0 == *list) else { return raw("404 Not Found") };
                match (write, id) {
                    ("POST", None) => {
                        let mut task = json;
                        task["id"] = json!(made);
                        task["@odata.etag"] = json!("W/\"e1\"");
                        l.2.push(task.clone());
                        json_answer("201 Created", &task.to_string())
                    }
                    ("PATCH", Some(id)) => match l.2.iter_mut().find(|t| t["id"] == *id) {
                        Some(task) => {
                            for (k, v) in json.as_object().cloned().unwrap_or_default() {
                                task[k] = v;
                            }
                            json_answer("200 OK", &task.to_string())
                        }
                        None => raw("404 Not Found"),
                    },
                    ("DELETE", Some(id)) => {
                        let before = l.2.len();
                        l.2.retain(|t| t["id"] != *id);
                        raw(if l.2.len() < before { "204 No Content" } else { "404 Not Found" })
                    }
                    _ => raw("405 Method Not Allowed"),
                }
            }
            _ => raw("404 Not Found"),
        }
    })
}

fn todo() -> Arc<Mutex<Todo>> {
    let todo = Todo {
        lists: vec![
            ("L1".into(), "defaultList".into(), Vec::new()),
            ("L2".into(), "none".into(), Vec::new()),
            ("LF".into(), "flaggedEmails".into(), vec![json!({"id": "F1", "title": "A flagged message"})]),
        ],
        ..Default::default()
    };
    Arc::new(Mutex::new(todo))
}

fn upload(ops: Vec<TaskOp>) -> TasksUpload {
    TasksUpload { account: 1, email: "ada@example.org".into(), ops }
}

#[test]
fn lists_and_tasks_are_read_with_their_fields() {
    let state = todo();
    state.lock().unwrap().lists[0].2 = vec![
        json!({"id": "A", "title": "Call Bo", "status": "notStarted", "importance": "high", "categories": ["Red category", "Red category"],
               "body": {"content": "<p>Bring the <b>tea</b> &amp; cake</p>", "contentType": "html"},
               "dueDateTime": {"dateTime": "2026-10-30T00:00:00.0000000", "timeZone": "UTC"},
               "startDateTime": {"dateTime": "2026-10-28T00:00:00.0000000", "timeZone": "UTC"},
               "isReminderOn": true, "reminderDateTime": {"dateTime": "2026-10-30T09:30:00.0000000", "timeZone": "UTC"},
               "@odata.etag": "W/\"x\""}),
        json!({"id": "B", "title": "Done thing", "status": "completed", "importance": "low",
               "completedDateTime": {"dateTime": "2026-10-20T10:00:00.0000000", "timeZone": "UTC"}}),
    ];
    state.lock().unwrap().lists[1].2 = vec![json!({"id": "C", "title": "In the other list"})];
    let server = serve(&state);
    let got = tasks_at(&server.url(""), TOKEN, Zone::UTC).unwrap();
    assert!(got.complete);
    // The flagged-mail list is not read, and not named.
    assert_eq!(got.lists.iter().map(|l| (l.id.as_str(), l.complete)).collect::<Vec<_>>(), [("L1", true), ("L2", true)]);
    // Whether a list is shared with other people comes with it (#461).
    assert_eq!(got.lists.iter().map(|l| l.shared).collect::<Vec<_>>(), [false, true]);
    assert_eq!(got.tasks.len(), 3);
    let a = &got.tasks[0];
    assert_eq!((a.id.as_str(), a.list.as_str(), a.title.as_str(), a.importance), ("A", "L1", "Call Bo", Importance::High));
    assert_eq!(a.notes, "Bring the tea & cake");
    assert_eq!((a.due, a.start), (Date::new(2026, 10, 30), Date::new(2026, 10, 28)));
    assert_eq!(a.categories, ["Red category"]);
    assert_eq!(a.reminder, Some(1_793_352_600));
    assert_eq!(a.change_key, "W/\"x\"");
    let b = &got.tasks[1];
    assert_eq!((b.completed, b.importance), (Some(1_792_490_400), Importance::Low));
    assert_eq!(got.tasks[2].list, "L2");
}

#[test]
fn a_change_sends_only_the_fields_that_changed() {
    let state = todo();
    state.lock().unwrap().lists[1].2 =
        vec![json!({"id": "A", "title": "Old", "importance": "low", "body": {"content": "keep", "contentType": "text"}})];
    let server = serve(&state);
    let patch =
        TaskPatch { title: Some("New".into()), due: Some(Date::new(2026, 11, 2)), completed: Some(Some(1_790_000_000)), ..Default::default() };
    let op = TaskOp { kind: TaskOpKind::Update, task: 3, id: "A".into(), list: "L2".into(), patch };
    let done = push_tasks_at(&server.url(""), TOKEN, &upload(vec![op]), Zone::UTC);
    assert_eq!(done.outcomes[0].result, TaskResult::Done);
    let task = state.lock().unwrap().lists[1].2[0].clone();
    assert_eq!((task["title"].as_str(), task["status"].as_str(), task["importance"].as_str()), (Some("New"), Some("completed"), Some("low")));
    assert_eq!(task["body"]["content"], "keep");
    assert_eq!(task["dueDateTime"]["dateTime"], "2026-11-02T00:00:00.0000000");
}
