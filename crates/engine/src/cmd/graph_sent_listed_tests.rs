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
            for (step, pinned) in [("edit.undo", false), ("edit.redo", true)] {
                s.run(step, &json!({})).unwrap();
                assert_eq!(s.mailbox.message(id).unwrap().pinned, pinned, "{why}");
                assert_eq!(s.mailbox.tasks.values().find(|t| t.id == task).unwrap().message, Some(id), "{why}");
                one_with_its_marks(&s, account, id, "AAkS9", &why);
            }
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
            "listed afresh" => MessagePage { folder: "FS".into(), afresh: true, caught_up: true, ..Default::default() },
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
/// (It looks everywhere, as one that finds them there does: what is opened is selected in its list.)
fn search_finds(s: &mut Session, account: Id, ids: &[&str]) {
    use crate::cmd::search_server::{ServerResult, current};
    let folder = s.mailbox.folder_of_kind(account, FolderKind::Sent).unwrap();
    s.run("view.search", &json!({"query": "Figures", "scope": "everywhere"})).unwrap();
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

/// #153: while a listing of Drafts afresh is under way the copy waits for its end, however late that is, and
/// a hit of a search makes no message of it before either. Then it is the draft's, which keeps its id, its
/// marks and its task through the whole run, or a message of its own if Drafts has the draft still.
#[test]
fn what_is_held_back_waits_for_the_end_of_a_listing_of_drafts_afresh_under_way() {
    for still_there in [false, true] {
        for cut_off in [false, true] {
            let why = format!("still there {still_there}, cut off {cut_off}");
            let (mut s, account, id) = held(true);
            let task = s.run("tasks.fromMessage", &json!({"id": id})).unwrap()["id"].as_u64().unwrap();
            saved_and_read(&mut s);
            search_finds(&mut s, account, &["AAkS9"]);
            s.server_search.results[0].found.received = T - SENT_LISTED_WITHIN;
            s.mailbox.sent_listings[0].since = T - SENT_LISTED_WITHIN;
            refused(&mut s, 0, &why);
            let after = 60 + SENT_LISTED_WITHIN;
            if cut_off {
                run(&mut s, account, after, &[nothing()], false);
                assert_eq!(s.mailbox.sent_listings.len(), 1, "{why}");
                refused(&mut s, 0, &why);
            }
            let end = if still_there { MessagePage { messages: listed("FD", "AAkD1", true).messages, ..drafts_end() } } else { drafts_end() };
            run(&mut s, account, after, &[nothing(), end], true);
            assert!(s.mailbox.sent_listings.is_empty(), "{why}");
            assert_eq!(s.mailbox.tasks.values().find(|t| t.id == task).unwrap().message, Some(id), "{why}");
            if still_there {
                let m = s.mailbox.message(id).unwrap();
                assert_eq!((m.flag, m.server.as_ref().unwrap().id.as_str()), (FlagStatus::Flagged, "AAkD1"), "{why}");
                let there = in_sent(&s, account);
                assert!(there.len() == 1 && there[0].0 != id && there[0].1 == "AAkS9" && s.mailbox.messages.len() == 2, "{why}: {there:?}");
            } else {
                one_with_its_marks(&s, account, id, "AAkS9", &why);
            }
        }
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

/// The Message-ID the draft was written with here.
const WRITTEN: &str = "AAkD1@here.example";

/// A reply to `id`, saved and closed.
fn reply_saved(s: &mut Session, id: Id) -> Id {
    s.run("mail.reply", &json!({"id": id})).unwrap();
    s.run("compose.set", &json!({"to": "kit@example.org"})).unwrap();
    let draft = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().unwrap();
    s.run("compose.close", &json!({})).unwrap();
    draft
}

/// The reply opened again and sent, its answer taken in: the message as it went.
fn reply_sent(s: &mut Session, account: Id, draft: Id) -> Message {
    s.run("mail.editDraft", &json!({"id": draft})).unwrap();
    let reply = s.run("compose.send", &json!({"confirmed": true})).unwrap()["id"].as_u64().unwrap();
    let went = s.mailbox.message(reply).unwrap().clone();
    super::super::super::super::graph_send::send_done(
        &mut s.mailbox,
        account,
        &answer(reply, "AAkR1", Way::Before),
        mailcraft_i18n::Lang::English,
        &mut Vec::new(),
    );
    went
}

/// #178: a reply to a message just sent, saved and opened again, names it as everybody else has it, whether
/// Sent Items listed it meanwhile or not, and marks it once it is sent.
#[test]
fn a_reply_saved_before_sent_items_lists_the_original_names_and_marks_it() {
    for settled_first in [true, false] {
        let (mut s, account, id) = just_sent(Way::Now);
        let m = s.mailbox.message(id).unwrap();
        assert_eq!((m.message_id.as_str(), m.written_id.as_str()), (MID, WRITTEN));
        let draft = reply_saved(&mut s, id);
        let settle = |s: &mut Session| run(s, account, 60, &[left("AAkD1"), listed("FS", "AAkS9", false)], true);
        if settled_first {
            settle(&mut s);
            assert_eq!(s.mailbox.message(id).unwrap().message_id, MID);
        }
        saved_and_read(&mut s);
        let m = reply_sent(&mut s, account, draft);
        assert_eq!((m.in_reply_to.as_str(), m.references.last().map(String::as_str)), (MID, Some(MID)), "settled first {settled_first}");
        assert!(s.mailbox.message(id).unwrap().answered, "settled first {settled_first}");
        if !settled_first {
            settle(&mut s);
        }
        let m = s.mailbox.message(id).unwrap();
        assert_eq!((m.answered, m.message_id.as_str()), (true, MID), "settled first {settled_first}");
    }
}

/// #181: a reply saved marks the original, and is of its conversation, wherever the wait for Sent Items ends:
/// listed under the id it had, moved out for good, or listed elsewhere while it was moved away. So does one
/// saved by an earlier version, which named the original as it was written.
#[test]
fn a_reply_saved_before_the_wait_ends_marks_the_original_whichever_way_it_ends() {
    for case in ["same id", "moved out", "listed elsewhere", "an earlier version"] {
        let (mut s, account, id) = just_sent(Way::Now);
        if case == "an earlier version" {
            let m = s.mailbox.message_mut(id).unwrap();
            (m.message_id, m.written_id) = (WRITTEN.into(), String::new());
        }
        let draft = reply_saved(&mut s, id);
        saved_and_read(&mut s);
        match case {
            "moved out" => {
                act(&mut s, account, id, "away");
                let change = MessageChange::MovedOut { message: id, id: "AAkD1".into(), purge: false };
                let done = MessageChangeDone { change, outcome: MessageOutcome::Gone, there: None };
                assert!(message_done(&mut s.mailbox, account, &done, &mut Refusals::default(), T));
                assert!(s.mailbox.message(id).unwrap().moving_out.is_none());
            }
            "listed elsewhere" => {
                act(&mut s, account, id, "away");
                run(&mut s, account, 60, &[listed("FI", "AAkD1", false)], true);
                assert!(s.mailbox.message(id).unwrap().moving_out.as_ref().unwrap().filing.is_none());
            }
            _ => {
                run(&mut s, account, 60, &[listed("FS", "AAkD1", false)], true);
                assert!(s.mailbox.message(id).unwrap().server.as_ref().unwrap().filing.is_none(), "{case}");
            }
        }
        saved_and_read(&mut s);
        let reply = reply_sent(&mut s, account, draft);
        let original = s.mailbox.message(id).unwrap();
        assert_eq!((original.answered, original.message_id.as_str(), original.written_id.as_str()), (true, MID, WRITTEN), "{case}");
        assert_eq!(reply.in_reply_to, if case == "an earlier version" { WRITTEN } else { MID }, "{case}");
        // (As in one account, the conversations of which are its own.)
        let original = Message { account, ..original.clone() };
        assert_eq!(mailcraft_model::ThreadIndex::build([&original, &reply]).members(id), [id, reply.id], "{case}");
    }
}

/// A message just sent with a file, whole here with the bytes it was.
fn with_file() -> (Session, Id, Id) {
    let (mut s, account, id) = just_sent(Way::Now);
    let m = s.mailbox.message_mut(id).unwrap();
    m.attachments = vec![mailcraft_model::Attachment { name: "a.pdf".into(), data: std::sync::Arc::new(vec![1, 2, 3]), ..Default::default() }];
    m.original = mailcraft_model::Original::new(b"As it was sent, with a.pdf".to_vec());
    (s, account, id)
}

fn remove_file(s: &mut Session, id: Id) {
    s.run("mail.removeAttachment", &json!({"id": id, "index": 0})).unwrap();
}

/// The file is gone from `id`, for good: nothing is to be fetched that would bring it back.
fn without_file(s: &Session, id: Id, why: &str) {
    let m = s.mailbox.message(id).unwrap();
    assert_eq!((m.attachments.len(), m.has_original(), m.parts_removed, m.refresh_wanted, m.stale), (0, false, true, false, false), "{why}");
    // (One asked for the bytes it came as alone waits for them, and takes no file with them.)
    assert!(!m.unfetched || m.original_wanted, "{why}");
}

/// `id` is asked for: anew, being whole here, or as one of which only a preview is.
fn asked_for(s: &Session, id: Id, whole: bool, why: &str) {
    let m = s.mailbox.message(id).unwrap();
    assert_eq!((m.refresh_wanted, m.unfetched), (whole, !whole), "{why}");
}

/// `id` is whole here, and nothing asks for it: it is moved away (#190).
fn asked_no_more(s: &Session, id: Id, why: &str) {
    let m = s.mailbox.message(id).unwrap();
    assert_eq!((m.refresh_wanted, m.unfetched), (false, false), "{why}");
}

/// `account` is made local, as Account Settings does it: which takes only an account with an address, and
/// that of [`start`] has a name in its place.
fn made_local(s: &mut Session, account: Id) {
    let a = s.mailbox.account_mut(account).unwrap();
    if !a.address().is_valid() {
        a.email = "avery@mail.example".into();
    }
    s.run("account.edit", &json!({"id": account, "kind": "local"})).unwrap();
    assert_eq!(s.mailbox.account(account).unwrap().kind, AccountKind::Local);
}

/// #179, #182: a file removed from a message just sent stays removed when its server files the message under
/// another id, whatever became of it meanwhile; and it can be, though no server is to list the message any more.
#[test]
fn a_file_removed_from_a_message_just_sent_stays_removed() {
    for case in ["at once", "moved away", "local", "local, of a shared mailbox"] {
        let (mut s, account, id) = with_file();
        match case {
            "at once" => remove_file(&mut s, id),
            "moved away" => {
                act(&mut s, account, id, "away");
                remove_file(&mut s, id);
                act(&mut s, account, id, "move");
            }
            _ => {
                let mut leaves = account;
                if case != "local" {
                    let owner = mailcraft_model::Account { email: "kim@mail.example".into(), kind: AccountKind::Microsoft, ..Default::default() };
                    leaves = s.mailbox.add_account(owner);
                    s.mailbox.account_mut(account).unwrap().shared_of = Some(leaves);
                }
                made_local(&mut s, leaves);
                remove_file(&mut s, id);
                without_file(&s, id, case);
                // Read from its server again.
                s.mailbox.account_mut(leaves).unwrap().kind = AccountKind::Microsoft;
            }
        }
        saved_and_read(&mut s);
        run(&mut s, account, 60, &[left("AAkD1"), listed("FS", "AAkS9", false)], true);
        without_file(&s, id, case);
        assert_eq!(s.mailbox.message(id).unwrap().server.as_ref().unwrap().id, "AAkS9", "{case}");
    }
}

/// #182: its account made local before the new copy of a message sent is fetched, or as it is taken over by
/// that very step, or while only the bytes it came as are asked for: what is whole here is so, and its file
/// can be removed. One that never was downloaded isn't, and waits still.
#[test]
fn a_message_whole_here_is_so_once_its_account_is_made_local() {
    for case in ["listed", "taken over as it leaves", "moved away", "original asked for", "never downloaded"] {
        for shared in [false, true] {
            let why = format!("{case}, shared {shared}");
            let (mut s, account, id) = with_file();
            s.mailbox.message_mut(id).unwrap().unfetched = case == "never downloaded";
            let mut other = MessagePage { afresh: true, link: "https://graph.example/s".into(), ..listed("FS", "AAkS7", false) };
            other.messages[0].message_id = "<other@mail.example>".into();
            match case {
                "original asked for" => {
                    crate::cmd::mail::check_again::ask(Some(AccountKind::Microsoft), s.mailbox.message_mut(id).unwrap());
                }
                "taken over as it leaves" => {
                    run(&mut s, account, 60, &[drafts_go_on(true), listed("FS", "AAkS9", false), other, drafts_end()], false);
                    assert_eq!((s.mailbox.sent_listings.len(), s.mailbox.message(id).unwrap().unfetched), (1, false), "{why}");
                }
                _ => run(&mut s, account, 60, &[drafts_go_on(true), listed("FS", "AAkS9", false), drafts_end()], false),
            }
            if case == "moved away" {
                act(&mut s, account, id, "away");
                asked_no_more(&s, id, &why);
            } else if !matches!(case, "taken over as it leaves" | "original asked for") {
                asked_for(&s, id, case != "never downloaded", &why);
            }
            saved_and_read(&mut s);
            let mut leaves = account;
            if shared {
                let owner = mailcraft_model::Account { email: "kim@mail.example".into(), kind: AccountKind::Microsoft, ..Default::default() };
                leaves = s.mailbox.add_account(owner);
                s.mailbox.account_mut(account).unwrap().shared_of = Some(leaves);
            }
            made_local(&mut s, leaves);
            saved_and_read(&mut s);
            assert!(s.mailbox.sent_listings.is_empty(), "{why}");
            let m = s.mailbox.message(id).unwrap();
            assert_eq!((m.attachments.len(), m.has_original()), (1, true), "{why}");
            if case == "never downloaded" {
                waits_still(&mut s, id, &why);
                continue;
            }
            assert_eq!(m.only_a_part_here(), case == "original asked for", "{why}");
            remove_file(&mut s, id);
            saved_and_read(&mut s);
            without_file(&s, id, &why);
        }
    }
}

/// #179: so does one removed while the message is moved away and a listing of Drafts afresh hasn't had its
/// original yet, which a later page then has.
#[test]
fn a_file_removed_before_the_original_turns_up_again_stays_removed() {
    let (mut s, account, id) = with_file();
    act(&mut s, account, id, "away");
    let out = |s: &Session| s.mailbox.message(id).unwrap().moving_out.as_ref().map(|out| (out.left, out.listing));
    run(&mut s, account, 60, &[drafts_go_on(true)], false);
    assert_eq!(out(&s), Some((true, true)));
    remove_file(&mut s, id);
    run(&mut s, account, 120, &[listed("FD", "AAkD1", true)], false);
    assert_eq!(out(&s), Some((false, false)));
    act(&mut s, account, id, "move");
    run(&mut s, account, 180, &[left("AAkD1"), listed("FS", "AAkS9", false)], true);
    without_file(&s, id, "listed under another id");
    assert_eq!(s.mailbox.message(id).unwrap().server.as_ref().unwrap().id, "AAkS9");
}

/// The files of `id`, the bytes it came as, and whether a part of it was removed here.
type Files = (Vec<mailcraft_model::Attachment>, Option<Vec<u8>>, bool);

fn files(s: &Session, id: Id) -> Files {
    let m = s.mailbox.message(id).unwrap();
    (m.attachments.clone(), m.original_bytes().map(<[u8]>::to_vec), m.parts_removed)
}

fn step(s: &mut Session, command: &str) {
    s.run(command, &json!({})).unwrap();
}

/// Why Check again has nothing to do for `id`.
fn not_checked(s: &mut Session, id: Id) -> String {
    s.run("mail.checkAgain", &json!({"id": id})).unwrap_err().to_string()
}

/// #184: Undo of a removed file gives back the very file and the bytes the message came as, and Redo takes
/// both away again: of two files of one name and size the one that was removed (#191), be they in memory or
/// kept on disk.
#[test]
fn a_removed_file_undone_brings_back_the_bytes_the_message_came_as() {
    let kinds = [AccountKind::Microsoft, AccountKind::Imap, AccountKind::Local];
    let cases = kinds.into_iter().flat_map(|kind| [(kind, 0, false), (kind, 1, false), (kind, 0, true), (kind, 1, true)]);
    for (kind, index, on_disk) in cases {
        let why = format!("{kind:?}, file {index}, on disk {on_disk}");
        let (mut s, account, id) = with_file();
        s.mailbox.account_mut(account).unwrap().kind = kind;
        second_file(&mut s, id);
        if on_disk {
            put_on_disk(&mut s, id);
        }
        let was = files(&s, id);
        assert!(was.0.len() == 2 && was.0[0] != was.0[1] && was.1.is_some() && !was.2, "{why}");
        s.run("mail.removeAttachment", &json!({"id": id, "index": index})).unwrap();
        let without = files(&s, id);
        assert_eq!(without, (vec![was.0[1 - index].clone()], None, true), "{why}");
        assert!(not_checked(&mut s, id).contains("a part was removed"), "{why}");
        for _ in 0..2 {
            step(&mut s, "edit.undo");
            assert_eq!(files(&s, id), was, "{why}");
            assert!(not_checked(&mut s, id).contains("has the bytes it came as already"), "{why}");
            step(&mut s, "edit.redo");
            assert_eq!(files(&s, id), without, "{why}");
        }
    }
}

/// `id` has another file, of the name and size of its first.
fn second_file(s: &mut Session, id: Id) {
    let m = s.mailbox.message_mut(id).unwrap();
    let mut other = m.attachments[0].clone();
    other.data = std::sync::Arc::new(vec![4, 5, 6]);
    m.attachments.push(other);
}

/// The files of `id` are kept on disk and not read, as those of a stored message.
fn put_on_disk(s: &mut Session, id: Id) {
    for a in &mut s.mailbox.message_mut(id).unwrap().attachments {
        let sha256 = crate::store::Digest::of(&a.data).bytes();
        a.kept = Some(mailcraft_model::ContentRef { sha256, len: a.data.len() as u64 });
        a.data = Default::default();
    }
}

/// #191: the server gave another version of the message before Redo: without the removed file, with the other
/// one alone, or with the same files in another order, of which one shown in the text holds what the removed
/// one does. Redo is refused, and nothing changes.
#[test]
fn a_file_is_not_removed_again_from_another_version_of_the_message() {
    let file = |name: &str, mime: &str, cid: &str, data: &[u8]| mailcraft_model::Attachment {
        content_id: cid.into(),
        inline: !cid.is_empty(),
        ..mailcraft_model::Attachment::new(name, mime, data.to_vec())
    };
    let pdf = |data: &[u8]| file("a.pdf", "application/pdf", "", data);
    let (shown, logo) = (file("logo.png", "image/png", "logo", b"png"), file("logo.png", "image/png", "", b"png"));
    let cases = [
        ("gone", vec![pdf(b"abc")], 0, vec![]),
        ("the other one", vec![pdf(b"abc"), pdf(b"xyz")], 1, vec![pdf(b"abc")]),
        ("another order", vec![shown.clone(), logo.clone(), pdf(b"abc")], 1, vec![shown, pdf(b"abc"), logo]),
    ];
    for (case, had, index, has) in cases {
        for on_disk in [false, true] {
            let why = format!("{case}, on disk {on_disk}");
            let (mut s, account, id) = with_file();
            s.mailbox.message_mut(id).unwrap().attachments = had.clone();
            if on_disk {
                put_on_disk(&mut s, id);
            }
            run(&mut s, account, 60, &[left("AAkD1"), listed("FS", "AAkS9", false)], true);
            s.run("mail.removeAttachment", &json!({"id": id, "index": index})).unwrap();
            step(&mut s, "edit.undo");
            let m = s.mailbox.message_mut(id).unwrap();
            (m.unfetched, m.stale) = (true, true);
            let mime = with_parts(&has);
            assert_eq!(take_fetched_as(&mut s.mailbox, &mut ServerIndex::default(), account, "AAkS9", mime.as_bytes()), Some(id), "{why}");
            let came = |s: &Session| -> Vec<(String, String, Vec<u8>)> {
                let files = &s.mailbox.message(id).unwrap().attachments;
                files.iter().map(|a| (a.name.clone(), a.content_id.clone(), a.data.to_vec())).collect()
            };
            let expected: Vec<_> = has.iter().map(|a| (a.name.clone(), a.content_id.clone(), a.data.to_vec())).collect();
            assert_eq!(came(&s), expected, "{why}");
            let before = s.mailbox.clone();
            assert_eq!(s.run("edit.redo", &json!({})).unwrap_err().to_string(), "no such attachment", "{why}");
            assert!(s.mailbox == before, "{why}");
        }
    }
}

/// The message as its server has it, with `files`.
fn with_parts(files: &[mailcraft_model::Attachment]) -> String {
    let mut mime = format!(
        "Message-ID: <{MID}>\r\nSubject: Figures\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
         --b\r\nContent-Type: text/html\r\n\r\n<p>As it was sent. <img src=\"cid:logo\"></p>\r\n"
    );
    for a in files {
        let id = if a.inline { format!("Content-ID: <{}>\r\n", a.content_id) } else { String::new() };
        let shown = if a.inline { "inline" } else { "attachment" };
        let data = String::from_utf8_lossy(&a.data);
        mime += &format!("--b\r\nContent-Type: {}\r\n{id}Content-Disposition: {shown}; filename=\"{}\"\r\n\r\n{data}\r\n", a.mime, a.name);
    }
    mime + "--b--\r\n"
}

/// #184: listed under a new id between the two, the message is whole again and its new copy is asked for, as
/// if no file had been removed. Redo is refused while it is still to come, which would bring the file back, and
/// once it has come with another file of that name (#191).
#[test]
fn a_removed_file_undone_after_the_message_was_listed_asks_for_its_new_copy() {
    let (mut s, account, id) = with_file();
    let was = files(&s, id);
    remove_file(&mut s, id);
    run(&mut s, account, 60, &[left("AAkD1"), listed("FS", "AAkS9", false)], true);
    without_file(&s, id, "listed");
    step(&mut s, "edit.undo");
    assert_eq!(files(&s, id), was);
    asked_for(&s, id, true, "undone");
    assert_eq!(s.mailbox.message(id).unwrap().server.as_ref().unwrap().id, "AAkS9");

    s.mailbox.message_mut(id).unwrap().unfetched = true;
    let before = s.mailbox.clone();
    let said = s.run("edit.redo", &json!({})).unwrap_err().to_string();
    assert!(said.contains("waits to be downloaded") && s.mailbox == before, "{said}");

    assert_eq!(comes(&mut s, account), Some(id));
    let new = files(&s, id);
    assert!(new.0.len() == 1 && new.0 != was.0 && !new.2);
    assert_eq!(s.run("edit.redo", &json!({})).unwrap_err().to_string(), "no such attachment");
    assert_eq!(files(&s, id), new);
    assert!(s.mailbox.message(id).unwrap().body.text.contains("As it was sent."));
    asked_no_more(&s, id, "come");
}

/// #184: another version of the message came from its server since the file was removed, with its file: Undo
/// puts nothing of the earlier one over it.
#[test]
fn a_removed_file_undone_leaves_a_version_that_came_since() {
    let (mut s, account, id) = with_file();
    let was = files(&s, id);
    remove_file(&mut s, id);
    run(&mut s, account, 60, &[left("AAkD1"), listed("FS", "AAkS9", false)], true);
    let m = s.mailbox.message_mut(id).unwrap();
    (m.unfetched, m.stale) = (true, true);
    assert_eq!(comes(&mut s, account), Some(id));
    let now = s.mailbox.message(id).unwrap().clone();
    assert!(now.attachments.len() == 1 && files(&s, id).0 != was.0);
    step(&mut s, "edit.undo");
    assert_eq!(*s.mailbox.message(id).unwrap(), now);
}

/// What its server has of the message sent with a file.
fn as_filed() -> String {
    format!(
        "Message-ID: <{MID}>\r\nSubject: Figures\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
         --b\r\nContent-Type: text/plain\r\n\r\nAs it was sent.\r\n\
         --b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"a.pdf\"\r\n\r\nabc\r\n--b--\r\n"
    )
}

/// The answer to a fetch of its copy in Sent Items: the message it was taken for.
fn comes(s: &mut Session, account: Id) -> Option<Id> {
    take_fetched_as(&mut s.mailbox, &mut ServerIndex::default(), account, "AAkS9", as_filed().as_bytes())
}

/// One that never was downloaded waits: its file can't be removed yet, and nothing changes.
fn waits_still(s: &mut Session, id: Id, why: &str) {
    let before = s.mailbox.clone();
    let said = s.run("mail.removeAttachment", &json!({"id": id, "index": 0})).unwrap_err().to_string();
    assert!(said.contains("waits to be downloaded") && s.mailbox == before && s.mailbox.message(id).unwrap().unfetched, "{why}: {said}");
}

/// #179, #182: listed under another id with its file, the file is removed before that copy is fetched, or
/// after, and stays so when the answer comes late. Not that of one of which only a preview is here.
#[test]
fn a_file_of_a_message_sent_is_removed_while_its_new_copy_is_waited_for() {
    for away in [false, true] {
        for case in ["waiting", "fetched", "never downloaded"] {
            let why = format!("{case}, moved away {away}");
            let (mut s, account, id) = with_file();
            s.mailbox.message_mut(id).unwrap().unfetched = case == "never downloaded";
            run(&mut s, account, 60, &[left("AAkD1"), listed("FS", "AAkS9", false)], true);
            if away {
                act(&mut s, account, id, "away");
            }
            saved_and_read(&mut s);
            if away && case != "never downloaded" {
                asked_no_more(&s, id, &why);
            } else {
                asked_for(&s, id, case != "never downloaded", &why);
            }
            match case {
                "fetched" => assert_eq!(comes(&mut s, account), (!away).then_some(id), "{why}"),
                "never downloaded" => {
                    waits_still(&mut s, id, &why);
                    continue;
                }
                _ => {}
            }
            assert_eq!(s.mailbox.message(id).unwrap().attachments.len(), 1, "{why}");
            remove_file(&mut s, id);
            saved_and_read(&mut s);
            without_file(&s, id, &why);
            assert_eq!(comes(&mut s, account), None, "{why}");
            run(&mut s, account, 120, &[listed("FS", "AAkS9", false)], true);
            saved_and_read(&mut s);
            without_file(&s, id, &why);
        }
    }
}

/// #182: its new copy is larger than is taken here: what is whole here stays, and is asked for no more. One
/// that never was downloaded waits.
#[test]
fn a_message_whole_here_whose_new_copy_is_too_large_is_asked_for_no_more() {
    for away in [false, true] {
        for whole in [true, false] {
            let why = format!("whole {whole}, moved away {away}");
            let (mut s, account, id) = with_file();
            s.mailbox.message_mut(id).unwrap().unfetched = !whole;
            run(&mut s, account, 60, &[left("AAkD1"), listed("FS", "AAkS9", false)], true);
            if away {
                act(&mut s, account, id, "away");
            }
            let ids = vec!["AAkS9".to_string()];
            let result = mailcraft_model::sync::GraphFetchResult { account, failed: ids.clone(), too_large: ids, ..Default::default() };
            crate::cmd::graph_mail::apply_graph_fetch(&mut s, result).unwrap();
            saved_and_read(&mut s);
            if !whole {
                waits_still(&mut s, id, &why);
                continue;
            }
            let m = s.mailbox.message(id).unwrap();
            assert!(!m.only_a_part_here() && !m.refresh_wanted && m.has_original() && m.attachments.len() == 1, "{why}");
            assert!(super::super::super::super::graph_down::fetch_queue(&s.mailbox, account, 5, T).is_empty(), "{why}");
        }
    }
}

/// #187: its server lists it under a new id, and what is here is all of it: in Sent Items or moved away, it
/// is exported, saved, printed, moved to another account and read by a rule, before and after a refused
/// fetch. Then the server's copy comes, and takes its place; not that of one moved away, which stays (#190).
#[test]
fn a_message_whole_here_is_whole_while_its_new_copy_is_waited_for() {
    for (away, refused) in [(true, false), (true, true), (false, false), (false, true)] {
        let why = format!("moved away {away}, refused {refused}");
        let (mut s, account, id) = with_file();
        run(&mut s, account, 60, &[drafts_go_on(true), listed("FS", "AAkS9", false), drafts_end()], false);
        if away {
            act(&mut s, account, id, "away");
        }
        saved_and_read(&mut s);
        if refused {
            let result = mailcraft_model::sync::GraphFetchResult { account, failed: vec!["AAkS9".into()], ..Default::default() };
            crate::cmd::graph_mail::apply_graph_fetch(&mut s, result).unwrap();
            saved_and_read(&mut s);
        }
        if away {
            asked_no_more(&s, id, &why);
        } else {
            asked_for(&s, id, true, &why);
        }
        let (folder, its) = s.mailbox.message(id).map(|m| (m.folder, m.account)).unwrap();
        s.run("file.exportFolder", &json!({"id": folder})).unwrap();
        s.run("file.exportMessage", &json!({"id": id})).unwrap();
        assert_eq!(s.print_ids(&[id]).unwrap(), [id], "{why}");
        if away {
            // (Run Rules Now reads no mail in Sent Items.)
            s.mailbox.rules.push(mailcraft_model::Rule {
                id: 999,
                account: its,
                enabled: true,
                conditions: vec![mailcraft_model::Condition::BodyContains(vec!["written here".into()])],
                actions: vec![mailcraft_model::Action::MarkRead],
                ..Default::default()
            });
            s.mailbox.message_mut(id).unwrap().read = false;
            assert_eq!(s.run("rules.run", &json!({"folder": folder, "id": 999})).unwrap()["applied"], 1, "{why}");
            assert!(s.mailbox.message(id).unwrap().read, "{why}");
            let other = mailcraft_model::Account { email: "kim@mail.example".into(), kind: AccountKind::Microsoft, ..Default::default() };
            let other = s.mailbox.add_account(other);
            act(&mut s, other, id, "move");
            assert_eq!(s.mailbox.message(id).unwrap().account, other, "{why}");
            assert!(super::super::super::super::graph_down::fetch_queue(&s.mailbox, account, 5, T).is_empty(), "{why}");
            assert_eq!((comes(&mut s, account), s.mailbox.message(id).unwrap().body.text.as_str()), (None, "As written here."), "{why}");
            continue;
        }
        assert_eq!(comes(&mut s, account), Some(id), "{why}");
        saved_and_read(&mut s);
        let m = s.mailbox.message(id).unwrap();
        assert!(!m.only_a_part_here() && !m.refresh_wanted && m.body.text.contains("As it was sent."), "{why}");
        assert_eq!((m.attachments.len(), comes(&mut s, account)), (1, None), "{why}");
    }
}

/// A message just sent, with who had it unseen and what it answers.
fn an_answer() -> (Session, Id, Id) {
    let (mut s, account, id) = just_sent(Way::Now);
    let m = s.mailbox.message_mut(id).unwrap();
    m.bcc = vec![Address::new("Bo", "bo@example.org")];
    (m.in_reply_to, m.references) = ("asked@mail.example".into(), vec!["first@mail.example".into(), "asked@mail.example".into()]);
    (s, account, id)
}

fn answers_still(s: &Session, id: Id, text: &str, why: &str) {
    let m = s.mailbox.message(id).unwrap();
    assert!(m.body.text.contains(text), "{why}: {}", m.body.text);
    assert_eq!(m.bcc.iter().map(|a| a.email.as_str()).collect::<Vec<_>>(), ["bo@example.org"], "{why}");
    assert_eq!((m.in_reply_to.as_str(), m.references.len()), ("asked@mail.example", 2), "{why}");
}

/// #190: moved to another account before or after its server lists it under a new id, it is as it was
/// written once it is placed there: that server's copy, which says nothing of its Bcc, is not asked for,
/// nor taken.
#[test]
fn a_message_moved_to_another_account_keeps_what_its_copy_there_does_not_say() {
    use mailcraft_model::sync::{
        FolderDelta, FolderListing, GraphFetchResult, GraphFetched, GraphFolder, GraphMailResult, MessageOutcome, PlaceDone, Placed, RemoteFlags,
        SyncResult,
    };

    use crate::cmd::account::{apply_sync, sync_request};
    use crate::cmd::graph_mail::{apply_graph_fetch, apply_graph_mail, graph_mail_request};
    use crate::cmd::imap_fetch::{apply_imap_fetch, imap_fetch_request};

    const KIM: &str = "kim@mail.example";
    for moved_first in [false, true] {
        for microsoft in [true, false] {
            let why = format!("moved first {moved_first}, to Microsoft {microsoft}");
            let (mut s, account, id) = an_answer();
            let new = if microsoft {
                json!({"email": KIM, "kind": "microsoft"})
            } else {
                json!({"email": KIM, "incoming": {"host": "imap.mail.example"}, "outgoing": {"host": "smtp.mail.example"}})
            };
            let other = s.run("account.add", &new).unwrap()["id"].as_u64().unwrap();
            if microsoft {
                let folders = vec![GraphFolder { id: "in".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }];
                let listing = Some(FolderListing { folders, complete: true });
                apply_graph_mail(&mut s, GraphMailResult { account: other, email: KIM.into(), listing, ..Default::default() }).unwrap();
            } else {
                let folders = vec![FolderDelta { remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 7, ..Default::default() }];
                apply_sync(&mut s, SyncResult { account: other, folders, ..Default::default() }).unwrap();
            }
            if moved_first {
                act(&mut s, other, id, "move");
            }
            run(&mut s, account, 60, &[left("AAkD1"), listed("FS", "AAkS9", false)], true);
            if !moved_first {
                asked_for(&s, id, true, &why);
                act(&mut s, other, id, "move");
            }
            saved_and_read(&mut s);
            asked_no_more(&s, id, &why);

            // Placed there.
            if microsoft {
                let asked = graph_mail_request(&s, other).unwrap();
                assert_eq!(asked.places.len(), 1, "{why}");
                let outcome = MessageOutcome::Done { categories: None, flag: None, folder: "in".into(), id: "AAkB1".into() };
                let placed = asked.places.iter().map(|p| PlaceDone { change: p.without_data(), outcome: outcome.clone() }).collect();
                apply_graph_mail(&mut s, GraphMailResult { account: other, email: KIM.into(), placed, ..Default::default() }).unwrap();
                assert_eq!(s.mailbox.message(id).unwrap().server.as_ref().map(|there| there.id.as_str()), Some("AAkB1"), "{why}");
            } else {
                let asked = sync_request(&s, other).unwrap();
                assert_eq!(asked.places.len(), 1, "{why}");
                let flags = RemoteFlags { draft: false, ..RemoteFlags::of(&asked.places[0].message, 0) };
                let placed = Placed { message: id, to_folder: asked.places[0].to_folder, uid: 60, uid_validity: 7, flags, original: false };
                apply_sync(&mut s, SyncResult { account: other, placed: vec![placed], ..Default::default() }).unwrap();
                assert_eq!(s.mailbox.message(id).unwrap().uid, 60, "{why}");
            }
            saved_and_read(&mut s);
            asked_no_more(&s, id, &why);

            // Its copy there is not asked for; come all the same, it takes nothing away.
            let mime = as_filed().replace(MID, &s.mailbox.message(id).unwrap().message_id).into_bytes();
            let fetched = |key: &str| GraphFetchResult {
                account: other,
                fetched: vec![GraphFetched { id: key.into(), mime: mime.clone() }],
                ..Default::default()
            };
            if microsoft {
                assert!(super::super::super::super::graph_down::fetch_queue(&s.mailbox, other, 5, T).is_empty(), "{why}");
                apply_graph_fetch(&mut s, fetched("AAkB1")).unwrap();
            } else {
                assert!(imap_fetch_request(&s, other, None, 5).unwrap().ids.is_empty(), "{why}");
                apply_imap_fetch(&mut s, fetched("7/60/INBOX")).unwrap();
            }
            saved_and_read(&mut s);
            answers_still(&s, id, "As written here.", &why);
        }
    }
}

/// #190: moved between folders of its account it is asked for still, and the copy that comes takes its
/// place, but for the Bcc and what it answers when that doesn't say. A move away that is undone asks no more.
#[test]
fn a_message_moved_in_its_account_is_asked_for_still_and_keeps_its_bcc() {
    for (moved, says) in [(false, false), (true, false), (true, true)] {
        let why = format!("moved {moved}, the copy says its Bcc {says}");
        let (mut s, account, id) = an_answer();
        run(&mut s, account, 60, &[left("AAkD1"), listed("FS", "AAkS9", false)], true);
        if moved {
            act(&mut s, account, id, "move");
        }
        saved_and_read(&mut s);
        asked_for(&s, id, true, &why);
        let mime = if says { format!("Bcc: lou@example.org\r\n{}", as_filed()) } else { as_filed() };
        assert_eq!(take_fetched_as(&mut s.mailbox, &mut ServerIndex::default(), account, "AAkS9", mime.as_bytes()), Some(id), "{why}");
        saved_and_read(&mut s);
        asked_no_more(&s, id, &why);
        if says {
            assert_eq!(s.mailbox.message(id).unwrap().bcc[0].email, "lou@example.org", "{why}");
        } else {
            answers_still(&s, id, "As it was sent.", &why);
        }
    }

    let (mut s, account, id) = an_answer();
    run(&mut s, account, 60, &[left("AAkD1"), listed("FS", "AAkS9", false)], true);
    act(&mut s, account, id, "away");
    asked_no_more(&s, id, "moved away");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.mailbox.message(id).unwrap().account, account);
    asked_no_more(&s, id, "undone");
    answers_still(&s, id, "As written here.", "undone");
}

/// #187: a listing that leaves out recipients takes none from a message that is whole here.
#[test]
fn a_listing_cut_short_shortens_no_message_whole_here() {
    for cut in [false, true] {
        let (mut s, account, id) = with_file();
        let mut page = listed("FS", "AAkS9", false);
        page.messages[0].cut = cut;
        page.messages[0].to = vec![Address::new("Lou", "lou@example.org")];
        run(&mut s, account, 60, &[left("AAkD1"), page], true);
        asked_for(&s, id, true, "listed");
        let m = s.mailbox.message(id).unwrap();
        assert_eq!((m.to[0].email.as_str(), m.headers_cut), (if cut { "kit@example.org" } else { "lou@example.org" }, false));
    }
}

/// #182: moved away while its new copy, or the bytes it came as, are waited for, and that copy then gone:
/// with its account or shared mailbox, found missing by the fetch, or deleted there. What is whole here is
/// so, and its file can be removed.
#[test]
fn a_file_of_a_message_moved_away_is_removed_though_its_new_copy_is_gone() {
    for gone in ["account removed", "shared mailbox removed", "owner removed", "missing", "deleted", "deleted, the run goes on"] {
        for case in ["listed", "original asked for", "never downloaded"] {
            let why = format!("{case}, {gone}");
            let (mut s, account, id) = with_file();
            s.mailbox.message_mut(id).unwrap().unfetched = case == "never downloaded";
            run(&mut s, account, 60, &[left("AAkD1"), listed("FS", "AAkS9", false)], true);
            if case == "original asked for" {
                assert_eq!(comes(&mut s, account), Some(id), "{why}");
                // (The copy there brings no such bytes, so that those of the start were still here.)
                let m = s.mailbox.message_mut(id).unwrap();
                m.original = None;
                crate::cmd::mail::check_again::ask(Some(AccountKind::Microsoft), m);
                assert!(m.original_wanted, "{why}");
            }
            let mut leaves = account;
            if matches!(gone, "shared mailbox removed" | "owner removed") {
                let owner = mailcraft_model::Account { email: "kim@mail.example".into(), kind: AccountKind::Microsoft, ..Default::default() };
                let owner = s.mailbox.add_account(owner);
                s.mailbox.account_mut(account).unwrap().shared_of = Some(owner);
                leaves = if gone == "owner removed" { owner } else { account };
            }
            act(&mut s, account, id, "away");
            saved_and_read(&mut s);
            let m = s.mailbox.message(id).unwrap();
            assert_eq!(m.unfetched, case != "listed", "{why}");
            assert!(m.moving_out.as_ref().is_some_and(|out| out.id == "AAkS9"), "{why}");
            match gone {
                "missing" => {
                    let missing = vec!["AAkS9".to_string()];
                    let result = mailcraft_model::sync::GraphFetchResult { account, missing, ..Default::default() };
                    crate::cmd::graph_mail::apply_graph_fetch(&mut s, result).unwrap();
                    assert!(!s.mailbox.message(id).unwrap().refresh_wanted, "{why}");
                }
                "deleted" | "deleted, the run goes on" => {
                    let page = MessagePage { folder: "FS".into(), removed: vec!["AAkS9".into()], ..Default::default() };
                    run(&mut s, account, 120, &[page], true);
                    if gone == "deleted" {
                        crate::cmd::mail::check_again::settle(&mut s.mailbox);
                    }
                }
                _ => {
                    s.run("account.remove", &json!({"id": leaves})).unwrap();
                    assert!(s.mailbox.account(account).is_none(), "{why}");
                }
            }
            saved_and_read(&mut s);
            if case == "never downloaded" {
                assert_eq!(s.mailbox.message(id).unwrap().incomplete, gone == "missing", "{why}");
                waits_still(&mut s, id, &why);
                continue;
            }
            let m = s.mailbox.message(id).unwrap();
            assert_eq!(m.only_a_part_here(), case != "listed", "{why}");
            if case == "original asked for" && gone == "deleted" {
                // (Whole as it is, it is refused once the run has given up what it asked for, #185.)
                continue;
            }
            assert_eq!((m.attachments.len(), m.has_original()), (1, case == "listed"), "{why}");
            remove_file(&mut s, id);
            saved_and_read(&mut s);
            without_file(&s, id, &why);
            let came = comes(&mut s, account);
            assert!(came.is_none() || case == "original asked for", "{why}");
            without_file(&s, id, &why);
        }
    }
}

const BLUE: &str = "Blue category";

/// The copy in Sent Items, with a category the draft hasn't.
fn blue_copy() -> MessagePage {
    let mut copy = listed("FS", "AAkS9", false);
    copy.messages[0].server.categories = vec![BLUE.into()];
    copy
}

/// [`held`] just now, as the commands have it, and the copy has a category.
fn held_with_blue(afresh: bool) -> (Session, Id, Id) {
    let (mut s, account, id) = moved_and_marked(Way::Now);
    run(&mut s, account, 0, &[drafts_go_on(afresh), blue_copy()], false);
    assert_eq!(s.mailbox.sent_listings.len(), 1);
    (s, account, id)
}

/// `command` is refused, for now, and changes nothing.
fn not_now(s: &mut Session, command: &str, params: &serde_json::Value, why: &str) {
    let before = s.mailbox.clone();
    let said = s.run(command, params).unwrap_err().to_string();
    assert!(said.contains("use Send/Receive, then try again") && s.mailbox == before, "{why}: {command}: {said}");
}

fn remove_blue() -> serde_json::Value {
    json!({"name": BLUE})
}

/// #168, #176: a category what is held back has is neither renamed nor removed meanwhile, by an Undo or a
/// Redo neither, however long no run comes; any other is, and one of another list.
#[test]
fn a_category_of_what_is_held_back_is_not_renamed_or_removed_meanwhile() {
    let (mut s, account, _) = held_with_blue(true);
    saved_and_read(&mut s);
    not_now(&mut s, "category.remove", &remove_blue(), "held");
    not_now(&mut s, "category.rename", &json!({"from": "blue CATEGORY", "to": "Sky"}), "held");
    s.mailbox.sent_listings[0].since = T - SENT_LISTED_WITHIN;
    not_now(&mut s, "category.remove", &remove_blue(), "past its time");
    not_now(&mut s, "category.rename", &json!({"from": BLUE, "to": "Sky"}), "past its time");
    s.run("category.set", &json!({"name": BLUE, "color": "#102030"})).unwrap();
    s.run("category.remove", &json!({"name": "Green category"})).unwrap();
    s.run("category.rename", &json!({"from": "Red category", "to": "Rose"})).unwrap();

    // The account has a list of its own from here on: the one the others share is another.
    let mut own = s.mailbox.clone();
    own.start_account_categories(account, &[]);
    assert!(own.remove_category(account, BLUE).unwrap_err().to_string().contains("try again"));
    own.remove_category(0, BLUE).unwrap();

    // Its account leaves the server: what is held back is a message at once, as no run comes to tell it.
    made_local(&mut s, account);
    assert_eq!((s.mailbox.sent_listings.len(), in_sent(&s, account).len()), (0, 1));
    s.run("category.remove", &remove_blue()).unwrap();
    assert!(s.mailbox.message(in_sent(&s, account)[0].0).unwrap().categories.is_empty());

    // Removed or renamed, and that undone, before it was listed.
    for (command, params) in [("category.remove", remove_blue()), ("category.rename", json!({"from": BLUE, "to": "Sky"}))] {
        let (mut s, account, _) = moved_and_marked(Way::Now);
        s.run(command, &params).unwrap();
        s.run("edit.undo", &json!({})).unwrap();
        run(&mut s, account, 0, &[drafts_go_on(true), blue_copy()], false);
        not_now(&mut s, "edit.redo", &json!({}), command);
    }
}

/// #176: once it is the draft's, or a message of its own, the category is removed from it as from any,
/// which goes up, and Undo and Redo give it back and take it again. Past its time the next run tells it,
/// though that brings nothing.
#[test]
fn a_category_removed_after_it_is_told_apart_is_given_back_by_undo() {
    for (takes_over, late) in [(false, false), (true, false), (false, true), (true, true)] {
        let (mut s, account, id) = held_with_blue(takes_over);
        if late {
            s.mailbox.sent_listings[0].since = T - SENT_LISTED_WITHIN;
        }
        not_now(&mut s, "category.remove", &remove_blue(), "held");
        run(&mut s, account, 0, &[if late && !takes_over { nothing() } else { drafts_end() }], false);
        assert!(s.mailbox.sent_listings.is_empty());
        let of = in_sent(&s, account)[0].0;
        assert_eq!(of == id, takes_over);
        for (command, params, has) in [("category.remove", remove_blue(), false), ("edit.undo", json!({}), true), ("edit.redo", json!({}), false)] {
            s.run(command, &params).unwrap();
            let m = s.mailbox.message(of).unwrap();
            assert_eq!(m.categories.iter().any(|c| c == BLUE), has, "{command}, takes over {takes_over}");
            assert_eq!(m.server.as_ref().unwrap().categories, [BLUE], "as the server said");
            assert_eq!(s.mailbox.category(BLUE).is_some(), has, "{command}");
            let ups = super::super::super::super::graph_up::message_changes(&s, account, 100).0;
            let up = ups.into_iter().find_map(|c| match c {
                MessageChange::Update { message, categories: Some(up), .. } if message == of => Some(up.here),
                _ => None,
            });
            // (The draft has a category of its own to go up beside it.)
            let goes_up = takes_over || !has;
            assert_eq!(up, goes_up.then(|| m.categories.clone()), "{command}, takes over {takes_over}");
        }
    }
}

/// Another spelling of it by its server is what was listed.
#[test]
fn what_is_held_back_takes_the_spelling_of_its_server() {
    let spelled = |s: &Session| s.mailbox.sent_listings[0].listed.server.categories.clone();
    let (mut s, account, _) = held_with_blue(true);
    s.mailbox.respell_category(0, "BLUE category").unwrap();
    assert_eq!(spelled(&s), ["BLUE category"]);

    let list = |name: &str| [mailcraft_model::Category { name: name.into(), color: mailcraft_model::Rgb(0, 0, 0xFF) }];
    s.mailbox.start_account_categories(account, &["BLUE category".into()]);
    s.mailbox.take_server_categories(account, &list("BLUE category"), true);
    s.mailbox.take_server_categories(account, &list("blue category"), true);
    assert_eq!(spelled(&s), ["blue category"]);
}

/// #168: a listing of Sent Items afresh that hasn't had it yet, begun once or twice, makes nothing of what
/// is held back, whatever Drafts says meanwhile; it goes when that listing ends without it. Past its time
/// it is a message that listing is still to find, and a category removed from it stays so.
#[test]
fn what_is_held_back_stays_until_a_listing_afresh_has_ended() {
    let page = |id: &str, afresh, caught_up| {
        let mut page = MessagePage { afresh, caught_up, link: "https://graph.example/s".into(), ..listed("FS", id, false) };
        page.messages[0].message_id = format!("<{id}@mail.example>");
        page
    };
    let listed_as =
        |s: &Session, account| in_sent(s, account).into_iter().filter(|(_, server)| server == "AAkS9").map(|(id, _)| id).collect::<Vec<_>>();
    for takes_over in [false, true] {
        for begun in [1, 2] {
            for ends in ["with it", "without it", "too late"] {
                let why = format!("takes over {takes_over}, begun {begun}, ends {ends}");
                let (mut s, account, id) = held_with_blue(takes_over);
                for _ in 0..begun {
                    run(&mut s, account, 120, &[page("AAkS7", true, false)], false);
                    saved_and_read(&mut s);
                }
                run(&mut s, account, 180, &[drafts_end()], false);
                assert_eq!(s.mailbox.sent_listings.iter().map(|held| (held.since, held.unseen)).collect::<Vec<_>>(), [(T, true)], "{why}");
                assert!(listed_as(&s, account).is_empty(), "{why}");
                not_now(&mut s, "category.remove", &remove_blue(), &why);
                if ends == "without it" {
                    run(&mut s, account, 240, &[page("AAkS6", false, true)], false);
                    assert!(s.mailbox.sent_listings.is_empty() && listed_as(&s, account).is_empty(), "{why}");
                    continue;
                }
                let late = ends == "too late";
                let after = if late { SENT_LISTED_WITHIN } else { 240 };
                if late {
                    run(&mut s, account, after, &[nothing()], false);
                    let there = listed_as(&s, account);
                    assert_eq!((there.len(), there.contains(&id), s.mailbox.sent_listings.len()), (1, takes_over, 0), "{why}");
                    assert!(s.mailbox.message(there[0]).unwrap().server.as_ref().unwrap().gone, "{why}: still to be found there");
                    s.run("category.remove", &remove_blue()).unwrap();
                }
                let rest = MessagePage { link: "https://graph.example/s".into(), caught_up: true, ..blue_copy() };
                run(&mut s, account, after, &[rest], false);
                if !takes_over && !late {
                    assert_eq!(s.mailbox.sent_listings.iter().map(|held| (held.since, held.unseen)).collect::<Vec<_>>(), [(T, false)], "{why}");
                    run(&mut s, account, after + 60, &[drafts_end()], false);
                }
                let there = listed_as(&s, account);
                assert_eq!((there.len(), there.contains(&id)), (1, takes_over), "{why}");
                assert!(s.mailbox.sent_listings.is_empty(), "{why}");
                let m = s.mailbox.message(there[0]).unwrap();
                assert_eq!((m.categories.iter().any(|c| c == BLUE), m.server.as_ref().unwrap().gone), (!late, false), "{why}");
                assert_eq!(m.server.as_ref().unwrap().categories, [BLUE], "{why}: so that a removal goes up");
            }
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
