// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Moving mail between Gmail's categories (#911): who may, what is made here at once, what goes
//! to Gmail at the next run and what comes back, undo, conversations, and agents.

use mailcraft_model::sync::{FolderDelta, GmailMove, GmailSorted, SyncResult};
use mailcraft_model::{Address, FolderKind, GmailCategory, Id, Message, OAuth, OAuthProvider};
use serde_json::json;

use crate::Session;
use crate::cmd::account::{apply_sync, sync_request};

const ID: &str = "mail.setGmailCategory";

/// A session with a Gmail account, signing in with Google (`google`) or an app password, and moves
/// switched on (as they ship off); the account's id and its Inbox's.
fn gmail_session(google: bool) -> (Session, Id, Id) {
    let mut s = Session::empty();
    s.gmail_category_moves = true;
    let servers = json!({"email": "ada@mail.example", "incoming": {"host": "imap.gmail.com"}, "outgoing": {"host": "smtp.gmail.com"}});
    let account = s.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    if google {
        let a = s.mailbox.accounts.iter_mut().find(|a| a.id == account).unwrap();
        a.oauth = Some(OAuth { provider: OAuthProvider::Google, ..Default::default() });
    }
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    s.mailbox.folder_mut(inbox).unwrap().remote = "INBOX".into();
    s.mailbox.folder_mut(inbox).unwrap().uid_validity = 7;
    (s, account, inbox)
}

fn gmail_id(uid: u32) -> u64 {
    9_000 + u64::from(uid)
}

fn message(uid: u32, subject: &str, category: GmailCategory, thread: &str) -> Message {
    Message {
        uid,
        from: Address::new("Rowan", "rowan@sender.example"),
        subject: subject.into(),
        message_id: format!("<{uid}@sender.example>"),
        references: if thread.is_empty() { Vec::new() } else { vec![thread.to_string()] },
        date: 1_700_000_000 + i64::from(uid),
        gmail_category: Some(category),
        gmail_id: gmail_id(uid),
        ..Default::default()
    }
}

fn sorted(uid: u32, category: GmailCategory) -> GmailSorted {
    GmailSorted { uid, category, id: gmail_id(uid) }
}

fn inbox_delta(inbox: Id, new: Vec<Message>, gmail: Vec<GmailSorted>) -> FolderDelta {
    let uid_seen = new.iter().map(|m| m.uid).max().unwrap_or(0);
    FolderDelta { id: Some(inbox), remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 7, uid_seen, new, gmail, ..Default::default() }
}

fn result(account: Id, folders: Vec<FolderDelta>, gmail_moved: Vec<GmailMove>) -> SyncResult {
    SyncResult { account, email: "ada@mail.example".into(), folders, gmail_moved, ..Default::default() }
}

fn by_uid(s: &Session, account: Id, uid: u32) -> &Message {
    s.mailbox.messages.values().find(|m| m.account == account && m.uid == uid).unwrap()
}

/// A Gmail Inbox, as a run brought it and Gmail sorted it: a conversation of two in Promotions
/// (1, 2), one message in Social (3), one in Primary (4).
fn sorted_inbox(google: bool) -> (Session, Id, Id) {
    let (mut s, account, inbox) = gmail_session(google);
    let new = vec![
        message(1, "Sale", GmailCategory::Promotions, ""),
        message(2, "Re: Sale", GmailCategory::Promotions, "<1@sender.example>"),
        message(3, "Party photos", GmailCategory::Social, ""),
        message(4, "Lunch", GmailCategory::Primary, ""),
    ];
    let gmail = vec![
        sorted(1, GmailCategory::Promotions),
        sorted(2, GmailCategory::Promotions),
        sorted(3, GmailCategory::Social),
        sorted(4, GmailCategory::Primary),
    ];
    apply_sync(&mut s, result(account, vec![inbox_delta(inbox, new, gmail)], Vec::new())).unwrap();
    (s, account, inbox)
}

fn id_of(s: &Session, account: Id, uid: u32) -> Id {
    by_uid(s, account, uid).id
}

fn moves(s: &Session, account: Id) -> Vec<(Id, u64, GmailCategory)> {
    sync_request(s, account).unwrap().gmail_moves.iter().map(|m| (m.message, m.id, m.category)).collect()
}

#[test]
fn a_move_is_made_here_at_once_and_waits_for_the_next_run() {
    let (mut s, account, _) = sorted_inbox(true);
    let three = id_of(&s, account, 3);
    let answer = s.run(ID, &json!({"ids": [three], "category": "primary"})).unwrap();
    assert_eq!((answer["moved"].as_u64(), answer["category"].as_str()), (Some(1), Some("primary")));
    let m = by_uid(&s, account, 3);
    assert_eq!((m.gmail_category, m.gmail_synced), (Some(GmailCategory::Primary), Some(GmailCategory::Social)));
    // Counted where it is now.
    let inbox = m.folder;
    let counts = s.folder_counts();
    assert_eq!((counts.gmail(inbox, GmailCategory::Primary).total, counts.gmail(inbox, GmailCategory::Social).total), (2, 0));
    // The next request has it, by Gmail's id; nothing else waits.
    assert_eq!(moves(&s, account), [(three, gmail_id(3), GmailCategory::Primary)]);
    // Gmail took it: the two agree, and nothing waits any more.
    let moved = vec![GmailMove { message: three, id: gmail_id(3), category: GmailCategory::Primary }];
    apply_sync(&mut s, result(account, Vec::new(), moved)).unwrap();
    assert_eq!(by_uid(&s, account, 3).gmail_synced, Some(GmailCategory::Primary));
    assert!(moves(&s, account).is_empty());
    // And the next reading of the Inbox agrees with it.
    apply_sync(&mut s, result(account, vec![inbox_delta(inbox, Vec::new(), vec![sorted(3, GmailCategory::Primary)])], Vec::new())).unwrap();
    assert_eq!(by_uid(&s, account, 3).gmail_category, Some(GmailCategory::Primary));
    assert!(moves(&s, account).is_empty());
}

#[test]
fn a_move_waiting_wins_over_gmails_reading_until_gmail_has_it() {
    let (mut s, account, inbox) = sorted_inbox(true);
    let three = id_of(&s, account, 3);
    s.run(ID, &json!({"ids": [three], "category": "forums"})).unwrap();
    // A run reads the Inbox before the move went (it was made while the run was under way): Gmail
    // still says Social, and the move made here stays.
    apply_sync(&mut s, result(account, vec![inbox_delta(inbox, Vec::new(), vec![sorted(3, GmailCategory::Social)])], Vec::new())).unwrap();
    assert_eq!(by_uid(&s, account, 3).gmail_category, Some(GmailCategory::Forums));
    assert_eq!(moves(&s, account), [(three, gmail_id(3), GmailCategory::Forums)]);
    // Gmail re-sorts it meanwhile, elsewhere: the owner's move still wins.
    apply_sync(&mut s, result(account, vec![inbox_delta(inbox, Vec::new(), vec![sorted(3, GmailCategory::Updates)])], Vec::new())).unwrap();
    assert_eq!(by_uid(&s, account, 3).gmail_category, Some(GmailCategory::Forums));
    assert_eq!(moves(&s, account).len(), 1);
    // A change made only in Gmail, to a message not moved here, is taken in.
    apply_sync(&mut s, result(account, vec![inbox_delta(inbox, Vec::new(), vec![sorted(4, GmailCategory::Updates)])], Vec::new())).unwrap();
    assert_eq!(by_uid(&s, account, 4).gmail_category, Some(GmailCategory::Updates));
    assert_eq!(moves(&s, account).len(), 1, "taking it in is no move of the owner's");
    // A move Gmail took and then the owner moved on again: the later one goes next time.
    let four = id_of(&s, account, 4);
    s.run(ID, &json!({"ids": [four], "category": "social"})).unwrap();
    let moved = vec![GmailMove { message: four, id: gmail_id(4), category: GmailCategory::Primary }];
    apply_sync(&mut s, result(account, Vec::new(), moved)).unwrap();
    assert!(moves(&s, account).contains(&(four, gmail_id(4), GmailCategory::Social)));
}

#[test]
fn the_reading_of_the_run_that_moved_it_doesnt_undo_the_move() {
    let (mut s, account, inbox) = sorted_inbox(true);
    let three = id_of(&s, account, 3);
    s.run(ID, &json!({"ids": [three], "category": "primary"})).unwrap();
    // Gmail took the move, and the same run's search, not caught up yet, still says Social.
    let moved = vec![GmailMove { message: three, id: gmail_id(3), category: GmailCategory::Primary }];
    let stale = inbox_delta(inbox, Vec::new(), vec![sorted(3, GmailCategory::Social), sorted(4, GmailCategory::Updates)]);
    apply_sync(&mut s, result(account, vec![stale], moved)).unwrap();
    let m = by_uid(&s, account, 3);
    assert_eq!((m.gmail_category, m.gmail_synced), (Some(GmailCategory::Primary), Some(GmailCategory::Primary)));
    assert!(moves(&s, account).is_empty());
    // The rest of the reading is taken in.
    assert_eq!(by_uid(&s, account, 4).gmail_category, Some(GmailCategory::Updates));
    // A later run's reading is believed: Gmail re-sorted it since.
    apply_sync(&mut s, result(account, vec![inbox_delta(inbox, Vec::new(), vec![sorted(3, GmailCategory::Forums)])], Vec::new())).unwrap();
    assert_eq!(by_uid(&s, account, 3).gmail_category, Some(GmailCategory::Forums));
}

fn refused(account: Id, refused: Vec<GmailMove>, unsent: usize) -> SyncResult {
    SyncResult { gmail_refused: refused, gmail_unsent: unsent, ..result(account, Vec::new(), Vec::new()) }
}

/// What a result said, taken in (the errors the run shows).
fn said(s: &mut Session, r: SyncResult) -> Vec<String> {
    let answer = apply_sync(s, r).unwrap();
    answer["errors"].as_array().map(|a| a.iter().filter_map(|e| e.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

#[test]
fn a_move_gmail_keeps_refusing_is_given_up_after_three_runs() {
    let (mut s, account, _) = sorted_inbox(true);
    let three = id_of(&s, account, 3);
    s.run(ID, &json!({"ids": [three], "category": "forums"})).unwrap();
    let no = vec![GmailMove { message: three, id: gmail_id(3), category: GmailCategory::Forums }];
    // Two runs refused: asked again, and said so.
    for run in 1..=2u8 {
        let lines = said(&mut s, refused(account, no.clone(), 0));
        assert!(lines.iter().any(|l| l.contains("Gmail refused to move 1 message")), "{lines:?}");
        assert_eq!(by_uid(&s, account, 3).gmail_refusals, run);
        assert_eq!(moves(&s, account).len(), 1);
    }
    // A new move of the owner's starts again from nothing.
    s.run(ID, &json!({"ids": [three], "category": "updates"})).unwrap();
    assert_eq!(by_uid(&s, account, 3).gmail_refusals, 0);
    let no = vec![GmailMove { message: three, id: gmail_id(3), category: GmailCategory::Updates }];
    said(&mut s, refused(account, no.clone(), 0));
    said(&mut s, refused(account, no.clone(), 0));
    // The third run in a row: given up, where Gmail has it, said once, nothing queued.
    let lines = said(&mut s, refused(account, no.clone(), 0));
    assert!(lines.iter().any(|l| l == "Gmail wouldn't move 1 message; it stays where Gmail has it"), "{lines:?}");
    let m = by_uid(&s, account, 3);
    assert_eq!((m.gmail_category, m.gmail_synced, m.gmail_refusals), (Some(GmailCategory::Social), Some(GmailCategory::Social), 0));
    assert!(moves(&s, account).is_empty());
    // Not said again: there is no move left to refuse.
    assert!(said(&mut s, refused(account, no, 0)).is_empty());
    // Gmail taking a move clears the count.
    s.run(ID, &json!({"ids": [three], "category": "primary"})).unwrap();
    let primary = vec![GmailMove { message: three, id: gmail_id(3), category: GmailCategory::Primary }];
    said(&mut s, refused(account, primary.clone(), 0));
    assert_eq!(by_uid(&s, account, 3).gmail_refusals, 1);
    apply_sync(&mut s, result(account, Vec::new(), primary)).unwrap();
    assert_eq!(by_uid(&s, account, 3).gmail_refusals, 0);
}

#[test]
fn refusals_count_by_gmail_message_and_only_when_the_move_was_tried() {
    let (mut s, account, inbox) = sorted_inbox(true);
    let mut copy = by_uid(&s, account, 3).clone();
    (copy.id, copy.uid, copy.message_id) = (0, 30, "<copy@sender.example>".into());
    let copy = s.mailbox.add_message(copy).unwrap();
    let three = id_of(&s, account, 3);
    s.run(ID, &json!({"ids": [three], "category": "forums"})).unwrap();
    let no: Vec<GmailMove> = [three, copy].map(|message| GmailMove { message, id: gmail_id(3), category: GmailCategory::Forums }).into();
    // Two copies refused: one message of Gmail's.
    let lines = said(&mut s, refused(account, no.clone(), 0));
    assert!(lines.iter().any(|l| l.contains("Gmail refused to move 1 message ")), "{lines:?}");
    // A run that didn't get to try it (it read the Inbox, Gmail still says Social): no change.
    apply_sync(&mut s, result(account, vec![inbox_delta(inbox, Vec::new(), vec![sorted(3, GmailCategory::Social)])], Vec::new())).unwrap();
    assert_eq!(by_uid(&s, account, 3).gmail_refusals, 1);
    said(&mut s, refused(account, no.clone(), 0));
    let lines = said(&mut s, refused(account, no, 0));
    assert!(lines.iter().any(|l| l == "Gmail wouldn't move 1 message; it stays where Gmail has it"), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("refused to move")), "{lines:?}");
}

#[test]
fn refusals_go_back_to_nothing_whenever_no_move_is_waiting() {
    let (mut s, account, inbox) = sorted_inbox(true);
    let three = id_of(&s, account, 3);
    let refuse = |s: &mut Session, category| {
        let no = vec![GmailMove { message: three, id: gmail_id(3), category }];
        said(s, refused(account, no, 0));
    };
    // Gmail comes to agree (moved there some other way): nothing waits, nothing counts.
    s.run(ID, &json!({"ids": [three], "category": "forums"})).unwrap();
    refuse(&mut s, GmailCategory::Forums);
    assert_eq!(by_uid(&s, account, 3).gmail_refusals, 1);
    apply_sync(&mut s, result(account, vec![inbox_delta(inbox, Vec::new(), vec![sorted(3, GmailCategory::Forums)])], Vec::new())).unwrap();
    let m = by_uid(&s, account, 3);
    assert_eq!((m.gmail_move_waiting(), m.gmail_refusals), (None, 0));
    // Moves switched off, so Gmail's word wins: likewise.
    s.run(ID, &json!({"ids": [three], "category": "updates"})).unwrap();
    refuse(&mut s, GmailCategory::Updates);
    s.gmail_category_moves = false;
    apply_sync(&mut s, result(account, vec![inbox_delta(inbox, Vec::new(), vec![sorted(3, GmailCategory::Forums)])], Vec::new())).unwrap();
    let m = by_uid(&s, account, 3);
    assert_eq!((m.gmail_category, m.gmail_refusals), (Some(GmailCategory::Forums), 0));
    s.gmail_category_moves = true;
    // Undo leaving nothing waiting.
    s.run(ID, &json!({"ids": [three], "category": "primary"})).unwrap();
    refuse(&mut s, GmailCategory::Primary);
    assert_eq!(by_uid(&s, account, 3).gmail_refusals, 1);
    s.run("edit.undo", &json!({})).unwrap();
    let m = by_uid(&s, account, 3);
    assert_eq!((m.gmail_category, m.gmail_move_waiting(), m.gmail_refusals), (Some(GmailCategory::Forums), None, 0));
}
