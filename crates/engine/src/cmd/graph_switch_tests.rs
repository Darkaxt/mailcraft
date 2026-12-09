// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Switching a Microsoft account kept in step by IMAP over to Microsoft Graph (R3.7), as the
//! engine does it. (From end to end, against the fake IMAP server and the Graph stand-in:
//! `apps/mailcraft-cli/tests/graph_switch.rs`.)

use mailcraft_model::sync::RemoteFlags;
use mailcraft_model::{FlagStatus, Pending, Server};
use serde_json::json;

use super::*;

const OWNER: &str = "owner@contoso.example";

/// A directory of the test's own, made empty.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("mailcraft-r37-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Ids {
    account: Id,
    local: Id,
    inbox: Id,
    drafts: Id,
    projects: Id,
    old: Id,
    notes: Id,
    on_server: Id,
    server_draft: Id,
    unsent: Id,
    loose: Id,
    in_notes: Id,
    local_message: Id,
}

fn message(folder: Id, subject: &str, uid: u32) -> Message {
    Message {
        folder,
        subject: subject.into(),
        message_id: format!("{}@example.org", subject.to_lowercase().replace(' ', "-")),
        uid,
        synced: (uid != 0).then_some(RemoteFlags { uid, ..Default::default() }),
        ..Default::default()
    }
}

/// A mailbox as 0.2.1 kept it: a local account with a folder of its own, and a Microsoft account
/// on IMAP whose folders the server has (Inbox, Drafts, Projects marked a favourite, Old) beside
/// one that only is here (Notes), with mail the server has, a draft it has, a draft it hasn't and
/// a message it hasn't.
fn mailbox() -> (Session, Ids) {
    let mut mb = Mailbox::with_local_account("Ada", "ada@example.org");
    let local = mb.accounts[0].id;
    let local_folder = mb.add_folder(local, None, "Recipes").unwrap();
    let local_message = mb.add_message(message(local_folder, "Lentil soup", 0)).unwrap();
    let server = |host: &str| Some(Server { host: host.into(), port: 993, ..Default::default() });
    let account = mb.add_account(Account {
        email: OWNER.into(),
        kind: AccountKind::Imap,
        incoming: server("outlook.office365.com"),
        outgoing: server("smtp.office365.com"),
        oauth: Some(mailcraft_model::OAuth::default()),
        ..Default::default()
    });
    let inbox = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let drafts = mb.folder_of_kind(account, FolderKind::Drafts).unwrap();
    for (id, remote) in [(inbox, "INBOX"), (drafts, "Drafts")] {
        let f = mb.folder_mut(id).unwrap();
        (f.remote, f.uid_validity, f.uid_seen) = (remote.into(), 7, 9);
    }
    let projects = mb.add_folder(account, Some(inbox), "Projects").unwrap();
    let old = mb.add_folder(account, None, "Old").unwrap();
    for (id, remote) in [(projects, "INBOX/Projects"), (old, "Old")] {
        let f = mb.folder_mut(id).unwrap();
        (f.remote, f.uid_validity) = (remote.into(), 3);
    }
    mb.folder_mut(projects).unwrap().favorite = true;
    let notes = mb.add_folder(account, Some(inbox), "Notes").unwrap();
    let flagged = Some(RemoteFlags { uid: 5, flagged: true, ..Default::default() });
    let on_server = mb.add_message(Message { flag: FlagStatus::Flagged, synced: flagged, ..message(inbox, "Quarterly figures", 5) }).unwrap();
    let server_draft = mb.add_message(Message { draft: true, ..message(drafts, "Written elsewhere", 7) }).unwrap();
    let unsent = mb.add_message(Message { draft: true, ..message(drafts, "Not sent yet", 0) }).unwrap();
    let loose = mb.add_message(message(inbox, "Brought in by hand", 0)).unwrap();
    let in_notes = mb.add_message(message(notes, "A note", 0)).unwrap();
    let mut s = Session::at(mb, 1_800_000_000, 0);
    s.view.folder = projects;
    (s, Ids { account, local, inbox, drafts, projects, old, notes, on_server, server_draft, unsent, loose, in_notes, local_message })
}

fn answer(s: &mut Session, account: Id, answer: &str) -> Result<Value, CmdError> {
    s.run("account.graphSwitch", &json!({"account": account, "answer": answer}))
}

#[test]
fn later_keeps_the_account_on_imap() {
    let (mut s, ids) = mailbox();
    let before = s.mailbox.clone();
    let said = answer(&mut s, ids.account, "later").unwrap();
    assert_eq!(said["later"], json!(true));
    let a = s.mailbox.account(ids.account).unwrap();
    assert_eq!((a.kind, a.graph_switch), (AccountKind::Imap, GraphSwitch::Later));
    // Nothing else is any different, and the answer is kept with the account in the file.
    let mut was = before;
    was.account_mut(ids.account).unwrap().graph_switch = GraphSwitch::Later;
    assert_eq!(s.mailbox, was);
    let written = String::from_utf8(crate::io::write_mailbox(&s.mailbox).unwrap()).unwrap();
    assert!(written.contains(r#""graphSwitch":"later""#), "{written}");
    assert_eq!(crate::io::read_mailbox(written.as_bytes()).unwrap().account(ids.account).unwrap().graph_switch, GraphSwitch::Later);
    // A file that says something else there opens as not asked.
    let odd = written.replace(r#""graphSwitch":"later""#, r#""graphSwitch":{"x":1}"#);
    assert_eq!(crate::io::read_mailbox(odd.as_bytes()).unwrap().account(ids.account).unwrap().graph_switch, GraphSwitch::NotAsked);
}

#[test]
fn only_a_microsoft_account_on_imap_is_asked() {
    let (mut s, ids) = mailbox();
    assert!(answer(&mut s, ids.local, "switch").is_err());
    assert!(s.run("account.graphSwitch", &json!({"account": ids.account, "answer": "maybe"})).is_err());
    assert!(s.run("account.graphSwitch", &json!({"account": 999_999, "answer": "switch"})).is_err());
    let mut plain = Session::empty();
    assert!(matches!(plain.run("account.graphSwitch", &json!({"answer": "switch"})), Err(CmdError::Disabled(_))));
}

#[test]
fn switching_waits_while_anything_waits_for_the_imap_server() {
    let (mut s, ids) = mailbox();
    let dir = scratch("waits");
    s.path = Some(dir.join("mailbox.mailcraft"));
    // A flag changed here that the server hasn't been told, and a deletion it hasn't either.
    s.mailbox.message_mut(ids.on_server).unwrap().flag = FlagStatus::None;
    s.mailbox.pending.push(Pending::Delete { account: ids.account, from: "INBOX".into(), uid: 4, message_id: String::new(), seen: None });
    let said = answer(&mut s, ids.account, "switch").unwrap();
    assert_eq!((said["switched"].clone(), said["waiting"].clone()), (json!(false), json!(2)));
    // Noted, so that the switch goes ahead once a Send/Receive has told the server; nothing else.
    let a = s.mailbox.account(ids.account).unwrap();
    assert_eq!((a.kind, a.graph_switch), (AccountKind::Imap, GraphSwitch::Switching));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "no backup yet");
    // The server took both: the switch goes ahead.
    s.mailbox.message_mut(ids.on_server).unwrap().synced = Some(RemoteFlags { uid: 5, ..Default::default() });
    s.mailbox.message_mut(ids.on_server).unwrap().flag = FlagStatus::None;
    s.mailbox.pending.clear();
    assert_eq!(answer(&mut s, ids.account, "switch").unwrap()["switched"], json!(true));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_waits_for_the_original_of_mail_moved_out_until_it_is_gone() {
    let (mut s, ids) = mailbox();
    let dir = scratch("moved-out");
    s.path = Some(dir.join("mailbox.mailcraft"));
    let recipes = s.mailbox.message(ids.local_message).unwrap().folder;
    // Moved to this computer and not saved yet: its original stays on the server until it is,
    // and no Send/Receive could delete it now (#451).
    s.run("mail.move", &json!({"ids": [ids.on_server], "folder": recipes})).unwrap();
    // Beside a move within the account, which can go now.
    s.run("mail.move", &json!({"ids": [ids.server_draft], "folder": ids.old})).unwrap();
    assert_eq!(crate::cmd::account::unpushed(&s, ids.account), 1);
    // One the server can't be told of (its mailbox is no longer followed, or it has no UID
    // there) never holds it up.
    for (from, uid) in [("Gone", 9), ("INBOX", 0)] {
        s.mailbox.pending.push(Pending::Move { account: ids.account, message: ids.local_message, from: from.into(), uid, synced: None, to: recipes });
    }
    let said = answer(&mut s, ids.account, "switch").unwrap();
    assert_eq!((said["switched"].clone(), said["waiting"].clone()), (json!(false), json!(2)));
    assert_eq!(left_behind(&s, ids.account), 2, "switching without them leaves both behind");
    // Saved: the deletion can go now too, and each is counted once.
    s.run("file.save", &json!({})).unwrap();
    assert_eq!((crate::cmd::account::unpushed(&s, ids.account), waiting(&s, ids.account)), (2, 2));
    assert_eq!(answer(&mut s, ids.account, "switch").unwrap()["waiting"], json!(2));
    // The server did both: the switch goes ahead.
    s.mailbox.pending.clear();
    assert_eq!(answer(&mut s, ids.account, "switch").unwrap()["switched"], json!(true));
    let _ = std::fs::remove_dir_all(&dir);
}
