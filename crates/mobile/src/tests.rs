// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use mailcraft_engine::Session;
use mailcraft_model::{FolderKind, Message};
use serde_json::{Value, json};

use crate::blocks::BlockKindView;
use crate::fake_tests::{FakePlatform, block_on, now, sample_core};
use crate::{Core, CoreError, Event};

fn exec(core: &Core, id: &str, params: Value) -> Result<Value, CoreError> {
    block_on(core.execute(id.to_string(), params.to_string())).map(|s| serde_json::from_str(&s).unwrap())
}

fn inbox(core: &Core) -> u64 {
    let list = block_on(core.folders(0)).unwrap();
    list.folders.iter().find(|f| f.kind == "inbox").unwrap().id
}

#[test]
fn execute_runs_a_command_and_the_revision_event_follows() {
    let core = sample_core();
    let before = block_on(core.folders(0)).unwrap().rev;
    let window = block_on(core.messages(inbox(&core), "all".into(), 0, 5)).unwrap();
    let id = window.rows[0].id;
    let flagged = window.rows[0].flagged;
    exec(&core, "mail.flag", json!({"id": id})).unwrap();
    let after = block_on(core.messages(inbox(&core), "all".into(), 0, 5)).unwrap();
    assert_ne!(after.rows[0].flagged, flagged);
    assert!(after.rev > before);
    match block_on(core.next_event()) {
        Some(Event::RevChanged { rev }) => assert_eq!(rev, after.rev),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_panic_in_a_job_is_an_error_and_the_core_goes_on() {
    let core = sample_core();
    let r: Result<(), CoreError> = block_on(core.call(|_| -> Result<(), CoreError> { panic!("a job that goes wrong") }));
    assert_eq!(r, Err(CoreError::Internal));
    assert!(block_on(core.folders(0)).is_ok());
}

#[test]
fn shutdown_cancels_later_calls_and_ends_the_events() {
    let core = sample_core();
    core.shutdown();
    assert_eq!(block_on(core.folders(0)), Err(CoreError::Cancelled));
    assert_eq!(block_on(core.next_event()), None);
}

#[test]
fn the_event_queue_keeps_the_newest_when_nobody_reads() {
    let core = sample_core();
    let sink = core.sink();
    for n in 0..(crate::queue::MOST_QUEUED as u64 + 10) {
        sink.push(Event::SignInNeeded { account: n });
    }
    assert_eq!(sink.queue.len(), crate::queue::MOST_QUEUED);
    assert!(matches!(block_on(core.next_event()), Some(Event::SignInNeeded { account: 10 })));
}

fn first_with_html(core: &Core) -> u64 {
    let rows = block_on(core.messages(inbox(core), "all".into(), 0, 200)).unwrap().rows;
    rows.iter().find(|r| r.subject.contains("invoice")).unwrap().id
}

#[test]
fn a_message_is_read_as_display_blocks() {
    let core = sample_core();
    let id = first_with_html(&core);
    let view = block_on(core.message(id, 390.0, false)).unwrap();
    assert_eq!(view.subject, "Your October invoice is ready");
    assert!(view.unread, "reading it doesn't mark it read");
    assert!(view.blocks.iter().any(|b| matches!(b.kind, BlockKindView::Heading { .. })));
    let linked = view.blocks.iter().flat_map(|b| &b.spans).any(|s| s.link.as_deref() == Some("https://cloudline.example/billing"));
    assert!(linked);
    // A plain-text message reads from its text.
    let rows = block_on(core.messages(inbox(&core), "all".into(), 0, 200)).unwrap().rows;
    let plain = rows.iter().find(|r| r.subject.starts_with("Q4 roadmap")).unwrap().id;
    let view = block_on(core.message(plain, f32::NAN, true)).unwrap();
    assert!(!view.blocks.is_empty());
    assert!(matches!(block_on(core.message(u64::MAX, 390.0, false)), Err(CoreError::Failed { .. })));
}

/// Base 64 for the test's own picture, without a dependency for it.
mod base64_free {
    pub fn encode(bytes: &[u8]) -> String {
        const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(char::from(A[((n >> (18 - 6 * i)) & 63) as usize]));
                } else {
                    out.push('=');
                }
            }
        }
        out
    }
}

#[test]
fn records_stay_bounded_for_a_deep_and_wide_message() {
    let html = format!("{}x{}", "<table><tr><td>".repeat(40), "</td></tr></table>".repeat(40));
    let wide = format!("<table><tr>{}</tr></table>", "<td>c</td>".repeat(500));
    let core = Core::start(FakePlatform::new(), move || {
        let mut mb = mailcraft_model::Mailbox::with_local_account("Avery", "avery@example.org");
        let account = mb.accounts[0].id;
        let folder = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
        for (subject, html) in [("deep", html.clone()), ("wide", wide.clone())] {
            let mut m = Message { account, folder, subject: subject.into(), ..Message::default() };
            m.body.html = Some(html);
            mb.add_message(m).unwrap();
        }
        Session::at(mb, now(), 0)
    })
    .unwrap();
    for row in block_on(core.messages(inbox(&core), "all".into(), 0, 10)).unwrap().rows {
        let view = block_on(core.message(row.id, 300.0, false)).unwrap();
        assert!(!view.blocks.is_empty());
    }
}
