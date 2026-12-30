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

/// The hits of a search of the server, by their ids, all in Sent Items with the Message-ID of the draft.
fn search_finds(s: &mut Session, account: Id, ids: &[&str]) {
    use crate::cmd::search_server::{ServerResult, current};
    let folder = s.mailbox.folder_of_kind(account, FolderKind::Sent).unwrap();
    s.view.search = "Figures".into();
    current(s);
    s.server_search.results = ids.iter().map(|id| ServerResult { account, folder, found: there("FS", id, false), opened: None }).collect();
}

/// The hit at `at` isn't opened, and nothing changes by that.
fn refused(s: &mut Session, at: usize, why: &str) {
    let (mailbox, selected) = (s.mailbox.clone(), s.sel.messages.clone());
    assert!(s.run("search.openServerResult", &json!({"index": at})).is_err(), "{why}");
    assert!(s.mailbox == mailbox && s.sel.messages == selected && s.server_search.results[at].opened.is_none(), "{why}");
}

fn opened(s: &mut Session, at: usize) -> (Id, String) {
    let id = s.run("search.openServerResult", &json!({"index": at})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(s.sel.messages, [id]);
    (id, s.mailbox.message(id).unwrap().server.as_ref().unwrap().id.clone())
}

/// #167: a hit that may be the copy of the draft sent isn't opened while that is found out, listed yet or
/// not. Then it opens as the message of its own id, and what is done to it is done to that one.
#[test]
fn a_hit_of_a_search_opens_only_as_the_message_of_its_own_id() {
    for listed_yet in [false, true] {
        let (mut s, account, id) = if listed_yet { held(false) } else { moved_and_marked(Way::Now) };
        search_finds(&mut s, account, &["AAkS9", "AAkS8"]);
        s.sel.messages = vec![id];
        for at in [0, 1] {
            refused(&mut s, at, &format!("listed yet {listed_yet}, hit {at}"));
        }
        if !listed_yet {
            run(&mut s, account, 60, &[drafts_go_on(false), listed("FS", "AAkS9", false)], false);
            refused(&mut s, 0, "held back since");
        }
        // Drafts still has the original.
        run(&mut s, account, 120, &[drafts_end()], false);
        let (own, server) = opened(&mut s, 0);
        assert!(own != id && server == "AAkS9");
        s.run("mail.deletePermanently", &json!({"ids": [own]})).unwrap();
        let ups = state(&s, account).1;
        assert!(ups.contains(&"delete AAkS9".to_string()) && !ups.contains(&"delete AAkD1".to_string()), "{ups:?}");
        assert!(s.mailbox.message(id).is_some());
    }

    // The draft's own after all: the hit is that message by the id it has now, and not before.
    let (mut s, account, id) = held(true);
    search_finds(&mut s, account, &["AAkS9"]);
    refused(&mut s, 0, "held back");
    run(&mut s, account, 120, &[drafts_end()], true);
    assert_eq!(opened(&mut s, 0), (id, "AAkS9".to_string()));
}

/// #167: once the wait is over, two hits with one Message-ID each open as their own, a second time too.
#[test]
fn hits_of_a_search_open_once_the_wait_is_over() {
    for listed_yet in [false, true] {
        let (mut s, account, id) = if listed_yet { held(false) } else { moved_and_marked(Way::Now) };
        search_finds(&mut s, account, &["AAkS9", "AAkS8"]);
        for held in &mut s.mailbox.sent_listings {
            held.since = T - SENT_LISTED_WITHIN;
        }
        for hit in &mut s.server_search.results {
            hit.found.received = T - SENT_LISTED_WITHIN + 1;
        }
        refused(&mut s, 1, "not yet");
        for hit in &mut s.server_search.results {
            hit.found.received = T - SENT_LISTED_WITHIN;
        }
        for _ in 0..2 {
            let (one, two) = (opened(&mut s, 0), opened(&mut s, 1));
            assert_eq!((one.1.as_str(), two.1.as_str()), ("AAkS9", "AAkS8"), "listed yet {listed_yet}");
            assert!(one.0 != id && two.0 != id && one.0 != two.0);
        }
        // (What was held back of the one opened makes no second one of it.)
        run(&mut s, account, 60, &[nothing()], false);
        assert_eq!((s.mailbox.messages.len(), s.mailbox.sent_listings.len()), (3, 0));
    }
}

/// #165: a reply to the message settled names it as the server has it, and marks it once it is sent.
#[test]
fn a_reply_to_the_settled_message_names_the_one_the_server_has() {
    let (mut s, account, id) = held(true);
    run(&mut s, account, 120, &[drafts_end()], true);
    let mime = format!("Message-ID: <{MID}>\r\nSubject: Figures\r\n\r\nAs it was sent.\r\n");
    assert_eq!(take_fetched_as(&mut s.mailbox, &mut ServerIndex::default(), account, "AAkS9", mime.as_bytes()), Some(id));
    s.run("mail.reply", &json!({"id": id})).unwrap();
    s.run("compose.set", &json!({"to": "kit@example.org"})).unwrap();
    let reply = s.run("compose.send", &json!({"confirmed": true})).unwrap()["id"].as_u64().unwrap();
    let m = s.mailbox.message(reply).unwrap();
    assert_eq!((m.in_reply_to.as_str(), m.references.last().map(String::as_str)), (MID, Some(MID)));
    assert!(!s.mailbox.message(id).unwrap().answered);
    super::super::super::super::graph_send::send_done(
        &mut s.mailbox,
        account,
        &answer(reply, "AAkR1", Way::Before),
        mailcraft_i18n::Lang::English,
        &mut Vec::new(),
    );
    assert!(s.mailbox.message(id).unwrap().answered);
}

/// #168: a category renamed or removed on the list meanwhile is so on the message it becomes, the draft or
/// one of its own, and that goes up; listed again with the old name or not, and not once it is undone.
#[test]
fn a_category_renamed_or_removed_meanwhile_is_so_on_what_was_held_back() {
    let blue = "Blue category".to_string();
    for (command, params, left) in [
        ("category.rename", json!({"from": "Blue category", "to": "Sky"}), Some("Sky")),
        ("category.rename", json!({"from": "Blue category", "to": "BLUE category"}), Some("BLUE category")),
        ("category.remove", json!({"name": "Blue category"}), None),
    ] {
        for (takes_over, again, undone) in (0..8).map(|n| (n & 1 == 0, n & 2 == 0, n & 4 == 0)) {
            let why = format!("{command} {left:?} takes over {takes_over} again {again} undone {undone}");
            let (mut s, account, id) = moved_and_marked(Way::Now);
            let mut copy = listed("FS", "AAkS9", false);
            copy.messages[0].server.categories = vec![blue.clone()];
            run(&mut s, account, 60, &[drafts_go_on(takes_over), copy.clone()], false);
            s.run(command, &params).unwrap();
            if undone {
                s.run("edit.undo", &json!({})).unwrap();
            }
            saved_and_read(&mut s);
            if again {
                copy.messages[0].server.importance = Importance::High;
                run(&mut s, account, 120, &[copy], false);
            }
            assert_eq!(s.mailbox.sent_listings.len(), 1, "{why}");
            run(&mut s, account, 180, &[drafts_end()], false);

            let [(of, _)] = in_sent(&s, account)[..] else { panic!("{why}") };
            assert_eq!(of == id, takes_over, "{why}");
            let m = s.mailbox.message(of).unwrap();
            // (The draft has one of its own beside it.)
            let here: Vec<&str> = m.categories.iter().map(String::as_str).filter(|c| *c != "Red category").collect();
            assert_eq!(here, if undone { Some(blue.as_str()) } else { left }.into_iter().collect::<Vec<_>>(), "{why}");
            assert_eq!(m.server.as_ref().unwrap().categories, std::slice::from_ref(&blue), "{why}: as the server said");
            let ups = super::super::super::super::graph_up::message_changes(&s, account, 100).0;
            let up = ups.into_iter().find_map(|c| match c {
                MessageChange::Update { message, categories: Some(up), .. } if message == of => Some((up.synced, up.here)),
                _ => None,
            });
            // (Another spelling alone is no change to its server.)
            let same = !takes_over && (undone || left == Some("BLUE category"));
            assert_eq!(up, (!same).then(|| (vec![blue.clone()], m.categories.clone())), "{why}");
        }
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
