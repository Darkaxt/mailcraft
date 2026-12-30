// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! (The fork, #151, #152, #155, #156.) What is known of a sending lasts on every way a message
//! can take until Sent Items lists it: a change answered with "not found", a refused delete of one that
//! came down again, a move away and back, a lost answer.

use mailcraft_model::sync::{MessageChangeDone, MessageOutcome, MovingOut};
use mailcraft_model::{Answers, FollowUp, Importance};

use super::super::super::graph_up::{Refusals, message_done};
use super::*;

/// The run's answer to the change `wanted` picks; the lines it says.
fn answered(s: &mut Session, account: Id, wanted: fn(&MessageChange) -> bool, outcome: MessageOutcome, there: Option<GraphMessage>) -> Vec<String> {
    let change = super::super::super::graph_up::message_changes(s, account, 100).0.into_iter().find(wanted).unwrap();
    let mut refusals = Refusals::default();
    let done = MessageChangeDone { change, outcome, there: there.map(Box::new) };
    assert!(message_done(&mut s.mailbox, account, &done, &mut refusals, T));
    refusals.lines()
}

fn there(folder: &str, id: &str, draft: bool) -> GraphMessage {
    listed(folder, id, draft).messages.pop().unwrap()
}

/// Drafts was listed to its end before, as in any account read once: a draft not found there since is in
/// no page to come.
fn drafts_read(s: &mut Session, account: Id) {
    let end = MessagePage { folder: "FD".into(), link: "https://graph.example/d".into(), caught_up: true, ..Default::default() };
    run(s, account, 0, &[end], true);
}

/// One message, in Sent Items as `server`, with the flag and the category it was given.
fn one_with_its_marks(s: &Session, account: Id, id: Id, server: &str, why: &str) {
    assert_eq!(in_sent(s, account), [(id, server.to_string())], "{why}");
    assert_eq!(s.mailbox.messages.len(), 1, "{why}");
    let m = s.mailbox.message(id).unwrap();
    assert_eq!((m.flag, &m.categories[..]), (FlagStatus::Flagged, &["Red category".to_string()][..]), "{why}");
    assert!(!m.draft && m.server.as_ref().is_some_and(|s| s.sent_draft.is_no() && s.filing.is_none()), "{why}");
    let (sends, ups, _) = state(s, account);
    assert!(sends.is_empty() && ups == ["marks"], "{why}: {sends:?} {ups:?}");
}

/// #152: the server hasn't it by the id a change went to: it waits, with its marks and where it was
/// put, for as long as any other, and nothing is said to have been refused.
#[test]
fn one_sent_that_a_change_finds_gone_waits_for_sent_items() {
    let is_move = |c: &MessageChange| matches!(c, MessageChange::Move { .. });
    let is_update = |c: &MessageChange| matches!(c, MessageChange::Update { .. });
    for (n, wanted) in [is_move as fn(&MessageChange) -> bool, is_update].into_iter().enumerate() {
        for filed in [Some("AAkD1"), Some("AAkS9"), None] {
            let why = format!("{n} {filed:?}");
            let (mut s, account, id) = moved_and_marked(Way::Now);
            drafts_read(&mut s, account);
            let folder = s.mailbox.message(id).unwrap().folder;
            assert_eq!(answered(&mut s, account, wanted, MessageOutcome::Gone, None), Vec::<String>::new(), "{why}");
            for after in [0, 60, SENT_LISTED_WITHIN - 1] {
                run(&mut s, account, after, &[], true);
                saved_and_read(&mut s);
                let m = s.mailbox.message(id).unwrap();
                assert_eq!((m.folder, m.flag, m.categories.len()), (folder, FlagStatus::Flagged, 1), "{why} {after}");
                assert_eq!(state(&s, account).1, Vec::<String>::new(), "{why} {after}");
            }
            let pages: Vec<MessagePage> = filed.iter().map(|filed| listed("FS", filed, false)).collect();
            run(&mut s, account, SENT_LISTED_WITHIN, &pages, true);
            match filed {
                Some(filed) => one_with_its_marks(&s, account, id, filed, &why),
                None => assert!(s.mailbox.messages.is_empty(), "{why}"),
            }
        }
    }
}

/// #152: one never sent from here goes at once, as before, and that is said.
#[test]
fn one_never_sent_that_a_change_finds_gone_goes_at_once() {
    let (mut s, account) = start();
    let id = plain(&mut s, account);
    act(&mut s, account, id, "move");
    let said = answered(&mut s, account, |c| matches!(c, MessageChange::Move { .. }), MessageOutcome::Gone, None);
    assert_eq!(said.len(), 1, "{said:?}");
    run(&mut s, account, 0, &[], true);
    assert!(s.mailbox.messages.is_empty());
}

/// #151: opened from a search of the server while its delete waited, which the server then refused: the
/// message there now is the one sent, as it was changed since, fetched whole or not. But not one written in since, one no
/// more in Drafts there, nor one that never was sent.
#[test]
fn one_sent_that_came_down_again_before_its_delete_was_refused_is_known_as_sent() {
    for case in ["same", "fetched", "moved", "written in", "filed elsewhere", "never sent"] {
        let (mut s, account, id) = just_sent(Way::Now);
        if case == "never sent" {
            s.mailbox.forget_message(id).unwrap();
            let id = plain(&mut s, account);
            s.mailbox.message_mut(id).unwrap().server.as_mut().unwrap().id = "AAkD1".into();
            act(&mut s, account, id, "delete");
        } else {
            act(&mut s, account, id, "delete");
        }
        assert!(s.mailbox.messages.is_empty(), "{case}");
        let drafts = s.mailbox.folder_of_kind(account, FolderKind::Drafts).unwrap();
        let found = crate::cmd::search_server::as_message(account, drafts, &there("FD", "AAkD1", true));
        let id = s.mailbox.add_message(found).unwrap();
        assert!(s.mailbox.message(id).unwrap().draft, "{case}: what the server says alone");
        act(&mut s, account, id, "flag");
        match case {
            "fetched" => {
                let mime = format!("Message-ID: <{MID}>\r\nSubject: Figures\r\n\r\nAs it was sent.\r\n");
                assert_eq!(take_fetched_as(&mut s.mailbox, &mut ServerIndex::default(), account, "AAkD1", mime.as_bytes()), Some(id));
                let m = s.mailbox.message(id).unwrap();
                assert!(m.draft && !m.unfetched && m.server_draft.as_ref().is_some_and(|d| d.synced.is_some()), "{case}");
            }
            "moved" => act(&mut s, account, id, "move"),
            "written in" => s.mailbox.message_mut(id).unwrap().server_draft = Some(ServerDraft { pending: true, ..Default::default() }),
            _ => {}
        }
        let folder = s.mailbox.message(id).unwrap().folder;
        let now = there(if case == "filed elsewhere" { "FI" } else { "FD" }, "AAkD1", true);
        answered(&mut s, account, |c| matches!(c, MessageChange::Delete { .. }), MessageOutcome::Refused { status: 403 }, Some(now));

        assert_eq!(s.mailbox.messages.len(), 1, "{case}: no second one");
        let m = s.mailbox.message(id).unwrap();
        assert_eq!((m.folder, m.flag), (folder, FlagStatus::Flagged), "{case}");
        let server = m.server.as_ref().unwrap();
        let known = matches!(case, "same" | "fetched" | "moved");
        assert_eq!((m.draft, server.sent_draft.is_no()), (!known, !known), "{case}");
        assert_eq!(server.filing.as_ref().map(|f| f.message_id.as_str()), known.then_some(MID), "{case}");
        if known {
            s.mailbox.message_mut(id).unwrap().categories = vec!["Red category".into()];
            run(&mut s, account, 60, &[left("AAkD1")], true);
            run(&mut s, account, 120, &[listed("FS", "AAkS9", false)], true);
            one_with_its_marks(&s, account, id, "AAkS9", case);
        }
    }
}

/// Moved to this computer and back before it left Drafts: by a move, by Undo, or as the place it went to
/// refused it.
const BACK: [&str; 3] = ["move", "undo", "refused"];

fn away_and_back(back: &str) -> (Session, Id, Id) {
    let (mut s, account, id) = just_sent(Way::Now);
    act(&mut s, account, id, "flag");
    s.mailbox.message_mut(id).unwrap().categories = vec!["Red category".into()];
    go_away_and_back(&mut s, account, id, back);
    (s, account, id)
}

fn go_away_and_back(s: &mut Session, account: Id, id: Id, back: &str) {
    act(s, account, id, "away");
    let m = s.mailbox.message(id).unwrap();
    assert!(m.server.is_none(), "nothing of it goes to the copy where it went");
    let out = m.moving_out.as_ref().unwrap();
    assert_eq!((out.sent_draft, out.filing.as_ref().map(|f| f.message_id.as_str())), (SentDraft::Sent, Some(MID)));
    match back {
        "move" => {
            saved_and_read(s);
            act(s, account, id, "move");
        }
        "undo" => {
            s.run("edit.undo", &json!({})).unwrap();
        }
        _ => super::super::super::graph_place::put_back(&mut s.mailbox, id, false, None),
    }
    let server = s.mailbox.message(id).unwrap().server.as_ref().unwrap();
    assert_eq!((server.id.as_str(), server.sent_draft, server.filing.is_some()), ("AAkD1", SentDraft::Sent, true), "{back}");
}

/// A draft sent whose server said these marks of it, as `m` has them.
fn sent_with_marks() -> (Session, Id, Id) {
    let (mut s, account, id) = just_sent(Way::Now);
    let m = s.mailbox.message_mut(id).unwrap();
    (m.flag, m.flag_due, m.importance) = (FlagStatus::Flagged, Some(T + 86_400), Importance::High);
    m.categories = vec!["Red category".into()];
    marked(m.server.as_mut().unwrap());
    (s, account, id)
}

fn marked(server: &mut ServerMessage) {
    (server.flag, server.flag_start, server.flag_due) = (FlagStatus::Flagged, Some(T), Some(T + 86_400));
    (server.categories, server.importance) = (vec!["Red category".into()], Importance::High);
}

/// #160: a mark the server had, unchanged here, is no change made here once the message was moved away
/// and back: removed on the server, it stays removed.
#[test]
fn a_synced_mark_removed_on_the_server_stays_removed_after_a_move_away_and_back() {
    for back in BACK {
        for filed in FILED {
            let why = format!("{back} {filed}");
            let (mut s, account, id) = sent_with_marks();
            go_away_and_back(&mut s, account, id, back);
            let server = s.mailbox.message(id).unwrap().server.as_ref().unwrap();
            let mut said = server.clone();
            marked(&mut said);
            assert_eq!(server, &said, "{why}");
            assert!(state(&s, account).1.iter().all(|up| up != "marks"), "{why}: {:?}", state(&s, account).1);

            run(&mut s, account, 0, &[left("AAkD1")], true);
            run(&mut s, account, 60, &[listed("FS", filed, false)], true);
            assert_eq!(in_sent(&s, account), [(id, filed.to_string())], "{why}");
            let m = s.mailbox.message(id).unwrap();
            assert_eq!((m.flag, m.flag_due, m.importance, m.categories.len()), (FlagStatus::None, None, Importance::Normal, 0), "{why}");
            assert_eq!(state(&s, account).1, Vec::<String>::new(), "{why}");
        }
    }
}

/// #160: a mark removed here before the message was moved away stays removed, though the server lists
/// the message with it: that is what goes up.
#[test]
fn a_mark_removed_here_stays_removed_after_a_move_away_and_back() {
    for back in BACK {
        for filed in FILED {
            let why = format!("{back} {filed}");
            let (mut s, account, id) = sent_with_marks();
            let m = s.mailbox.message_mut(id).unwrap();
            (m.flag, m.flag_due, m.importance, m.categories) = (FlagStatus::None, None, Importance::Normal, Vec::new());
            go_away_and_back(&mut s, account, id, back);

            run(&mut s, account, 0, &[left("AAkD1")], true);
            let mut page = listed("FS", filed, false);
            marked(&mut page.messages[0].server);
            run(&mut s, account, 60, &[page], true);
            assert_eq!(in_sent(&s, account), [(id, filed.to_string())], "{why}");
            let m = s.mailbox.message(id).unwrap();
            assert_eq!((m.flag, m.flag_due, m.importance, m.categories.len()), (FlagStatus::None, None, Importance::Normal, 0), "{why}");
            assert_eq!(state(&s, account).1, ["marks"], "{why}");
        }
    }
}

/// #163: and so of a message not sent from here. What was changed of its marks here before it was moved
/// away and back goes up, and what was not is the server's.
#[test]
fn marks_of_received_mail_changed_here_go_up_after_a_move_away_and_back() {
    for back in BACK {
        for (had, has, listed_with) in [(false, true, false), (true, false, true), (true, true, false)] {
            let why = format!("{back}: the server had them {had}, here {has}, listed with them {listed_with}");
            let (mut s, account) = start();
            let id = plain(&mut s, account);
            let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
            let mut with = ServerMessage::default();
            marked(&mut with);
            let m = s.mailbox.message_mut(id).unwrap();
            m.folder = inbox;
            if has {
                (m.flag, m.flag_due, m.importance, m.categories) = (with.flag, with.flag_due, with.importance, with.categories.clone());
            }
            let server = m.server.as_mut().unwrap();
            server.folder = "FI".into();
            if had {
                marked(server);
            }
            act(&mut s, account, id, "away");
            match back {
                "move" => {
                    saved_and_read(&mut s);
                    act(&mut s, account, id, "move");
                }
                "undo" => {
                    s.run("edit.undo", &json!({})).unwrap();
                }
                _ => super::super::super::graph_place::put_back(&mut s.mailbox, id, false, None),
            }
            let changed: &[&str] = if had == has { &[] } else { &["marks"] };
            assert_eq!(state(&s, account).1, changed, "{why}");

            let mut page = listed("FI", "AAkP1", false);
            if listed_with {
                marked(&mut page.messages[0].server);
            }
            run(&mut s, account, 60, &[page], true);
            let stays = has && !had;
            let m = s.mailbox.message(id).unwrap();
            assert_eq!((m.folder, m.flag == FlagStatus::Flagged, m.categories.len()), (inbox, stays, usize::from(stays)), "{why}");
            assert_eq!(state(&s, account).1, changed, "{why}");
        }
    }
}

/// #155: back in its account as the message the server has, it is still known as sent: it waits, and is
/// the one Sent Items lists, with its marks.
#[test]
fn one_sent_that_was_moved_away_and_back_is_the_one_sent_items_lists() {
    for back in BACK {
        for filed in FILED {
            let why = format!("{back} {filed}");
            let (mut s, account, id) = away_and_back(back);
            run(&mut s, account, 0, &[left("AAkD1")], true);
            for after in [60, 120, 180] {
                run(&mut s, account, after, &[], true);
                assert_eq!(s.mailbox.message(id).map(|m| m.account), Some(account), "{why} {after}");
            }
            run(&mut s, account, 240, &[listed("FS", filed, false)], true);
            one_with_its_marks(&s, account, id, filed, &why);
        }
    }
}

/// #155: never listed, it is all there is of it, and is kept on this computer, as any message put back so;
/// one never sent at once.
#[test]
fn one_moved_away_and_back_whose_original_is_gone_is_kept_here() {
    for back in BACK {
        let (mut s, account, id) = away_and_back(back);
        run(&mut s, account, 0, &[left("AAkD1")], true);
        for after in [60, 120, 180, SENT_LISTED_WITHIN] {
            run(&mut s, account, after, &[], true);
        }
        let m = s.mailbox.message(id).unwrap();
        assert!(m.account != account && m.server.is_none() && m.flag == FlagStatus::Flagged, "{back}");
    }
    let (mut s, account) = start();
    let id = plain(&mut s, account);
    act(&mut s, account, id, "away");
    act(&mut s, account, id, "move");
    run(&mut s, account, 0, &[left("AAkP1")], true);
    assert_ne!(s.mailbox.message(id).unwrap().account, account);
}

/// #155: back while its original was to go, which the server hasn't in Drafts any more: it waits, and
/// isn't made there a second time. Listed elsewhere while it was away, it is known as sent no more.
#[test]
fn one_moved_away_that_left_drafts_meanwhile_is_not_made_there_again() {
    let (mut s, account, id) = away_and_back("move");
    drafts_read(&mut s, account);
    let change = MessageChange::MovedOut { message: id, id: "AAkD1".into(), purge: false };
    let done = MessageChangeDone { change, outcome: MessageOutcome::Gone, there: None };
    assert!(message_done(&mut s.mailbox, account, &done, &mut Refusals::default(), T));
    assert!(s.mailbox.queued.is_empty(), "{:?}", s.mailbox.queued);
    run(&mut s, account, 60, &[], true);
    run(&mut s, account, 120, &[listed("FS", "AAkS9", false)], true);
    one_with_its_marks(&s, account, id, "AAkS9", "gone");

    let (mut s, account, id) = just_sent(Way::Now);
    act(&mut s, account, id, "away");
    run(&mut s, account, 60, &[listed("FI", "AAkD1", false)], true);
    let out = s.mailbox.message(id).unwrap().moving_out.clone().unwrap();
    assert_eq!((out.folder.as_str(), out.sent_draft, out.filing), ("FI", SentDraft::No, None));
}

/// #155, #160: that it was sent isn't written for a message not sent so, and a mailbox from before, or with
/// a word of a later version, opens. Of one from before, which has no marks of the server's, a message
/// comes back with those it has here.
#[test]
fn a_move_out_says_that_it_was_sent_only_when_it_was() {
    let out = MovingOut { account: 1, id: "AAkD1".into(), ..Default::default() };
    let written = serde_json::to_value(&out).unwrap();
    assert!(written.get("sentDraft").is_none() && written.get("filing").is_none() && written.get("marks").is_none());
    let later = json!({"account": 1, "id": "AAkD1", "sentDraft": "another", "filing": 7, "marks": 7});
    assert_eq!(serde_json::from_value::<MovingOut>(later).unwrap(), out);

    let mut server = ServerMessage { id: "AAkD1".into(), ..Default::default() };
    marked(&mut server);
    let now = MovingOut::of(1, &server);
    assert_eq!(MovingOut { marks: None, ..now.clone() }, out);
    assert_eq!(serde_json::from_value::<MovingOut>(serde_json::to_value(&now).unwrap()).unwrap(), now);
    assert_eq!(now.server_again(&Message::default()), server);
    let m = Message { flag: FlagStatus::Complete, categories: vec!["Blue category".into()], ..Default::default() };
    let again = out.server_again(&m);
    assert_eq!((again.flag, again.categories, again.importance), (m.flag, m.categories, Importance::Normal));
}

/// #156: sent without an answer, and listed in Sent Items since: what it answers is marked and its
/// reminder counts from when it was sent, once; a reminder for a day of the owner's own stays. Not while
/// it may not have gone, nor for one that stays held in the Outbox.
#[test]
fn a_lost_send_known_to_have_gone_marks_what_it_answers_once() {
    for (days, draft, kind) in
        [(1, false, AccountKind::Microsoft), (0, false, AccountKind::Microsoft), (1, true, AccountKind::Microsoft), (1, false, AccountKind::Exchange)]
    {
        for forward in [false, true] {
            let why = format!("{days} {draft} {kind:?} {forward}");
            let (mut s, account) = start();
            s.mailbox.accounts[0].kind = kind;
            let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
            let outbox = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
            let original = s.mailbox.add_message(Message { folder: inbox, subject: "Figures?".into(), ..Default::default() }).unwrap();
            let id = plain(&mut s, account);
            let m = s.mailbox.message_mut(id).unwrap();
            m.folder = outbox;
            m.set_held("It may have been sent".into(), false);
            m.server_draft = Some(ServerDraft { marker: "mc-1".into(), ..Default::default() });
            m.answers = Some(Answers { message: original, forward, ..Default::default() });
            m.follow_up = Some(FollowUp { at: T - 5, days, if_no_reply: true, ..Default::default() });

            let mut page = listed("FS", "AAkP1", draft);
            page.messages[0].sent = T + 30;
            run(&mut s, account, 60, &[left("AAkP1"), page], true);
            let went = !draft && kind == AccountKind::Microsoft;
            let marks = |s: &Session| s.mailbox.message(original).map(|m| (m.answered, m.forwarded)).unwrap();
            let reminder = |s: &Session| s.mailbox.message(id).unwrap().follow_up.unwrap().at;
            assert_eq!(marks(&s), (went && !forward, went && forward), "{why}");
            assert_eq!(reminder(&s), if went && days > 0 { T + 30 + 86_400 } else { T - 5 }, "{why}");

            // Not again by a later listing.
            let m = s.mailbox.message_mut(original).unwrap();
            (m.answered, m.forwarded) = (false, false);
            s.mailbox.message_mut(id).unwrap().follow_up.as_mut().unwrap().at = 7;
            run(&mut s, account, 120, &[listed("FS", "AAkP1", draft)], true);
            assert_eq!((marks(&s), reminder(&s)), ((false, false), 7), "{why}");
        }
    }
}

#[path = "graph_sent_listed_tests.rs"]
mod listed_tests;
