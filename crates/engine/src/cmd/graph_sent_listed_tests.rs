// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! (The fork, #153.) What Sent Items lists under a new id before the draft sent is known to have left
//! Drafts is no message of its own meanwhile: it becomes that draft's, or one of its own, or goes.

use mailcraft_model::sync::ReadState;

use super::*;

/// A page of Drafts, with nothing in it and more to come.
fn drafts_go_on(afresh: bool) -> MessagePage {
    MessagePage { folder: "FD".into(), link: "https://graph.example/n".into(), afresh, ..Default::default() }
}

fn drafts_end() -> MessagePage {
    MessagePage { folder: "FD".into(), link: "https://graph.example/d".into(), caught_up: true, ..Default::default() }
}

/// A page that says nothing.
fn nothing() -> MessagePage {
    MessagePage { folder: "FI".into(), ..Default::default() }
}

/// A draft sent, moved and marked, with Drafts read in part, and its copy listed in Sent Items since.
fn held(afresh: bool) -> (Session, Id, Id) {
    let (mut s, account, id) = moved_and_marked(Way::Now);
    run(&mut s, account, 60, &[drafts_go_on(afresh), listed("FS", "AAkS9", false)], false);
    assert_eq!((in_sent(&s, account).len(), s.mailbox.messages.len(), s.mailbox.sent_listings.len()), (0, 1, 1));
    (s, account, id)
}

/// Whichever way it is known to have left, the draft is the message listed, with its marks and with what
/// was done to it meanwhile: a reminder, a to-do, a reply being written, a step that is then undone.
#[test]
fn the_draft_takes_over_what_was_held_back_once_it_is_known_to_have_left() {
    for way in ["listed afresh", "removed", "not found", "not found before"] {
        for saved in [false, true] {
            let why = format!("{way}, saved {saved}");
            let (mut s, account, id) = if way == "not found before" { moved_and_marked(Way::Now) } else { held(way == "listed afresh") };
            let at = s.run("mail.reminder", &json!({"ids": [id], "days": 1})).unwrap()["at"].as_i64();
            let task = s.run("tasks.fromMessage", &json!({"id": id})).unwrap()["id"].as_u64().unwrap();
            s.run("mail.pin", &json!({"ids": [id], "value": true})).unwrap();
            s.run("mail.reply", &json!({"id": id})).unwrap();
            if saved {
                saved_and_read(&mut s);
            }
            let not_found = |s: &mut Session| answered(s, account, |c| matches!(c, MessageChange::Move { .. }), MessageOutcome::Gone, None);
            match way {
                "listed afresh" => run(&mut s, account, 120, &[drafts_end()], true),
                "removed" => run(&mut s, account, 120, &[left("AAkD1")], true),
                "not found" => {
                    assert!(not_found(&mut s).is_empty(), "{why}");
                    run(&mut s, account, 120, &[nothing()], true);
                }
                _ => {
                    not_found(&mut s);
                    run(&mut s, account, 120, &[drafts_go_on(false), listed("FS", "AAkS9", false)], true);
                }
            }
            one_with_its_marks(&s, account, id, "AAkS9", &why);
            assert!(s.mailbox.sent_listings.is_empty(), "{why}");
            let m = s.mailbox.message(id).unwrap();
            assert_eq!((m.follow_up.map(|f| f.at), m.flag_due, m.pinned), (at, at, true), "{why}");
            assert_eq!(s.mailbox.tasks.values().find(|t| t.id == task).unwrap().message, Some(id), "{why}");
            assert_eq!(s.compose.take().unwrap().source, Some(id), "{why}");
            s.run("edit.undo", &json!({})).unwrap();
            assert!(!s.mailbox.message(id).unwrap().pinned, "{why}");
            one_with_its_marks(&s, account, id, "AAkS9", &why);
        }
    }
}

/// It is a message of its own when it isn't the draft's, may be another's, or can't be told in time; and
/// none once the server says that it is gone or lists it elsewhere.
#[test]
fn what_was_held_back_and_is_not_the_drafts_is_a_message_of_its_own() {
    // (How many there are in Sent Items then, and in all, with the draft.)
    for (case, sent, all) in [
        ("still in drafts", 1, 2),
        ("two listings", 2, 3),
        ("deleted", 1, 1),
        ("moved away", 1, 2),
        ("too late", 1, 2),
        ("removed", 0, 1),
        ("listed afresh", 0, 1),
        ("listed elsewhere", 0, 2),
    ] {
        let (mut s, account, id) = held(false);
        saved_and_read(&mut s);
        let after = if case == "too late" { 60 + SENT_LISTED_WITHIN } else { 120 };
        let page = match case {
            "still in drafts" => drafts_end(),
            "two listings" => listed("FS", "AAkS8", false),
            "deleted" => {
                act(&mut s, account, id, "delete");
                nothing()
            }
            "moved away" => {
                act(&mut s, account, id, "away");
                nothing()
            }
            "too late" => {
                run(&mut s, account, 59 + SENT_LISTED_WITHIN, &[nothing()], false);
                assert_eq!(s.mailbox.sent_listings.len(), 1, "{case}: not yet");
                nothing()
            }
            "removed" => MessagePage { folder: "FS".into(), removed: vec!["AAkS9".into()], ..Default::default() },
            "listed afresh" => MessagePage { folder: "FS".into(), afresh: true, ..Default::default() },
            _ => listed("FI", "AAkS9", false),
        };
        run(&mut s, account, after, &[page], false);
        assert!(s.mailbox.sent_listings.is_empty(), "{case}");
        let there = in_sent(&s, account);
        assert_eq!((there.len(), s.mailbox.messages.len()), (sent, all), "{case}: {there:?}");
        assert!(there.iter().all(|(other, _)| *other != id), "{case}: {there:?}");
        if let Some(m) = s.mailbox.message(id) {
            assert_eq!((m.flag, m.categories.len()), (FlagStatus::Flagged, 1), "{case}");
        }
    }

    // Two drafts sent have the Message-ID: nothing is held back.
    let (mut s, account, _) = just_sent(Way::Now);
    let two = send(&mut s, account, "AAkD2", Way::Now);
    act(&mut s, account, two, "move");
    run(&mut s, account, 60, &[drafts_go_on(true), listed("FS", "AAkS9", false)], false);
    assert!(s.mailbox.sent_listings.is_empty() && in_sent(&s, account).iter().any(|(_, server)| server == "AAkS9"));
}

/// Listed again, or its read state said, meanwhile: the last word counts, and it waits no longer for it.
#[test]
fn the_last_listing_of_what_is_held_back_counts() {
    let (mut s, account, id) = held(true);
    let mut again = listed("FS", "AAkS9", false);
    again.messages[0].server.importance = Importance::High;
    run(&mut s, account, 120, &[again], false);
    let read = MessagePage { folder: "FS".into(), read: vec![ReadState { id: "AAkS9".into(), read: false }], ..Default::default() };
    run(&mut s, account, 180, &[read], false);
    assert_eq!(s.mailbox.sent_listings.iter().map(|held| held.since).collect::<Vec<_>>(), [T + 60]);
    run(&mut s, account, 240, &[drafts_end()], true);
    let m = s.mailbox.message(id).unwrap();
    assert_eq!((m.importance, m.read, in_sent(&s, account).len()), (Importance::High, false, 1));
}

/// Opened from a search of the server, held back or not listed yet, it is the draft sent.
#[test]
fn a_search_of_the_server_opens_the_draft_sent_and_no_second_one() {
    for listed_yet in [false, true] {
        let (mut s, account, id) = if listed_yet { held(true) } else { moved_and_marked(Way::Now) };
        let folder = s.mailbox.folder_of_kind(account, FolderKind::Sent).unwrap();
        s.view.search = "Figures".into();
        crate::cmd::search_server::current(&mut s);
        let found = there("FS", "AAkS9", false);
        s.server_search.results.push(crate::cmd::search_server::ServerResult { account, folder, found, opened: None });
        assert_eq!(crate::cmd::search_server::open(&mut s, 0).unwrap(), id);
        assert_eq!(s.mailbox.messages.len(), 1);
    }
}

/// It goes with its account, an undo leaves it alone, and a mailbox from before, or with one that can't
/// be read, opens.
#[test]
fn what_is_held_back_goes_with_its_account_and_is_no_step_to_undo() {
    let (mut s, account, id) = moved_and_marked(Way::Now);
    assert!(serde_json::to_value(&s.mailbox).unwrap().get("sentListings").is_none());
    s.run("mail.pin", &json!({"ids": [id], "value": true})).unwrap();
    run(&mut s, account, 60, &[drafts_go_on(true), listed("FS", "AAkS9", false)], false);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!((s.mailbox.sent_listings.len(), s.mailbox.message(id).unwrap().pinned), (1, false));

    let mut written = serde_json::to_value(&s.mailbox).unwrap();
    let one = written["sentListings"][0].clone();
    written["sentListings"] = json!([7, {"account": account, "listed": 7}, one]);
    let read: Mailbox = serde_json::from_value(written).unwrap();
    assert_eq!(read.sent_listings, s.mailbox.sent_listings);

    s.mailbox.remove_account(account).unwrap();
    assert!(s.mailbox.sent_listings.is_empty());
}
