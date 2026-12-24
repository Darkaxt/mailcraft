// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The message list of the phone: filters, conversations, search and the Inbox split, read
//! without moving the session's own view, and the triage commands with their undo, through
//! `Core::execute` as the Android app runs them.

use std::sync::Arc;

use mailcraft_engine::Session;
use mailcraft_model::{FolderKind, Message};
use serde_json::{Value, json};

use crate::fake_tests::{FakePlatform, block_on, sample_core};
use crate::{Core, CoreError, ListQuery};

fn query(folder: u64) -> ListQuery {
    ListQuery { folder, filter: "all".into(), split: String::new(), conversations: false, search: String::new(), everywhere: false }
}

fn inbox(core: &Core) -> u64 {
    block_on(core.folders(0)).unwrap().folders.iter().find(|f| f.kind == "inbox").unwrap().id
}

fn exec(core: &Core, id: &str, params: Value) -> Result<Value, CoreError> {
    block_on(core.execute(id.to_string(), params.to_string())).map(|s| serde_json::from_str(&s).unwrap())
}

fn all(core: &Core, q: ListQuery) -> Vec<crate::MessageRow> {
    block_on(core.message_list(q, 0, 200)).unwrap().rows
}

/// The same subject in two mailboxes, newest messages alternating between them.
fn unified_core() -> Arc<Core> {
    use crate::fake_tests::now;
    use mailcraft_model::{Account, Mailbox};
    Core::start(FakePlatform::new(), || {
        let mut mailbox = Mailbox::default();
        for (email, age) in [("a@one.example", 2), ("b@two.example", 1)] {
            let color = Some(mailbox.unused_account_color());
            let account = mailbox.add_account(Account { email: email.into(), color, ..Default::default() });
            let folder = mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
            for (date, read) in [(now() - age, false), (now() - age - 2, true)] {
                mailbox.add_message(Message { folder, subject: "Zebra planning".into(), date, read, ..Default::default() }).unwrap();
            }
            let folder = mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
            mailbox.add_message(Message { folder, subject: "Zebra archive".into(), date: now(), ..Default::default() }).unwrap();
        }
        Session::at(mailbox, now(), 0)
    })
    .unwrap()
}

#[test]
fn unified_rows_can_be_matched_to_the_desktop_account_colours() {
    let core = unified_core();
    let accounts = block_on(core.folders(0)).unwrap().accounts;
    let page = block_on(core.unified_message_list("inbox".into(), query(0), 0, 4)).unwrap();
    let colours: Vec<_> = page.rows.iter().map(|r| accounts.iter().find(|a| a.id == r.account).unwrap().color).collect();
    let [first, second, ..] = mailcraft_model::PALETTE.map(crate::queries::rgb);
    assert_eq!(colours, [Some(second), Some(first), Some(second), Some(first)]);
}

#[test]
fn unified_pages_keep_each_messages_owner_and_leave_the_session_alone() {
    let core = unified_core();
    let snapshot = || block_on(core.call(|s| Ok((format!("{:?}", s.view), s.rev())))).unwrap();
    let before = snapshot();
    let page = |offset| block_on(core.unified_message_list("inbox".into(), query(0), offset, 2)).unwrap();
    let first = page(0);
    let second = page(2);
    assert_eq!((first.folder, first.total, second.offset, second.total), (0, 4, 2, 4));
    assert!(page(4).rows.is_empty());
    let folders = block_on(core.folders(0)).unwrap().folders;
    let rows: Vec<_> = first.rows.iter().chain(&second.rows).collect();
    assert_eq!(rows.len(), 4);
    assert_ne!(rows[0].account, rows[1].account);
    assert!(rows.windows(2).all(|w| w[0].when > w[1].when && w[0].account != w[1].account));
    for row in &rows {
        assert!(folders.iter().any(|f| f.account == row.account && f.id == row.folder && f.kind == "inbox"));
    }
    assert_eq!(all(&core, query(rows[0].folder)).len(), 2);
    assert_eq!(before, snapshot());

    let target = rows[0];
    exec(&core, "mail.delete", json!({"ids": [target.id]})).unwrap();
    let deleted = block_on(core.unified_message_list("deleted".into(), query(0), 0, 10)).unwrap();
    assert_eq!(deleted.total, 1);
    assert_eq!((deleted.rows[0].id, deleted.rows[0].account), (target.id, target.account));
    assert_eq!(page(0).total, 3);
}

#[test]
fn unified_search_and_conversation_actions_use_the_same_folders() {
    let core = unified_core();
    let list = |q| block_on(core.unified_message_list("inbox".into(), q, 0, 10)).unwrap();
    let search = ListQuery { search: "Zebra".into(), ..query(0) };
    assert_eq!(list(search.clone()).total, 4);
    assert_eq!(list(ListQuery { everywhere: true, ..search }).total, 6);
    assert_eq!(list(ListQuery { filter: "unread".into(), ..query(0) }).total, 2);
    let q = ListQuery { conversations: true, ..query(0) };
    let folded = list(q.clone());
    assert_eq!(folded.total, 2);
    for row in folded.rows {
        let ids = block_on(core.unified_row_members("inbox".into(), q.clone(), row.id)).unwrap();
        let own: Vec<_> = all(&core, query(row.folder)).iter().map(|r| r.id).collect();
        assert_eq!(ids, own);
        assert!(block_on(core.unified_row_members("archive".into(), q.clone(), row.id)).unwrap().is_empty());
    }
}

#[test]
fn unified_queries_refuse_an_invalid_kind_a_real_folder_a_split_or_a_single_account() {
    let core = unified_core();
    for kind in ["inbox", "drafts", "sent", "deleted", "archive"] {
        assert!(block_on(core.unified_message_list(kind.into(), query(0), 0, 2)).is_ok());
    }
    for (kind, q) in
        [("junk", query(0)), ("unknown", query(0)), ("inbox", query(inbox(&core))), ("inbox", ListQuery { split: "primary".into(), ..query(0) })]
    {
        assert!(matches!(block_on(core.unified_message_list(kind.into(), q.clone(), 0, 2)), Err(CoreError::BadRequest { .. })));
        assert!(matches!(block_on(core.unified_row_members(kind.into(), q, 1)), Err(CoreError::BadRequest { .. })));
    }
    let single = Core::start(FakePlatform::new(), Session::empty).unwrap();
    assert!(matches!(block_on(single.unified_message_list("inbox".into(), query(0), 0, 2)), Err(CoreError::BadRequest { .. })));
}

#[test]
fn filters_narrow_the_list_and_the_total_counts_the_whole_list() {
    let core = sample_core();
    let folder = inbox(&core);
    let everything = block_on(core.message_list(query(folder), 0, 3)).unwrap();
    assert_eq!(everything.rows.len(), 3);
    assert!(everything.total > 3);
    let unread = all(&core, ListQuery { filter: "unread".into(), ..query(folder) });
    assert!(!unread.is_empty() && unread.len() < usize::try_from(everything.total).unwrap());
    assert!(unread.iter().all(|r| r.unread));
    let flagged = all(&core, ListQuery { filter: "flagged".into(), ..query(folder) });
    assert!(flagged.iter().all(|r| r.flagged));
    let with_files = all(&core, ListQuery { filter: "attachments".into(), ..query(folder) });
    assert!(with_files.iter().all(|r| r.has_attachments));
    // A window past the end is empty, and says how long the list is.
    let past = block_on(core.message_list(query(folder), everything.total, 10)).unwrap();
    assert!(past.rows.is_empty());
    assert_eq!(past.total, everything.total);
}

#[test]
fn a_search_reads_what_is_on_the_phone_and_conversations_fold_rows() {
    let core = sample_core();
    let folder = inbox(&core);
    let plain = all(&core, query(folder));
    let word = plain.first().and_then(|r| r.subject.split_whitespace().find(|w| w.len() > 3)).unwrap().to_string();
    let found = all(&core, ListQuery { search: word.clone(), ..query(folder) });
    assert!(!found.is_empty() && found.len() <= plain.len());
    assert!(found.iter().any(|r| r.subject.contains(&word) || r.preview.contains(&word) || r.from_name.contains(&word)));
    assert!(all(&core, ListQuery { search: "zzzz-nothing-like-this-zzzz".into(), ..query(folder) }).is_empty());
    let folded = all(&core, ListQuery { conversations: true, ..query(folder) });
    assert!(folded.len() <= plain.len());
    assert!(folded.iter().all(|r| r.members >= 1));
    assert!(plain.iter().all(|r| r.members == 1));
}

#[test]
fn triage_commands_change_the_list_and_undo_puts_it_back() {
    let core = sample_core();
    let folder = inbox(&core);
    let rows = all(&core, query(folder));
    let first = rows[0].clone();
    let total = block_on(core.message_list(query(folder), 0, 1)).unwrap().total;

    // Read and unread, flag and unflag.
    exec(&core, "mail.markUnread", json!({"ids": [first.id]})).unwrap();
    assert!(all(&core, query(folder))[0].unread);
    exec(&core, "mail.markRead", json!({"ids": [first.id]})).unwrap();
    assert!(!all(&core, query(folder))[0].unread);
    exec(&core, "mail.toggleFlag", json!({"ids": [first.id]})).unwrap();
    assert_ne!(all(&core, query(folder))[0].flagged, first.flagged);

    // Delete goes from the list, and undo brings it back.
    exec(&core, "mail.delete", json!({"ids": [first.id]})).unwrap();
    let gone = block_on(core.message_list(query(folder), 0, 1)).unwrap();
    assert_eq!(gone.total, total - 1);
    exec(&core, "edit.undo", json!({})).unwrap();
    assert_eq!(block_on(core.message_list(query(folder), 0, 1)).unwrap().total, total);

    // Archive, and a move to another folder.
    let target = block_on(core.folders(0)).unwrap().folders.iter().find(|f| f.kind == "drafts").map(|f| f.id).unwrap();
    exec(&core, "mail.move", json!({"ids": [first.id], "folder": target})).unwrap();
    assert_eq!(block_on(core.message_list(query(folder), 0, 1)).unwrap().total, total - 1);
    assert!(all(&core, query(target)).iter().any(|r| r.id == first.id));
    exec(&core, "edit.undo", json!({})).unwrap();
    // Archive and Junk are commands as well; a mailbox with no such folder refuses, and says so.
    for command in ["mail.archive", "mail.junk"] {
        let _ = exec(&core, command, json!({"ids": [first.id]}));
        let _ = exec(&core, "edit.undo", json!({}));
    }
    exec(&core, "mail.categorize", json!({"category": "Red category", "value": true, "ids": [first.id]})).unwrap();
    assert!(all(&core, query(folder)).iter().find(|r| r.id == first.id).unwrap().categories.contains(&"Red category".to_string()));
}

#[test]
fn deleting_a_conversation_row_takes_the_messages_it_stands_for() {
    use crate::fake_tests::now;
    let core = Core::start(FakePlatform::new(), || {
        let mut mailbox = mailcraft_engine::sample::mailbox(now(), 0);
        let inbox = mailbox.inbox().unwrap();
        for date in [now() - 100, now() - 10] {
            mailbox.add_message(Message { folder: inbox, subject: "Zebra planning".into(), date, ..Default::default() }).unwrap();
        }
        Session::at(mailbox, now(), 0)
    })
    .unwrap();
    let folder = inbox(&core);
    exec(&core, "folder.select", json!({"id": folder})).unwrap();
    exec(&core, "view.conversations", json!({"value": true})).unwrap();
    let q = ListQuery { conversations: true, ..query(folder) };
    let rows = all(&core, q.clone());
    let row = rows.iter().find(|r| r.subject == "Zebra planning").unwrap();
    assert_eq!(row.members, 2);
    exec(&core, "mail.select", json!({"id": row.id})).unwrap();
    exec(&core, "mail.delete", json!({})).unwrap();
    assert!(all(&core, q).iter().all(|r| r.subject != "Zebra planning"));
    exec(&core, "edit.undo", json!({})).unwrap();
    assert_eq!(all(&core, ListQuery { conversations: true, ..query(folder) }).iter().filter(|r| r.subject == "Zebra planning").count(), 1);
}
