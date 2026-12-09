// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! In the window (#503): a conversation's row has an arrow that opens it, Right and Left open and
//! close it, its messages are listed under it with a reply in Sent Items, and Delete on the row
//! asks first, with Don't ask again, per account.

use egui::{Key, PointerButton};
use mailcraft_model::{FolderKind, Id};
use serde_json::json;

use crate::people_view::testing;

/// The window on the sample's Inbox in conversation view, and its "Release checklist"
/// conversation: the row's message, the older one in the Inbox, and the reply in Sent Items.
fn release_checklist() -> (testing::Window, Id, Id, Id) {
    let mut w = testing::window("view.mail");
    w.state_mut().execute("ui.dismissReminder", json!({"all": true})).unwrap();
    w.state_mut().execute("folder.select", json!({"kind": "inbox"})).unwrap();
    w.state_mut().execute("view.conversations", json!({"value": true})).unwrap();
    w.run_steps(3);
    let row = w.state_mut().session.rows().iter().find(|r| r.members.len() == 2).cloned().unwrap();
    let s = &w.state().session;
    let sent = s.mailbox.folder_of_kind(s.mailbox.accounts[0].id, FolderKind::Sent).unwrap();
    let reply = s.mailbox.conversation(row.id).into_iter().find(|id| s.mailbox.message(*id).unwrap().folder == sent).unwrap();
    (w, row.id, row.members[1], reply)
}

/// The messages drawn under the conversation's row `head`, top to bottom.
fn drawn_under(w: &mut testing::Window, head: Id) -> Vec<Id> {
    let rows = w.state_mut().session.rows();
    rows.iter().filter(|r| r.under == Some(head) && w.state().hit.rect("message", r.id).is_some()).map(|r| r.id).collect()
}

fn kind(w: &testing::Window, id: Id) -> Option<FolderKind> {
    let s = &w.state().session;
    s.mailbox.message(id).and_then(|m| s.mailbox.folder(m.folder)).map(|f| f.kind)
}

fn click(w: &mut testing::Window, kind: &str, id: Id) {
    let pos = w.state().hit.rect(kind, id).unwrap_or_else(|| panic!("no {kind} {id} drawn")).center();
    testing::click(w, pos, PointerButton::Primary, 1);
    w.run_steps(3);
}

#[test]
fn a_message_under_the_row_is_selected_and_deleted_alone_without_a_question() {
    let (mut w, newer, older, reply) = release_checklist();
    click(&mut w, "conversationArrow", newer);
    click(&mut w, "message", reply);
    assert_eq!(w.state().session.sel.focus(), Some(reply));
    testing::delete(&mut w);
    w.run_steps(3);
    assert_eq!(testing::dialog(&w), None);
    assert_eq!([kind(&w, reply), kind(&w, newer), kind(&w, older)], [Some(FolderKind::Deleted), Some(FolderKind::Inbox), Some(FolderKind::Inbox)]);
    // One of the row's own messages, too.
    click(&mut w, "message", older);
    testing::delete(&mut w);
    w.run_steps(3);
    assert_eq!(testing::dialog(&w), None);
    assert_eq!([kind(&w, older), kind(&w, newer)], [Some(FolderKind::Deleted), Some(FolderKind::Inbox)]);
}

#[test]
fn delete_on_a_closed_conversation_asks_first_then_deletes_it_in_this_folder() {
    let (mut w, newer, older, reply) = release_checklist();
    click(&mut w, "message", newer);
    testing::delete(&mut w);
    w.run_steps(3);
    let Some(crate::dialogs::Dialog::Confirm { ask, .. }) = &w.state().dialog else { panic!("no question") };
    assert_eq!(
        ask.text,
        "This deletes the conversation from Inbox: its 2 messages there go to Deleted Items. Its messages in other folders stay where they are."
    );
    assert_eq!([kind(&w, newer), kind(&w, older)], [Some(FolderKind::Inbox), Some(FolderKind::Inbox)], "nothing goes before the answer");
    // Cancel deletes nothing.
    click(&mut w, "questionCancel", 0);
    assert_eq!(testing::dialog(&w), None);
    assert_eq!([kind(&w, newer), kind(&w, older)], [Some(FolderKind::Inbox), Some(FolderKind::Inbox)]);
    // Delete, from the row's own delete button too: both of the Inbox go, the reply stays.
    let pos = w.state().hit.rect("message", newer).unwrap().center();
    w.input_mut().events.push(egui::Event::PointerMoved(pos));
    w.run_steps(3);
    click(&mut w, "messageDelete", newer);
    assert_eq!(testing::dialog(&w), Some("confirm"));
    click(&mut w, "questionAction", 0);
    assert_eq!([kind(&w, newer), kind(&w, older), kind(&w, reply)], [Some(FolderKind::Deleted), Some(FolderKind::Deleted), Some(FolderKind::Sent)]);
    // Still asked next time: the box wasn't ticked.
    let account = w.state().session.mailbox.accounts[0].id;
    assert!(w.state().session.mailbox.asks_before_deleting_conversation(account));
}

#[test]
fn a_question_goes_with_the_mailbox_it_was_asked_about() {
    let (mut w, newer, _, _) = release_checklist();
    click(&mut w, "message", newer);
    testing::delete(&mut w);
    w.run_steps(3);
    assert_eq!(testing::dialog(&w), Some("confirm"));
    w.state_mut().execute("file.new", json!({"sample": true})).unwrap();
    w.run_steps(3);
    assert_eq!(testing::dialog(&w), None);
}

#[test]
fn a_delete_goes_ahead_with_the_rest_when_one_it_counted_is_gone() {
    let (mut w, newer, older, _) = release_checklist();
    click(&mut w, "message", newer);
    testing::delete(&mut w);
    w.run_steps(3);
    w.state_mut().execute("mail.deletePermanently", json!({"ids": [older]})).unwrap();
    w.run_steps(3);
    click(&mut w, "questionAction", 0);
    assert_eq!(kind(&w, newer), Some(FolderKind::Deleted));
}

/// The messages an agent names for a conversation's row: those `mail.list` lists it by (#620).
fn row_ids(w: &mut testing::Window, row: u64) -> serde_json::Value {
    let list = w.state_mut().execute("mail.list", json!({})).unwrap();
    list["messages"].as_array().and_then(|m| m.iter().find(|m| m["id"] == row && m["under"].is_null())).map(|m| m["conversation"].clone()).unwrap()
}

/// An agent's call waiting for the owner's yes, with nothing having the keyboard.
fn an_agent_asks(w: &mut testing::Window, command: &str, params: serde_json::Value) -> std::sync::mpsc::Receiver<serde_json::Value> {
    let (request, answer) = crate::ControlRequest::new("engine.execute", json!({"command": command, "params": params}));
    let request = request.from_agent(Vec::new());
    assert!(matches!(crate::agent_gate::screen(w.state_mut(), &request, &[]), Some(crate::control::Outcome::Pending)));
    w.run_steps(3);
    assert_eq!(w.state().asking.len(), 1);
    assert!(!w.ctx.egui_wants_keyboard_input(), "nothing has the keyboard");
    answer
}

#[test]
fn right_left_and_delete_under_an_agents_question_leave_the_list_as_it_is() {
    for held in [false, true] {
        let press = |w: &mut testing::Window, k| if held { testing::held(w, k) } else { testing::key(w, k) };
        let (mut w, newer, older, _) = release_checklist();
        click(&mut w, "message", newer);
        let ids = row_ids(&mut w, newer);
        let _answer = an_agent_asks(&mut w, "mail.deletePermanently", json!({"ids": ids}));
        press(&mut w, Key::ArrowRight);
        w.run_steps(2);
        assert!(drawn_under(&mut w, newer).is_empty(), "Right opened the conversation under the agent's question");
        if held {
            press(&mut w, Key::Delete);
        } else {
            testing::delete(&mut w);
        }
        w.run_steps(2);
        assert_eq!(testing::dialog(&w), None, "Delete opened a question under the agent's question");
        assert_eq!([kind(&w, newer), kind(&w, older)], [Some(FolderKind::Inbox); 2]);
    }
    let (mut w, newer, _, _) = release_checklist();
    click(&mut w, "message", newer);
    click(&mut w, "conversationArrow", newer);
    let ids = row_ids(&mut w, newer);
    let _answer = an_agent_asks(&mut w, "mail.deletePermanently", json!({"ids": ids}));
    testing::key(&mut w, Key::ArrowLeft);
    w.run_steps(2);
    assert_eq!(drawn_under(&mut w, newer).len(), 3, "Left closed the conversation under the agent's question");
}

#[test]
fn unread_dot_does_not_overlap_the_conversation_arrow() {
    let (mut w, newer, _, _) = release_checklist();
    let first = w.state().session.mailbox.accounts[0].id;
    w.state_mut().execute("account.add", json!({"email": "me@work.example"})).unwrap();
    w.state_mut().execute("account.edit", json!({"id": first, "color": "#2F6FD0"})).unwrap();
    w.state_mut().execute("ui.theme", json!({"value": "classicLight"})).unwrap();
    w.state_mut().execute("view.allAccounts", json!({"kind": "inbox"})).unwrap();
    w.state_mut().execute("mail.select", json!({"id": newer})).unwrap();
    w.state_mut().execute("mail.markUnread", json!({"ids": [newer]})).unwrap();
    w.run_steps(3);

    let row = w.state().hit.rect("message", newer).unwrap();
    let stripe = w.state().hit.rect("messageAccountColor", newer).unwrap();
    let bar = w.state().hit.rect("messageSelectionBar", newer).unwrap();
    let arrow = w.state().hit.rect("conversationArrow", newer).unwrap();
    let sender = w.state().hit.rect("messageSender", newer).unwrap();
    // (The fork: a row with a conversation arrow shows no unread dot, v0.12.39; the arrow takes
    // its place.)
    assert!(w.state().hit.rect("messageUnreadDot", newer).is_none(), "no unread dot beside the arrow");
    assert!(stripe.max.x <= bar.min.x, "stripe {stripe:?} overlaps selection bar {bar:?}");
    assert!(bar.max.x < arrow.min.x, "selection bar {bar:?} overlaps conversation arrow {arrow:?}");
    assert!(arrow.max.x < row.min.x + super::TEXT_LEFT && arrow.max.x < sender.min.x, "arrow {arrow:?} overlaps sender/avatar {sender:?}");

    // In a single-line row without sender images, the arrow still ends before the sender's text.
    w.state_mut().execute("view.oneLine", json!({"value": true})).unwrap();
    w.run_steps(2);
    let arrow = w.state().hit.rect("conversationArrow", newer).unwrap();
    let sender = w.state().hit.rect("messageSender", newer).unwrap();
    assert!(arrow.max.x < sender.min.x, "one-line arrow {arrow:?} overlaps sender {sender:?}");

    // In columns view, the conversation arrow and first column also stay clear, and so does the
    // unread dot where one is drawn.
    w.state_mut().execute("view.readingPane", json!({"value": "off"})).unwrap();
    w.state_mut().execute("view.columns", json!({"enabled": true})).unwrap();
    w.run_steps(3);
    let row = w.state().hit.rect("message", newer).unwrap();
    let arrow = w.state().hit.rect("conversationArrow", newer).unwrap();
    assert!(arrow.max.x < row.min.x + super::TEXT_LEFT, "columns arrow {arrow:?}");
    if let Some(dot) = w.state().hit.rect("messageUnreadDot", newer) {
        assert!(dot.max.x < arrow.min.x, "columns dot {dot:?} / arrow {arrow:?}");
    }
}
