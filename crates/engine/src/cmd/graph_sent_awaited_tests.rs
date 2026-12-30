// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1175: a draft sent here that the server says left Drafts a run before it lists it in Sent Items,
//! under the id it had or a new one, stays. And in no order of events is anything sent again, deleted
//! on the server, lost or doubled for good that wasn't before: each is run beside the same with an
//! answer that says no Message-ID, which goes the way every message went before (`Way::Before`).

use mailcraft_model::sync::{DraftDone, MessageChange, SendDone, SendOutcome, ServerDraft};
use mailcraft_model::{Address, FlagStatus, ServerFolder};
use serde_json::json;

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
        assert_eq!((m.body.text.as_str(), m.unfetched), ("As written here.", filed != "AAkD1"));
        assert_eq!(state(&s, account).1, ["marks"], "the flag goes up to it");
        // From then on it is a message as any other.
        run(&mut s, account, 180, &[MessagePage { folder: "FS".into(), removed: vec![filed.into()], ..Default::default() }], true);
        assert!(s.mailbox.messages.is_empty());
    }
}

/// What is done while it waits: nothing is sent or deleted on the server, and once it is listed the
/// server's copy is in Sent Items once. It ends as it did for a message marked gone in a run that
/// was cut off before Sent Items was read, the one time there was such a message to do it with; but
/// for one put in the Outbox, which was then sent again.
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
                    let ((sends, ups_then, here_then), _) = end(Way::Before);
                    if what == "outbox" && filed != "AAkD1" {
                        assert_eq!(sends.len(), 1, "{why}: sent again, as it was");
                    } else {
                        assert_eq!((sends.len(), &here_then), (0, &here), "{why}");
                    }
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
/// server has it elsewhere and no draft, whichever page comes first; still a draft there, or never a
/// draft saved here, it stays held.
#[test]
fn one_whose_answer_was_lost_leaves_the_outbox_once_it_went() {
    for (saved_here, draft) in [(true, false), (true, true), (false, false)] {
        for turned in [false, true] {
            let (mut s, account) = start();
            let outbox = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
            let id = plain(&mut s, account);
            let m = s.mailbox.message_mut(id).unwrap();
            m.folder = outbox;
            m.set_held("It may have been sent".into(), false);
            m.server_draft = saved_here.then(|| ServerDraft { marker: "mc-1".into(), ..Default::default() });
            let mut pages = [left("AAkP1"), listed("FS", "AAkP1", draft)];
            if turned {
                pages.reverse();
            }
            run(&mut s, account, 60, &pages, true);
            let went = saved_here && !draft;
            let kind = if went { FolderKind::Sent } else { FolderKind::Outbox };
            let why = format!("saved here {saved_here} draft {draft} turned {turned}");
            assert_eq!(Some(s.mailbox.message(id).unwrap().folder), s.mailbox.folder_of_kind(account, kind), "{why}");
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
