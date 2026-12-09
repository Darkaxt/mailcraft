// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A message dropped on Calendar, Tasks or People (#873): what the new item starts with, made
//! safe, and nothing changed by asking.

use mailcraft_model::{Address, Body, FolderKind, Id, Message};
use serde_json::{Value, json};

use crate::Session;

/// Wednesday 2026-10-14 16:10 UTC.
const NOW: i64 = 1_791_993_600 + 600;

fn session() -> Session {
    Session::at(crate::sample::mailbox(NOW, 0), NOW, 0)
}

/// A message in the first account's Inbox.
fn message(s: &mut Session, subject: &str, body: Body) -> Id {
    let account = s.mailbox.accounts[0].id;
    let folder = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let m = Message { account, folder, subject: subject.into(), from: Address::new("Robin Vale", "robin@example.org"), body, ..Default::default() };
    s.mailbox.add_message(m).unwrap()
}

fn run(s: &mut Session, params: Value) -> Value {
    s.run("mail.itemFromMessage", &params).unwrap_or_else(|e| panic!("{params}: {e}"))
}

#[test]
fn an_appointment_has_the_subject_the_text_and_the_next_half_hour() {
    let mut s = session();
    let html = "<p>Agenda:</p><ul><li>Budget</li><li>Plan</li></ul><script>alert(1)</script><div style=\"display:none\">secret</div>";
    let id = message(&mut s, "RE: Planning", Body { text: "the sender's other text".into(), html: Some(html.into()) });
    let got = run(&mut s, json!({"id": id, "as": "appointment"}));
    assert_eq!(got["title"], "Planning");
    let text = got["description"].as_str().unwrap();
    // What the owner saw: the HTML read as text, never the alternative beside it, nothing hidden or run.
    assert!(text.contains("Agenda:") && text.contains("Budget") && text.contains("Plan"), "{text}");
    assert!(!text.contains("other text") && !text.contains("alert") && !text.contains("secret"), "{text}");
    // 16:10 today: from 16:30 to 17:00.
    assert_eq!((got["start"].as_str(), got["end"].as_str()), (Some("2026-10-14T16:30"), Some("2026-10-14T17:00")));
}

#[test]
fn a_task_has_the_text_and_goes_to_the_messages_account_when_it_keeps_to_dos() {
    let mut s = session();
    let id = message(&mut s, "Send the report", Body { text: "By Friday,\r\nplease.".into(), html: None });
    let got = run(&mut s, json!({"id": id, "as": "task"}));
    assert_eq!((got["title"].as_str(), got["notes"].as_str()), (Some("Send the report"), Some("By Friday,\nplease.")));
    // The sample's account keeps no to-dos: where a new task goes.
    assert_eq!(got.get("account").and_then(Value::as_u64), super::tasks::new_task_place(&s));
    // An account that keeps them has the task of its own message.
    let work =
        s.run("account.add", &json!({"email": "work@example.org", "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"})).unwrap()["id"]
            .as_u64()
            .unwrap();
    s.mailbox.message_mut(id).unwrap().account = work;
    assert_eq!(run(&mut s, json!({"id": id, "as": "task"}))["account"], json!(work));
}
