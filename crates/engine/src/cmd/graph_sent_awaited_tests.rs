// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1175: a draft sent here that the server says left Drafts a run before it lists it in Sent Items,
//! under the id it had or a new one, stays. And in no order of events is anything sent again, deleted
//! on the server, lost or doubled for good that wasn't before: each is run beside the same with an
//! answer that says no Message-ID, which goes the way every message went before (`Way::Before`).

use mailcraft_model::sync::{DraftDone, MessageChange, SendDone, SendOutcome, ServerDraft};
use mailcraft_model::{Address, FlagStatus, ServerFolder};
use serde_json::json;

use super::super::graph_sent_wait::SENT_LISTED_WITHIN;
use super::*;
use crate::Session;

const T: i64 = 1_800_000_000;
/// The Message-ID the server gave the draft.
const MID: &str = "D1@mail.example";
/// The id Sent Items lists it under: the draft's, or a new one.
const FILED: [&str; 2] = ["AAkD1", "AAkS9"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Before,
    Now,
}

fn answer(id: Id, server: &str, way: Way) -> SendDone {
    let message_id = if way == Way::Now { MID.to_string() } else { String::new() };
    SendDone {
        message: id,
        outcome: SendOutcome::Sent,
        draft: Some(DraftDone { id: server.into(), message_id, ..Default::default() }),
        ..Default::default()
    }
}

/// A draft of the server's, `server`, sent from here just now: its answer taken in.
fn send(s: &mut Session, account: Id, server: &str, way: Way) -> Id {
    let outbox = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
    let id = s
        .mailbox
        .add_message(Message {
            folder: outbox,
            message_id: format!("{server}@here.example"),
            subject: "Figures".into(),
            to: vec![Address::new("Kit", "kit@example.org")],
            body: Body { text: "As written here.".into(), html: None },
            date: T - 60,
            read: true,
            server: Some(ServerMessage { id: server.into(), folder: "FD".into(), read: Some(true), ..Default::default() }),
            server_draft: Some(ServerDraft { marker: "mc-1".into(), ..Default::default() }),
            ..Default::default()
        })
        .unwrap();
    super::super::graph_send::send_done(&mut s.mailbox, account, &answer(id, server, way), mailcraft_i18n::Lang::English, &mut Vec::new());
    id
}

fn start() -> (Session, Id) {
    let mut mb = Mailbox::with_local_account("avery@mail.example", "Avery");
    let account = mb.accounts[0].id;
    mb.accounts[0].kind = AccountKind::Microsoft;
    for (kind, id) in [(FolderKind::Drafts, "FD"), (FolderKind::Sent, "FS"), (FolderKind::Inbox, "FI"), (FolderKind::Deleted, "FT")] {
        let folder = mb.folder_of_kind(account, kind).unwrap();
        mb.folder_mut(folder).unwrap().server = Some(ServerFolder { id: id.into(), ..Default::default() });
    }
    (Session::at(mb, T, 0), account)
}

fn just_sent(way: Way) -> (Session, Id, Id) {
    let (mut s, account) = start();
    let id = send(&mut s, account, "AAkD1", way);
    (s, account, id)
}

fn left(id: &str) -> MessagePage {
    MessagePage { folder: "FD".into(), removed: vec![id.into()], ..Default::default() }
}

fn listed(folder: &str, id: &str, draft: bool) -> MessagePage {
    let server = ServerMessage { id: id.into(), folder: folder.into(), read: Some(true), ..Default::default() };
    let there = GraphMessage {
        server,
        message_id: format!("<{MID}>"),
        subject: "Figures".into(),
        to: vec![Address::new("Kit", "kit@example.org")],
        draft: Some(draft),
        received: T,
        ..Default::default()
    };
    MessagePage { folder: folder.into(), messages: vec![there], ..Default::default() }
}

/// The pages of a run `after` seconds from the start, then its end when every folder was read.
fn run(s: &mut Session, account: Id, after: i64, pages: &[MessagePage], whole: bool) {
    let mut down =
        Down { clock: Some(mailcraft_model::RuleClock { now: T + after, zone: mailcraft_time::Zone::system(), due_hour: 17 }), ..Default::default() };
    let mut index = ServerIndex::default();
    for page in pages {
        take_page(&mut s.mailbox, &mut index, account, page, &mut down);
    }
    if whole {
        sweep(&mut s.mailbox, account, None, &mut down);
    }
}

/// The messages in Sent Items: each one's id here and on the server.
fn in_sent(s: &Session, account: Id) -> Vec<(Id, String)> {
    let sent = s.mailbox.folder_of_kind(account, FolderKind::Sent).unwrap();
    s.mailbox.messages_in(sent).map(|m| (m.id, m.server.as_ref().map(|s| s.id.clone()).unwrap_or_default())).collect()
}

/// What the next run would do to the server and what is here, without the ids given here.
fn state(s: &Session, account: Id) -> (Vec<Id>, Vec<String>, Vec<String>) {
    let sends = super::super::graph_send::sends(s, account).iter().map(|up| up.message).collect();
    let ups = super::super::graph_up::message_changes(s, account, 100).0;
    let ups = ups.iter().map(|c| match c {
        MessageChange::Copy { id, to, .. } => format!("copy {id} {to}"),
        MessageChange::Move { id, to, .. } => format!("move {id} {to}"),
        MessageChange::Delete { id } => format!("delete {id}"),
        MessageChange::MovedOut { id, .. } => format!("out {id}"),
        _ => "marks".into(),
    });
    let mut here: Vec<String> = s
        .mailbox
        .messages
        .values()
        .map(|m| {
            let server = m.server.as_ref().map(|s| (s.id.as_str(), s.folder.as_str(), s.gone));
            format!("{:?} {server:?} draft {} out {:?}", s.mailbox.folder(m.folder).map(|f| f.kind), m.draft, m.moving_out.as_ref().map(|o| &o.id))
        })
        .collect();
    here.sort();
    (sends, ups.collect(), here)
}

/// What the owner may do with the message sent.
const ACTS: [&str; 7] = ["nothing", "flag", "move", "outbox", "copy", "delete", "away"];

fn act(s: &mut Session, account: Id, id: Id, what: &str) {
    let to = |s: &Session, kind| s.mailbox.folder_of_kind(account, kind).unwrap();
    match what {
        "flag" => s.run("mail.flag", &json!({"ids": [id], "flag": "flagged"})),
        "move" => s.run("mail.move", &json!({"ids": [id], "folder": to(s, FolderKind::Inbox)})),
        "outbox" => s.run("mail.move", &json!({"ids": [id], "folder": to(s, FolderKind::Outbox)})),
        "copy" => s.run("mail.copy", &json!({"ids": [id], "folder": to(s, FolderKind::Inbox)})),
        "delete" => s.run("mail.deletePermanently", &json!({"ids": [id]})),
        "away" => {
            let local = s.mailbox.imported_folder(false).unwrap();
            s.run("mail.move", &json!({"ids": [id], "folder": local}))
        }
        _ => return,
    }
    .unwrap();
}

/// Left Drafts, listed nowhere yet: it stays, the same message, and is the one Sent Items then lists
/// under either id, with what was changed here meanwhile. Under a new id the server's word on what
/// it is counts, so it is fetched again.
#[test]
fn a_draft_sent_stays_until_sent_items_lists_it() {
    for filed in FILED {
        let (mut s, account, id) = just_sent(Way::Now);
        run(&mut s, account, 0, &[left("AAkD1")], true);
        run(&mut s, account, 60, &[], true);
        assert_eq!(in_sent(&s, account), [(id, "AAkD1".to_string())], "{filed}");
        assert_eq!(state(&s, account).1, Vec::<String>::new(), "nothing goes up by an id that may have gone");
        act(&mut s, account, id, "flag");
        // (Kept with the mailbox.)
        s.mailbox = crate::io::read_mailbox(&crate::io::write_mailbox(&s.mailbox).unwrap()).unwrap();
        run(&mut s, account, 120, &[listed("FS", filed, false)], true);
        assert_eq!(in_sent(&s, account), [(id, filed.to_string())]);
        let m = s.mailbox.message(id).unwrap();
        assert!(m.flag == FlagStatus::Flagged && m.server.as_ref().is_some_and(|s| !s.gone && s.filing.is_none()));
        assert_eq!((m.body.text.as_str(), m.unfetched, m.refresh_wanted), ("As written here.", false, filed != "AAkD1"));
        assert_eq!(state(&s, account).1, ["marks"], "the flag goes up to it");
        // From then on it is a message as any other.
        run(&mut s, account, 180, &[MessagePage { folder: "FS".into(), removed: vec![filed.into()], ..Default::default() }], true);
        assert!(s.mailbox.messages.is_empty());
    }
}

/// What is done while it waits: nothing is sent or deleted on the server, and once it is listed the
/// server's copy is in Sent Items once. It ends as it did for a message marked gone in a run that
/// was cut off before Sent Items was read, the one time there was such a message to do it with.
#[test]
fn what_is_done_while_it_waits_sends_and_deletes_nothing() {
    for what in ACTS {
        for undone in [false, true] {
            for filed in FILED {
                for runs in 0..3 {
                    let why = format!("{what} undone {undone} {filed} {runs}");
                    let end = |way| {
                        let (mut s, account, id) = just_sent(way);
                        run(&mut s, account, 0, &[left("AAkD1")], way == Way::Now);
                        act(&mut s, account, id, what);
                        if undone && what != "nothing" {
                            s.run("edit.undo", &json!({})).unwrap();
                        }
                        for n in 0..runs {
                            // (The last one after the wait.)
                            run(&mut s, account, 60 + n * SENT_LISTED_WITHIN, &[], way == Way::Now);
                            let (sends, ups, _) = state(&s, account);
                            assert!(sends.is_empty() && ups.is_empty(), "{why}: {sends:?} {ups:?}");
                        }
                        run(&mut s, account, 2_000, &[listed("FS", filed, false)], true);
                        (state(&s, account), in_sent(&s, account))
                    };
                    let ((sends, ups, here), sent) = end(Way::Now);
                    assert!(sends.is_empty() && ups.iter().all(|up| up == "marks"), "{why}: {sends:?} {ups:?}");
                    assert_eq!(sent.iter().map(|(_, id)| id.as_str()).collect::<Vec<_>>(), [filed], "{why}");
                    // A copy, or the message moved to a folder on this computer, is the owner's own there.
                    // (That move can't be undone, which the undo says; nor can one into an Outbox.)
                    let own = usize::from(what == "away" || (what == "copy" && !undone));
                    assert_eq!(here.len(), 1 + own, "{why}: {here:?}");
                    // (The fork, #146: one put in the Outbox is not sent again either.)
                    let ((sends, ups_then, here_then), _) = end(Way::Before);
                    assert_eq!((sends.len(), &here_then), (0, &here), "{why}");
                    assert!(ups_then.iter().all(|up| up == "marks"), "{why}: {ups_then:?}");
                }
            }
        }
    }
}

/// Listed in Drafts again, a draft, after it left: a draft there, as before, and no message sent.
#[test]
fn one_back_in_drafts_is_a_draft_as_before() {
    let end = |way| {
        let (mut s, account, _) = just_sent(way);
        run(&mut s, account, 0, &[left("AAkD1")], true);
        run(&mut s, account, 60, &[listed("FD", "AAkD1", true)], true);
        state(&s, account)
    };
    assert_eq!(end(Way::Now), end(Way::Before));
}

/// (The fork, #134.) Moved here while Drafts is listed afresh, a message still listed there stays
/// where it was put and the move goes up: one that never was a draft, and one just sent from here,
/// whether the listing still says it is a draft or not.
#[test]
fn a_move_out_of_drafts_outlives_a_listing_afresh_that_still_has_it_there() {
    let afresh = |id: &str, draft| MessagePage { afresh: true, ..listed("FD", id, draft) };
    let stays = |mut s: Session, account: Id, id: Id, server: &str, draft: bool| {
        act(&mut s, account, id, "move");
        run(&mut s, account, 60, &[afresh(server, draft)], true);
        let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
        let m = s.mailbox.message(id).unwrap();
        assert_eq!((m.folder, m.draft), (inbox, false), "{server} listed as a draft: {draft}");
        assert_eq!(state(&s, account).1, [format!("move {server} FI")], "{server} listed as a draft: {draft}");
    };
    let (mut s, account) = start();
    let id = plain(&mut s, account);
    stays(s, account, id, "AAkP1", false);
    for draft in [false, true] {
        let (s, account, id) = just_sent(Way::Now);
        stays(s, account, id, "AAkD1", draft);
    }
}

/// A plain message in Drafts, never sent from here.
fn plain(s: &mut Session, account: Id) -> Id {
    let folder = s.mailbox.folder_of_kind(account, FolderKind::Drafts).unwrap();
    let server = ServerMessage { id: "AAkP1".into(), folder: "FD".into(), read: Some(true), ..Default::default() };
    let plain = Message { folder, subject: "Figures".into(), received: T, read: true, server: Some(server), ..Default::default() };
    s.mailbox.add_message(plain).unwrap()
}

fn saved_and_read(s: &mut Session) {
    s.mailbox = crate::io::read_mailbox(&crate::io::write_mailbox(&s.mailbox).unwrap()).unwrap();
}

/// The two pages in one order and the other: Drafts read afresh and empty, or the message said to
/// have left it, and the message listed in `folder`.
fn both_orders(folder: &str, id: &str) -> [[MessagePage; 2]; 4] {
    let afresh = MessagePage { folder: "FD".into(), afresh: true, ..Default::default() };
    let there = listed(folder, id, false);
    [[afresh.clone(), there.clone()], [there.clone(), afresh], [left(id), there.clone()], [there, left(id)]]
}

/// (The fork, #134.) Moved here, and moved elsewhere on the server before that went up: a message
/// never sent from here stays where it was put and the move goes up, whichever page comes first.
#[test]
fn a_move_out_of_drafts_outlives_a_listing_in_another_folder() {
    for folder in ["FT", "FS"] {
        for (n, pages) in both_orders(folder, "AAkP1").iter().enumerate() {
            let (mut s, account) = start();
            let id = plain(&mut s, account);
            act(&mut s, account, id, "move");
            run(&mut s, account, 60, pages, true);
            let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
            assert_eq!(s.mailbox.message(id).unwrap().folder, inbox, "{folder} {n}");
            assert_eq!(state(&s, account).1, ["move AAkP1 FI"], "{folder} {n}");
        }
    }
}

/// (The fork, #134.) One sent from here follows the server out of Drafts whichever page comes first,
/// with a Message-ID in the answer or without, moved here meanwhile, over a save, and with the pages
/// in one run or two. Listed there, it is a message as any other: a move of it then stands.
#[test]
fn a_draft_sent_follows_the_server_out_of_drafts_in_any_order() {
    for way in [Way::Before, Way::Now] {
        for (folder, kind) in [("FS", FolderKind::Sent), ("FT", FolderKind::Deleted)] {
            for (n, pages) in both_orders(folder, "AAkD1").iter().enumerate() {
                for runs in [1, 2] {
                    let why = format!("{way:?} {folder} {n} {runs}");
                    let (mut s, account, id) = just_sent(way);
                    act(&mut s, account, id, "move");
                    saved_and_read(&mut s);
                    assert_eq!(s.mailbox.message(id).unwrap().server.as_ref().unwrap().sent_draft, SentDraft::Sent, "{why}");
                    if runs == 1 {
                        run(&mut s, account, 60, pages, true);
                    } else {
                        // (The first run cut off before every folder was read.)
                        run(&mut s, account, 60, &pages[..1], false);
                        saved_and_read(&mut s);
                        run(&mut s, account, 120, &pages[1..], true);
                    }
                    let m = s.mailbox.message(id).unwrap();
                    assert_eq!(Some(m.folder), s.mailbox.folder_of_kind(account, kind), "{why}");
                    assert!(!m.draft && m.server.as_ref().unwrap().sent_draft.is_no(), "{why}");
                    let (sends, ups, _) = state(&s, account);
                    assert!(sends.is_empty() && ups.is_empty(), "{why}: {sends:?} {ups:?}");

                    act(&mut s, account, id, "move");
                    let afresh = MessagePage { folder: folder.into(), afresh: true, ..Default::default() };
                    let other = if folder == "FS" { "FT" } else { "FS" };
                    run(&mut s, account, 180, &[afresh, listed(other, "AAkD1", false)], true);
                    assert_eq!(state(&s, account).1, ["move AAkD1 FI"], "{why}");
                }
            }
        }
    }
}

/// (The fork, #134.) Put elsewhere here and back into Sent Items, a draft just sent that a listing
/// afresh still has in Drafts, as a draft, is the message sent: it never left Drafts to come back.
#[test]
fn one_sent_that_never_left_drafts_is_no_draft_again() {
    for way in [Way::Before, Way::Now] {
        let (mut s, account, id) = just_sent(way);
        act(&mut s, account, id, "move");
        let sent = s.mailbox.folder_of_kind(account, FolderKind::Sent).unwrap();
        s.run("mail.move", &json!({"ids": [id], "folder": sent})).unwrap();
        run(&mut s, account, 60, &[MessagePage { afresh: true, ..listed("FD", "AAkD1", true) }], true);
        let m = s.mailbox.message(id).unwrap();
        assert_eq!((m.folder, m.draft), (sent, false), "{way:?}");
    }
}

/// (The fork, #134.) Held in the Outbox as its answer was lost, a draft saved here went once the
/// server has it elsewhere and no draft, whichever page comes first, and is held no more (#144); still
/// a draft there, never a draft saved here, or listed under a new id, it stays, and stays held.
#[test]
fn one_whose_answer_was_lost_leaves_the_outbox_once_it_went() {
    for (saved_here, draft, filed) in [(true, false, "AAkP1"), (true, true, "AAkP1"), (false, false, "AAkP1"), (true, false, "AAkS9")] {
        for turned in [false, true] {
            let (mut s, account) = start();
            let outbox = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
            let id = plain(&mut s, account);
            let m = s.mailbox.message_mut(id).unwrap();
            m.folder = outbox;
            m.set_held("It may have been sent".into(), false);
            m.server_draft = saved_here.then(|| ServerDraft { marker: "mc-1".into(), ..Default::default() });
            let mut pages = [left("AAkP1"), listed("FS", filed, draft)];
            if turned {
                pages.reverse();
            }
            run(&mut s, account, 60, &pages, true);
            let went = saved_here && !draft && filed == "AAkP1";
            let kind = if went { FolderKind::Sent } else { FolderKind::Outbox };
            let why = format!("saved here {saved_here} draft {draft} {filed} turned {turned}");
            let m = s.mailbox.message(id).unwrap();
            assert_eq!(Some(m.folder), s.mailbox.folder_of_kind(account, kind), "{why}");
            assert_eq!(m.held.is_empty(), went, "{why}");
            assert_eq!(m.server_draft.is_some(), saved_here && !went, "{why}");
            assert!(state(&s, account).0.is_empty(), "{why}");
            if !went {
                continue;
            }
            // (#149) Put in the Outbox then, it isn't sent, nor once Sent Items has it no more.
            act(&mut s, account, id, "outbox");
            assert!(state(&s, account).0.is_empty(), "{why}");
            saved_and_read(&mut s);
            assert!(state(&s, account).0.is_empty(), "{why}");
            run(&mut s, account, 120, &[MessagePage { folder: "FS".into(), removed: vec!["AAkP1".into()], ..Default::default() }], true);
            assert!(state(&s, account).0.is_empty(), "{why}");
        }
    }
}

/// (The fork, #134.) Nothing is written for a message not sent so, and a mailbox from before, or with
/// a word of a later version, opens.
#[test]
fn the_record_of_a_send_is_written_only_when_there_is_one() {
    let server = |sent_draft| ServerMessage { id: "AAkD1".into(), sent_draft, ..Default::default() };
    assert!(serde_json::to_value(server(SentDraft::No)).unwrap().get("sentDraft").is_none());
    for sent_draft in [SentDraft::No, SentDraft::Sent, SentDraft::Left] {
        let written = serde_json::to_value(server(sent_draft)).unwrap();
        assert_eq!(serde_json::from_value::<ServerMessage>(written).unwrap(), server(sent_draft));
    }
    let later = json!({"id": "AAkD1", "sentDraft": "another"});
    assert_eq!(serde_json::from_value::<ServerMessage>(later).unwrap(), server(SentDraft::No));
}

/// (The fork, #143.) A draft just sent, moved, flagged and put in a category here, all before the
/// server says that it left Drafts.
fn moved_and_marked(way: Way) -> (Session, Id, Id) {
    let (mut s, account, id) = just_sent(way);
    act(&mut s, account, id, "move");
    act(&mut s, account, id, "flag");
    s.mailbox.message_mut(id).unwrap().categories = vec!["Red category".into()];
    (s, account, id)
}

/// (The fork, #143.) Moved and marked here before it left Drafts, or before a listing afresh hadn't it
/// there any more, it stays through runs that end before Sent Items lists it, and is the one Sent Items then lists, with its marks; but for one
/// without a Message-ID listed under a new id, which nothing tells it by.
#[test]
fn a_draft_sent_and_moved_early_keeps_its_marks_until_sent_items_lists_it() {
    for way in [Way::Before, Way::Now] {
        for (filed, gone) in FILED.into_iter().flat_map(|filed| [(filed, left("AAkD1")), (filed, unlisted())]) {
            let why = format!("{way:?} {filed} afresh {}", gone.afresh);
            let (mut s, account, id) = moved_and_marked(way);
            let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
            run(&mut s, account, 0, &[gone], true);
            saved_and_read(&mut s);
            run(&mut s, account, 60, &[], true);
            let m = s.mailbox.message(id).unwrap();
            assert_eq!((m.folder, m.flag, m.categories.len()), (inbox, FlagStatus::Flagged, 1), "{why}");
            let (sends, ups, _) = state(&s, account);
            assert!(sends.is_empty() && ups.is_empty(), "{why}: {sends:?} {ups:?}");

            run(&mut s, account, 120, &[listed("FS", filed, false)], true);
            if way == Way::Before && filed != "AAkD1" {
                // Its copy is a message of its own, never taken for it; it goes when its time is up.
                assert_eq!(s.mailbox.message(id).unwrap().folder, inbox, "{why}");
                assert!(matches!(&in_sent(&s, account)[..], [(other, server)] if *other != id && server == filed), "{why}");
                run(&mut s, account, SENT_LISTED_WITHIN, &[], true);
                assert!(s.mailbox.message(id).is_none(), "{why}");
                assert_eq!(s.mailbox.messages.len(), 1, "{why}");
                continue;
            }
            assert_eq!(in_sent(&s, account), [(id, filed.to_string())], "{why}");
            assert_eq!(s.mailbox.messages.len(), 1, "{why}");
            let m = s.mailbox.message(id).unwrap();
            assert_eq!((m.flag, &m.categories[..]), (FlagStatus::Flagged, &["Red category".to_string()][..]), "{why}");
            assert!(m.server.as_ref().is_some_and(|s| !s.gone && s.sent_draft.is_no() && s.filing.is_none()), "{why}");
            assert_eq!(state(&s, account).1, ["marks"], "{why}");
        }
    }
}

/// (The fork, #143.) Never listed, it was deleted there: it stays no longer than the wait.
#[test]
fn a_draft_sent_and_moved_early_goes_when_its_time_is_up() {
    for way in [Way::Before, Way::Now] {
        let (mut s, account, id) = moved_and_marked(way);
        run(&mut s, account, 0, &[left("AAkD1")], true);
        run(&mut s, account, SENT_LISTED_WITHIN - 1, &[], true);
        assert!(s.mailbox.message(id).is_some(), "{way:?}");
        run(&mut s, account, SENT_LISTED_WITHIN, &[], true);
        assert!(s.mailbox.messages.is_empty(), "{way:?}");
    }
}

/// (The fork, #143.) Two moved here that wait by one Message-ID: a copy listed under a new id is
/// taken for neither, and neither waits on.
#[test]
fn two_moved_early_that_cannot_be_told_apart_are_not_matched() {
    let (mut s, account, one) = just_sent(Way::Now);
    let two = send(&mut s, account, "AAkD2", Way::Now);
    for id in [one, two] {
        act(&mut s, account, id, "move");
    }
    run(&mut s, account, 0, &[left("AAkD1"), left("AAkD2"), listed("FS", "AAkS9", false)], false);
    assert!(matches!(&in_sent(&s, account)[..], [(id, _)] if *id != one && *id != two));
    run(&mut s, account, 60, &[], true);
    assert_eq!(s.mailbox.messages.len(), 1);
}

/// (The fork, #134.) Out of Drafts by a move the server made, or a copy the server made of it: no
/// record of a send goes with it.
#[test]
fn neither_a_move_made_there_nor_a_copy_has_the_record_of_the_send() {
    let done = |s: &mut Session, account: Id, wanted: fn(&MessageChange) -> bool, id: &str| {
        let change = super::super::graph_up::message_changes(s, account, 100).0.into_iter().find(wanted).unwrap();
        let outcome = mailcraft_model::sync::MessageOutcome::Done { categories: None, flag: None, folder: "FI".into(), id: id.into() };
        let done = mailcraft_model::sync::MessageChangeDone { change, outcome, there: None };
        assert!(super::super::graph_up::message_done(&mut s.mailbox, account, &done, &mut Default::default(), T));
    };
    let record = |s: &Session, id: Id| {
        let server = s.mailbox.message(id).unwrap().server.clone().unwrap();
        (server.folder, server.sent_draft, server.filing.is_some())
    };
    let (mut s, account, id) = just_sent(Way::Now);
    act(&mut s, account, id, "move");
    assert_eq!(record(&s, id), ("FD".into(), SentDraft::Sent, true));
    done(&mut s, account, |c| matches!(c, MessageChange::Move { .. }), "");
    assert_eq!(record(&s, id), ("FI".into(), SentDraft::No, false));

    let (mut s, account, id) = just_sent(Way::Now);
    act(&mut s, account, id, "copy");
    done(&mut s, account, |c| matches!(c, MessageChange::Copy { .. }), "AAkC1");
    let copy = s.mailbox.messages.values().find(|m| m.id != id).unwrap().id;
    assert_eq!(record(&s, copy), ("FI".into(), SentDraft::No, false));
    assert_eq!(record(&s, id), ("FD".into(), SentDraft::Sent, true));
}

/// (The fork, #144.) Its answer lost and moved out of the Outbox here, it stays where it was put, and
/// is held no more once the server says that it went; not while it is still a draft there.
#[test]
fn one_whose_answer_was_lost_is_held_no_more_where_it_was_moved() {
    for draft in [false, true] {
        let (mut s, account) = start();
        let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
        let id = plain(&mut s, account);
        let m = s.mailbox.message_mut(id).unwrap();
        m.folder = inbox;
        m.set_held("It may have been sent".into(), false);
        m.server_draft = Some(ServerDraft { marker: "mc-1".into(), ..Default::default() });
        run(&mut s, account, 60, &[left("AAkP1"), listed("FS", "AAkP1", draft)], true);
        let m = s.mailbox.message(id).unwrap();
        assert_eq!((m.folder, m.held.is_empty()), (inbox, !draft));
    }
}

/// (The fork, #143.) A listing of Drafts afresh, whole, that has nothing.
fn unlisted() -> MessagePage {
    MessagePage { folder: "FD".into(), afresh: true, link: "https://graph.example/d".into(), caught_up: true, ..Default::default() }
}

/// (The fork, #146.) Sent, and moved to the Outbox here: never sent again, with a Message-ID or
/// without, whether the server said that it left Drafts or a listing merely hadn't it, over a save, and
/// listed in Sent Items under its id, a new one or not at all.
#[test]
fn one_sent_that_is_put_in_the_outbox_is_never_sent_again() {
    for way in [Way::Before, Way::Now] {
        for gone in [left("AAkD1"), unlisted()] {
            for filed in [Some("AAkD1"), Some("AAkS9"), None] {
                let why = format!("{way:?} afresh {} {filed:?}", gone.afresh);
                let (mut s, account, id) = just_sent(way);
                act(&mut s, account, id, "outbox");
                run(&mut s, account, 0, std::slice::from_ref(&gone), true);
                assert!(state(&s, account).0.is_empty(), "{why}");
                saved_and_read(&mut s);
                run(&mut s, account, 60, &[], true);
                assert!(state(&s, account).0.is_empty(), "{why}");
                let pages: Vec<MessagePage> = filed.iter().map(|filed| listed("FS", filed, false)).collect();
                for after in [SENT_LISTED_WITHIN, 2_000] {
                    run(&mut s, account, after, if after == 2_000 { &[] } else { &pages }, true);
                    assert!(state(&s, account).0.is_empty(), "{why} {after}");
                }
                assert_eq!(in_sent(&s, account).into_iter().map(|(_, id)| id).collect::<Vec<_>>(), filed.into_iter().collect::<Vec<_>>(), "{why}");
            }
        }
        // Listed in Sent Items before it is put there, and deleted on the server then.
        let (mut s, account, id) = just_sent(way);
        run(&mut s, account, 0, &[left("AAkD1"), listed("FS", "AAkD1", false)], true);
        act(&mut s, account, id, "outbox");
        run(&mut s, account, 60, &[MessagePage { folder: "FS".into(), removed: vec!["AAkD1".into()], ..Default::default() }], true);
        assert!(state(&s, account).0.is_empty(), "{way:?}");
    }
}

/// (The fork, #146.) One in the Outbox that no answer said was sent goes as ever, once, though its draft
/// is gone from the server.
#[test]
fn one_never_sent_still_goes_from_the_outbox_once() {
    for gone in [left("AAkP1"), unlisted()] {
        let (mut s, account) = start();
        let outbox = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
        let id = plain(&mut s, account);
        let m = s.mailbox.message_mut(id).unwrap();
        m.folder = outbox;
        m.to = vec![Address::new("Kit", "kit@example.org")];
        m.server_draft = Some(ServerDraft { marker: "mc-1".into(), ..Default::default() });
        for after in [0, 60] {
            run(&mut s, account, after, std::slice::from_ref(&gone), true);
            saved_and_read(&mut s);
            assert_eq!(state(&s, account).0, [id], "afresh {} {after}", gone.afresh);
        }
        super::super::graph_send::send_done(&mut s.mailbox, account, &answer(id, "AAkP1", Way::Now), mailcraft_i18n::Lang::English, &mut Vec::new());
        assert!(state(&s, account).0.is_empty(), "afresh {}", gone.afresh);
    }
}

/// (The fork, #143.) A listing of Drafts afresh that hasn't it is no word that it left: it waits from the
/// first of them, no longer for the next, and is the message sent, where it was put, when it is
/// listed there again.
#[test]
fn one_sent_that_a_listing_afresh_misses_waits_as_long_and_no_longer() {
    for way in [Way::Before, Way::Now] {
        for again in [false, true] {
            let (mut s, account, id) = moved_and_marked(way);
            let folder = s.mailbox.message(id).unwrap().folder;
            for after in [0, 600, SENT_LISTED_WITHIN - 1] {
                run(&mut s, account, after, &[unlisted()], true);
                assert_eq!(s.mailbox.message(id).unwrap().server.as_ref().unwrap().sent_draft, SentDraft::Sent, "{way:?} {after}");
            }
            if again {
                run(&mut s, account, SENT_LISTED_WITHIN - 1, &[MessagePage { afresh: true, ..listed("FD", "AAkD1", true) }], true);
            }
            run(&mut s, account, SENT_LISTED_WITHIN, &[], true);
            assert_eq!(s.mailbox.message(id).map(|m| (m.folder, m.draft, m.flag)), again.then_some((folder, false, FlagStatus::Flagged)), "{way:?}");
        }
    }
    // One in Sent Items here too, by its Message-ID.
    let (mut s, account, id) = just_sent(Way::Now);
    run(&mut s, account, 0, &[unlisted()], true);
    assert_eq!(in_sent(&s, account), [(id, "AAkD1".to_string())]);
    run(&mut s, account, 60, &[listed("FS", "AAkS9", false)], true);
    assert_eq!(in_sent(&s, account), [(id, "AAkS9".to_string())]);
}

/// (The fork, #143.) While a listing of Drafts afresh goes on, one it hasn't had yet isn't taken for a
/// message of its Message-ID in Sent Items: it is in a page to come.
#[test]
fn one_still_to_be_listed_in_drafts_is_not_matched_by_its_message_id() {
    let (mut s, account, id) = moved_and_marked(Way::Now);
    let first = MessagePage { caught_up: false, ..unlisted() };
    run(&mut s, account, 60, &[first, listed("FS", "AAkS9", false), listed("FD", "AAkD1", true)], true);
    let server = s.mailbox.message(id).unwrap().server.clone().unwrap();
    assert_eq!((server.id.as_str(), server.gone, server.sent_draft), ("AAkD1", false, SentDraft::Sent));
}

/// (The fork, #143.) One never sent from here that a listing of Drafts afresh hasn't goes at once.
#[test]
fn one_never_sent_that_a_listing_afresh_misses_goes_at_once() {
    for draft in [false, true] {
        let (mut s, account) = start();
        let id = plain(&mut s, account);
        s.mailbox.message_mut(id).unwrap().draft = draft;
        run(&mut s, account, 0, &[unlisted()], true);
        assert!(s.mailbox.messages.is_empty(), "draft {draft}");
    }
}

/// (The fork, #145.) Deleted for good here, which the server refused, and still in Drafts there: put back
/// with the record of its sending, which lasts through a listing and a move here, and by which it is
/// known in Sent Items. Outside Drafts by then, it has none.
#[test]
fn one_sent_whose_delete_was_refused_keeps_the_record_while_it_is_in_drafts() {
    for way in [Way::Before, Way::Now] {
        for moved in [false, true] {
            for (folder, draft) in [("FD", true), ("FD", false), ("FI", false), ("FT", true)] {
                let why = format!("{way:?} moved {moved} {folder} draft {draft}");
                let (mut s, account, id) = just_sent(way);
                if moved {
                    act(&mut s, account, id, "move");
                }
                act(&mut s, account, id, "delete");
                assert!(s.mailbox.messages.is_empty(), "{why}");
                saved_and_read(&mut s);
                let changes = super::super::graph_up::message_changes(&s, account, 100).0;
                let change = changes.into_iter().find(|c| matches!(c, MessageChange::Delete { .. })).unwrap();
                let there = listed(folder, "AAkD1", draft).messages.pop().map(Box::new);
                let outcome = mailcraft_model::sync::MessageOutcome::Refused { status: 403 };
                let done = mailcraft_model::sync::MessageChangeDone { change, outcome, there };
                assert!(super::super::graph_up::message_done(&mut s.mailbox, account, &done, &mut Default::default(), T), "{why}");

                let record = |s: &Session| {
                    let m = s.mailbox.messages.values().next().unwrap();
                    let server = m.server.as_ref().unwrap();
                    (m.id, m.draft, server.sent_draft, server.filing.as_ref().map(|f| f.message_id.clone()))
                };
                let (id, _, sent_draft, filing) = record(&s);
                if folder != "FD" {
                    assert_eq!((sent_draft, filing), (SentDraft::No, None), "{why}");
                    continue;
                }
                let named = (way == Way::Now).then(|| MID.to_string());
                assert_eq!((sent_draft, filing), (SentDraft::Sent, named.clone()), "{why}");
                run(&mut s, account, 30, &[listed("FD", "AAkD1", draft)], true);
                assert_eq!(record(&s), (id, false, SentDraft::Sent, named), "{why}");
                act(&mut s, account, id, "move");
                run(&mut s, account, 60, &[left("AAkD1")], true);
                run(&mut s, account, 120, &[listed("FS", "AAkD1", false)], true);
                assert_eq!(in_sent(&s, account), [(id, "AAkD1".to_string())], "{why}");
            }
        }
    }
}

/// (The fork, #149.) An Exchange server account's stays in the Outbox though the server has its draft
/// elsewhere, no draft any more: held, also when no answer came yet, and not sent when it is moved out
/// of there and back.
#[test]
fn one_that_may_have_gone_and_stays_in_the_outbox_is_held() {
    for held in [false, true] {
        let (mut s, account) = start();
        s.mailbox.accounts[0].kind = AccountKind::Exchange;
        let outbox = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
        let id = plain(&mut s, account);
        let m = s.mailbox.message_mut(id).unwrap();
        (m.folder, m.sending) = (outbox, !held);
        if held {
            m.set_held("It may have been sent".into(), false);
        }
        m.server_draft = Some(ServerDraft { marker: "mc-1".into(), ..Default::default() });
        run(&mut s, account, 60, &[listed("FS", "AAkP1", false)], true);
        let m = s.mailbox.message(id).unwrap();
        assert_eq!((m.folder, m.held.is_empty(), m.held_unsent), (outbox, false, false), "held {held}");
        act(&mut s, account, id, "move");
        act(&mut s, account, id, "outbox");
        assert!(state(&s, account).0.is_empty(), "held {held}");
    }
}

/// Out of `from` on the server, by a word that it left or a listing afresh without it.
fn out_of(from: &str, id: &str) -> [MessagePage; 2] {
    let page = MessagePage { folder: from.into(), ..Default::default() };
    [
        MessagePage { removed: vec![id.into()], ..page.clone() },
        MessagePage { afresh: true, link: "https://graph.example/d".into(), caught_up: true, ..page },
    ]
}

/// (The fork, #149, #150.) Mail of the server's put in the Outbox here is never sent, nor once the
/// server has it no more, in whatever folder it last was there: a lost send confirmed since, one sent
/// as any other, and one received.
#[test]
fn mail_of_the_servers_put_in_the_outbox_is_never_sent_once_it_is_gone_there() {
    for what in ["lost send", "sent", "received"] {
        for last in ["FS", "FI", "FT"] {
            for n in 0..2 {
                let why = format!("{what} {last} {n}");
                let (mut s, account) = start();
                let (id, server) = match what {
                    "lost send" => {
                        let outbox = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
                        let id = plain(&mut s, account);
                        let m = s.mailbox.message_mut(id).unwrap();
                        m.folder = outbox;
                        m.set_held("It may have been sent".into(), false);
                        m.server_draft = Some(ServerDraft { marker: "mc-1".into(), ..Default::default() });
                        (id, "AAkP1")
                    }
                    "sent" => (send(&mut s, account, "AAkD1", Way::Now), "AAkD1"),
                    _ => {
                        run(&mut s, account, 0, &[listed("FI", "AAkR1", false)], true);
                        (*s.mailbox.messages.keys().next().unwrap(), "AAkR1")
                    }
                };
                if what != "received" {
                    run(&mut s, account, 0, &[left(server), listed("FS", server, false)], true);
                }
                // Moved there by another program.
                run(&mut s, account, 30, &[listed(last, server, false)], true);
                let m = s.mailbox.message_mut(id).unwrap();
                (m.unfetched, m.to) = (false, vec![Address::new("Kit", "kit@example.org")]);
                assert_eq!(m.server.as_ref().map(|s| s.folder.as_str()), Some(last), "{why}");
                act(&mut s, account, id, "outbox");
                assert!(s.mailbox.message(id).unwrap().held.is_empty() && state(&s, account).0.is_empty(), "{why}");
                for after in [60, 2_000] {
                    run(&mut s, account, after, &out_of(last, server)[n..=n], true);
                    assert!(state(&s, account).0.is_empty(), "{why} {after}");
                    saved_and_read(&mut s);
                }
                assert!(s.mailbox.messages.is_empty(), "{why}: gone, as from any folder");
            }
        }
    }
}

/// (The fork, #150.) What the owner queued and never sent still goes, once: a draft saved here whose
/// copy on the server is gone, by its marker or by a change still to go up, and one that never was there.
#[test]
fn what_was_queued_here_still_goes_once_its_server_copy_is_gone() {
    let marked = ServerDraft { marker: "mc-1".into(), ..Default::default() };
    let changed = ServerDraft { pending: true, ..Default::default() };
    for (saved, there) in [(Some(marked), true), (Some(changed), true), (None, false)] {
        for gone in out_of("FD", "AAkP1") {
            let why = format!("{saved:?} afresh {}", gone.afresh);
            let (mut s, account) = start();
            let outbox = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
            let id = plain(&mut s, account);
            let m = s.mailbox.message_mut(id).unwrap();
            (m.folder, m.to) = (outbox, vec![Address::new("Kit", "kit@example.org")]);
            m.server_draft = saved.clone();
            if !there {
                m.server = None;
            }
            for after in [0, 60] {
                run(&mut s, account, after, std::slice::from_ref(&gone), true);
                saved_and_read(&mut s);
                assert_eq!(state(&s, account).0, [id], "{why} {after}");
            }
            super::super::graph_send::send_done(
                &mut s.mailbox,
                account,
                &answer(id, "AAkP1", Way::Now),
                mailcraft_i18n::Lang::English,
                &mut Vec::new(),
            );
            assert!(state(&s, account).0.is_empty(), "{why}");
        }
    }
}

/// (The fork, #158.) A draft begun elsewhere, written in here and held in the Outbox by a version that
/// gave it no marker, is the owner's: with its draft gone from the server it stays, as it was written,
/// held and not sent. Not one never written in here, one held no more, nor one that went.
#[test]
fn one_written_here_and_held_without_a_marker_stays_once_its_draft_is_gone() {
    for case in ["written", "never written", "not held", "went"] {
        for gone in out_of(if case == "went" { "FS" } else { "FD" }, "AAkP1") {
            let why = format!("{case} afresh {}", gone.afresh);
            let (mut s, account) = start();
            let outbox = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
            let id = plain(&mut s, account);
            let m = s.mailbox.message_mut(id).unwrap();
            (m.folder, m.to) = (outbox, vec![Address::new("Kit", "kit@example.org")]);
            m.body = Body { text: "Written here alone.".into(), html: None };
            let marker = if case == "went" { "mc-1".to_string() } else { String::new() };
            m.server_draft = Some(ServerDraft { marker, saves: u32::from(case != "never written"), ..Default::default() });
            if case != "not held" {
                m.set_held("It wasn't sent".into(), false);
            }
            if case == "went" {
                run(&mut s, account, 0, &[left("AAkP1"), listed("FS", "AAkP1", false)], true);
                act(&mut s, account, id, "outbox");
                let m = s.mailbox.message_mut(id).unwrap();
                assert!(m.server_draft.is_none(), "{why}");
                m.set_held("Held by its owner's mailbox".into(), false);
            }
            for after in [30, 60, 2_000] {
                saved_and_read(&mut s);
                run(&mut s, account, after, std::slice::from_ref(&gone), true);
                assert!(state(&s, account).0.is_empty(), "{why} {after}");
                assert_eq!(super::super::graph_send::waiting(&s, account), 0, "{why} {after}");
                let kept = s.mailbox.message(id).map(|m| (m.folder, m.body.text.as_str(), m.held.is_empty(), m.draft));
                assert_eq!(kept, (case == "written").then_some((outbox, "Written here alone.", false, false)), "{why} {after}");
            }
        }
    }
}

#[path = "graph_sent_wait_tests.rs"]
mod wait_tests;
