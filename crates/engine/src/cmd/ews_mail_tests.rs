// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An Exchange server account (#252, E6), as the engine works out what a host should read and
//! takes in what it brings back, with results made by hand. (Against `mailcraft-ews`'s stand-in:
//! `apps/mailcraft/src/ews_mail_flow.rs`.)

use mailcraft_model::sync::{EwsFolderDeltas, EwsMessagePage, GraphFetched, GraphFolder, GraphMessage, ReadState, ServerMessage};
use mailcraft_model::{Address, FlagStatus, Message};
use serde_json::json;

use super::*;

const ME: &str = "ada@example.org";
const URL: &str = "https://exchange.example.org/EWS/Exchange.asmx";

fn session() -> (Session, Id) {
    let mut s = Session::empty();
    let added = s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": URL}})).unwrap();
    (s, added["id"].as_u64().unwrap())
}

fn folder(id: &str, parent: &str, name: &str, kind: FolderKind) -> GraphFolder {
    GraphFolder { id: id.into(), parent: parent.into(), name: name.into(), kind, ..Default::default() }
}

fn folders() -> Vec<GraphFolder> {
    vec![
        folder("F1", "", "Inbox", FolderKind::Inbox),
        folder("F2", "", "Sent Items", FolderKind::Sent),
        folder("F3", "F5", "Apollo", FolderKind::Custom),
        folder("F5", "", "Projects", FolderKind::Custom),
    ]
}

fn mail(id: &str, subject: &str, received: i64) -> GraphMessage {
    GraphMessage {
        server: ServerMessage { id: id.into(), size: 1_200, change_key: "CK1".into(), ..Default::default() },
        message_id: format!("{id}@example.org"),
        subject: subject.into(),
        from: Address::new("Zoe Park", "zoe@example.org"),
        to: vec![Address::new("Ada", ME)],
        sent: received - 60,
        received,
        preview: format!("About {subject}"),
        ..Default::default()
    }
}

fn piece(account: Id) -> EwsMailResult {
    EwsMailResult { account, email: ME.into(), url: URL.into(), partial: true, ..Default::default() }
}

fn page(folder: &str, messages: Vec<GraphMessage>, afresh: bool, last: bool) -> EwsMessagePage {
    EwsMessagePage { folder: folder.into(), messages, afresh, last, ..Default::default() }
}

/// The folder list, as a first read brings it.
fn list(s: &mut Session, account: Id) {
    let deltas = EwsFolderDeltas { changed: folders(), afresh: true, ..Default::default() };
    apply_ews_mail(s, EwsMailResult { folders: Some(deltas), hierarchy: "HIER-1".into(), ..piece(account) }).unwrap();
}

/// The page as the host makes it: read from where the folder is now (unless it begins afresh) and
/// going on from `state_after`.
fn next(s: &Session, account: Id, mut page: EwsMessagePage, state_after: &str) -> EwsMessagePage {
    if !page.afresh && page.from.is_empty() {
        page.from = s.mailbox.folder_by_server(account, &page.folder).map(|_| state_of(s, account, &page.folder)).unwrap_or_default();
    }
    page.state = state_after.into();
    page
}

/// One page of a folder with its state, more to come.
fn read(s: &mut Session, account: Id, page: EwsMessagePage, state_after: &str) -> Value {
    let page = next(s, account, page, state_after);
    apply_ews_mail(s, EwsMailResult { pages: vec![page], ..piece(account) }).unwrap()
}

/// The run's last piece.
fn end(s: &mut Session, account: Id, whole: bool) -> Value {
    apply_ews_mail(s, EwsMailResult { whole, partial: false, ..piece(account) }).unwrap()
}

fn here<'s>(s: &'s Session, account: Id, id: &str) -> Option<&'s Message> {
    s.mailbox.messages.values().map(|m| &**m).find(|m| m.account == account && m.server.as_ref().is_some_and(|server| server.id == id))
}

fn state_of(s: &Session, account: Id, server: &str) -> String {
    let id = s.mailbox.folder_by_server(account, server).unwrap();
    s.mailbox.folder(id).unwrap().server.as_ref().unwrap().sync_state.clone()
}

#[test]
fn the_first_request_reads_everything_from_the_start() {
    let (s, account) = session();
    let request = ews_mail_request(&s, account, false).unwrap();
    assert_eq!((request.url.as_str(), request.email.as_str()), (URL, ME));
    assert!(request.list_folders && request.hierarchy.is_empty() && request.states.is_empty());
    assert_eq!(request.scope, EwsScope::All);
    // A light run of an account with nothing yet still reads the folder list.
    assert!(ews_mail_request(&s, account, true).unwrap().list_folders);
    assert!(ews_inbox_request(&s, account).is_none(), "no Inbox of the server's yet");
    // The request names no password and, in debug output, no address.
    assert!(!format!("{request:?}").contains("exchange.example.org"));
}

#[test]
fn the_folders_and_the_first_pages_come_in_with_the_states_that_go_on_from_them() {
    let (mut s, account) = session();
    list(&mut s, account);
    assert_eq!(s.mailbox.account(account).unwrap().ews.as_ref().unwrap().hierarchy, "HIER-1");
    let apollo = s.mailbox.folder_by_server(account, "F3").unwrap();
    let projects = s.mailbox.folder_by_server(account, "F5").unwrap();
    assert_eq!(s.mailbox.folder(apollo).unwrap().parent, Some(projects), "a folder lies in the one it is listed under, whichever comes first");
    let said = read(&mut s, account, page("F1", vec![mail("A1", "Kickoff", 1_000), mail("A2", "Budget", 2_000)], true, false), "S-1");
    assert_eq!(said["new"], 2);
    let kickoff = here(&s, account, "A1").unwrap();
    assert!(kickoff.unfetched && kickoff.body.text == "About Kickoff" && kickoff.subject == "Kickoff");
    assert_eq!(kickoff.server.as_ref().unwrap().change_key, "CK1");
    assert_eq!(state_of(&s, account, "F1"), "S-1");
    // The next page goes on from it, and a folder whose pages haven't ended hasn't had its first round.
    let request = ews_mail_request(&s, account, false).unwrap();
    assert!(request.states.iter().any(|st| st.folder == "F1" && st.state == "S-1"));
    assert!(request.states.iter().any(|st| st.folder == "F2" && st.state.is_empty()), "a folder not read yet is read from its start");
    assert_eq!(request.hierarchy, "HIER-1");
    read(&mut s, account, page("F1", vec![mail("A3", "Agenda", 3_000)], false, true), "S-2");
    assert_eq!(state_of(&s, account, "F1"), "S-2");
    let inbox = s.mailbox.folder_by_server(account, "F1").unwrap();
    assert!(s.mailbox.folder(inbox).unwrap().server.as_ref().unwrap().round_ended);
    assert_eq!(s.mailbox.messages.values().filter(|m| m.folder == inbox).count(), 3);
    // A light run reads the Inbox and the folder on screen, and its states are those alone.
    let light = ews_mail_request(&s, account, true).unwrap();
    assert!(!light.list_folders);
    assert_eq!(light.states.iter().map(|st| st.folder.as_str()).collect::<Vec<_>>(), vec!["F1"]);
    let pass = ews_inbox_request(&s, account).unwrap();
    assert!(pass.inbox_pass && pass.states.len() == 1 && !pass.list_folders);
}

#[test]
fn a_delta_changes_what_changed_and_what_left_goes_when_the_run_ends_well() {
    let (mut s, account) = session();
    list(&mut s, account);
    read(
        &mut s,
        account,
        page("F1", vec![mail("A1", "Kickoff", 1_000), mail("A2", "Budget", 2_000), mail("A3", "Agenda", 3_000)], true, true),
        "S-1",
    );
    end(&mut s, account, true);
    let mut edited = mail("A1", "Kickoff (moved)", 1_000);
    edited.server.change_key = "CK2".into();
    edited.server.flag = FlagStatus::Flagged;
    let delta = EwsMessagePage {
        folder: "F1".into(),
        messages: vec![edited, mail("A4", "Late", 4_000)],
        removed: vec!["A3".into()],
        read: vec![ReadState { id: "A2".into(), read: true }],
        last: true,
        ..Default::default()
    };
    let said = read(&mut s, account, delta, "S-2");
    assert_eq!((said["new"].as_u64(), said["changed"].as_u64(), said["gone"].as_u64()), (Some(1), Some(2), Some(1)));
    // Matched by the item id: one message, with the new change key, not a second one.
    let kickoff = here(&s, account, "A1").unwrap();
    assert_eq!((kickoff.subject.as_str(), kickoff.flag), ("Kickoff", FlagStatus::Flagged));
    assert_eq!(kickoff.server.as_ref().unwrap().change_key, "CK2");
    assert!(here(&s, account, "A2").unwrap().read);
    // Kept until a run that read every folder ends well; then gone.
    assert!(here(&s, account, "A3").is_some_and(|m| m.server.as_ref().unwrap().gone));
    end(&mut s, account, false);
    assert!(here(&s, account, "A3").is_some(), "a run that did not go well removes nothing");
    let said = end(&mut s, account, true);
    assert!(here(&s, account, "A3").is_none());
    assert_eq!(said["removedMessages"], 1);
    // Mail that arrives from now on is new mail, which the lists and the rules sort.
    assert_eq!(state_of(&s, account, "F1"), "S-2");
}

#[test]
fn a_folder_read_afresh_keeps_what_the_server_still_has_and_drops_the_rest() {
    let (mut s, account) = session();
    list(&mut s, account);
    read(&mut s, account, page("F1", vec![mail("A1", "Kickoff", 1_000), mail("A2", "Budget", 2_000)], true, true), "S-1");
    // The one fetched whole keeps its body through a fresh read: it is matched by item id.
    let kickoff = here(&s, account, "A1").unwrap().id;
    let mime = b"From: Zoe Park <zoe@example.org>\r\nTo: Ada <ada@example.org>\r\nSubject: Kickoff\r\nMessage-ID: <A1@example.org>\r\n\r\nThe whole text.\r\n";
    apply_ews_fetch(
        &mut s,
        GraphFetchResult { account, email: ME.into(), fetched: vec![GraphFetched { id: "A1".into(), mime: mime.to_vec() }], ..Default::default() },
    )
    .unwrap();
    assert!(!s.mailbox.message(kickoff).unwrap().unfetched);
    // The server lost its state: the fresh read lists A1 and A3, and not A2.
    let fresh = read(&mut s, account, page("F1", vec![mail("A1", "Kickoff", 1_000), mail("A3", "Agenda", 3_000)], true, true), "S-9");
    assert_eq!((fresh["new"].as_u64(), fresh["gone"].as_u64()), (Some(1), Some(0)));
    assert!(here(&s, account, "A2").is_some_and(|m| m.server.as_ref().unwrap().gone));
    end(&mut s, account, true);
    assert!(here(&s, account, "A2").is_none() && here(&s, account, "A3").is_some());
    let kickoff = here(&s, account, "A1").unwrap();
    assert_eq!(kickoff.id, s.mailbox.message(kickoff.id).unwrap().id);
    assert!(!kickoff.unfetched && kickoff.body.text.contains("The whole text."), "the message fetched whole stays whole");
    assert_eq!(state_of(&s, account, "F1"), "S-9");
}

#[test]
fn a_deleted_folder_goes_with_its_mail_and_a_renamed_one_keeps_where_it_went_on_from() {
    let (mut s, account) = session();
    list(&mut s, account);
    read(&mut s, account, page("F5", vec![mail("P1", "Plan", 1_000)], true, true), "S-P");
    let delta = EwsFolderDeltas {
        changed: vec![folder("F5", "", "Projects (old)", FolderKind::Custom)],
        deleted: vec!["F3".into()],
        afresh: false,
        ..Default::default()
    };
    apply_ews_mail(&mut s, EwsMailResult { folders: Some(delta), hierarchy: "HIER-2".into(), ..piece(account) }).unwrap();
    let projects = s.mailbox.folder_by_server(account, "F5").unwrap();
    assert_eq!(s.mailbox.folder(projects).unwrap().name, "Projects (old)");
    assert_eq!(state_of(&s, account, "F5"), "S-P", "a rename leaves where the folder goes on from");
    assert!(s.mailbox.folder_by_server(account, "F3").is_none(), "deleted on the server");
    assert!(s.mailbox.folder_by_server(account, "F1").is_some(), "what the delta doesn't mention stays");
    assert_eq!(s.mailbox.account(account).unwrap().ews.as_ref().unwrap().hierarchy, "HIER-2");
    // Read afresh, the folder list is every folder: one it lacks is gone, but not a standard folder.
    let all = EwsFolderDeltas { changed: vec![folder("F1", "", "Inbox", FolderKind::Inbox)], afresh: true, ..Default::default() };
    apply_ews_mail(&mut s, EwsMailResult { folders: Some(all), hierarchy: "HIER-3".into(), ..piece(account) }).unwrap();
    assert!(s.mailbox.folder_by_server(account, "F5").is_none());
    assert!(s.mailbox.folder_of_kind(account, FolderKind::Inbox).is_some());
}

#[test]
fn a_piece_that_is_too_large_is_refused_and_one_that_is_odd_is_cut_and_removes_nothing() {
    let (mut s, account) = session();
    list(&mut s, account);
    read(&mut s, account, page("F1", vec![mail("A1", "Kickoff", 1_000), mail("A2", "Budget", 2_000)], true, true), "S-1");
    end(&mut s, account, true);
    let before = s.mailbox.clone();
    // A subject, a preview, a name or a list far beyond any message: refused whole.
    for odd in [
        GraphMessage { subject: "x".repeat(20_000), ..mail("B1", "s", 1) },
        GraphMessage { preview: "x".repeat(20_000), ..mail("B1", "s", 1) },
        GraphMessage { from: Address::new("x".repeat(20_000), "a@example.org"), ..mail("B1", "s", 1) },
        GraphMessage { to: vec![Address::new("x", "a@example.org"); 2_000], ..mail("B1", "s", 1) },
        GraphMessage { message_id: "x".repeat(20_000), ..mail("B1", "s", 1) },
    ] {
        let why =
            apply_ews_mail(&mut s, EwsMailResult { pages: vec![page("F1", vec![odd], false, true)], ..piece(account) }).unwrap_err().to_string();
        assert!(why.contains("longer than is taken in"), "{why}");
    }
    let long_folder = EwsFolderDeltas { changed: vec![folder("F9", "", &"x".repeat(5_000), FolderKind::Custom)], ..Default::default() };
    assert!(apply_ews_mail(&mut s, EwsMailResult { folders: Some(long_folder), ..piece(account) }).is_err());
    assert!(s.mailbox == before);
    // An id that is no id (it has a control character): the piece is refused whole, with its state.
    let odd_id = mail("A\u{1}B", "Odd", 5_000);
    let refused = next(&s, account, page("F1", vec![odd_id, mail("A3", "Agenda", 3_000)], false, false), "S-2");
    assert!(apply_ews_mail(&mut s, EwsMailResult { pages: vec![refused], ..piece(account) }).is_err());
    assert!(here(&s, account, "A3").is_none() && s.mailbox == before);
    // The page after it was read from the state that was never kept (S-2): it is not taken in,
    // and the folder stays where it is. Nothing is skipped over.
    let after = EwsMessagePage { from: "S-2".into(), ..page("F1", vec![mail("A5", "Later", 5_000)], false, true) };
    let said = apply_ews_mail(&mut s, EwsMailResult { pages: vec![EwsMessagePage { state: "S-3".into(), ..after }], ..piece(account) }).unwrap();
    assert_eq!(said["new"], 0);
    assert!(here(&s, account, "A5").is_none());
    assert_eq!(state_of(&s, account, "F1"), "S-1");
    // Long text that is within the limits is cut to what is shown.
    let long = GraphMessage { subject: format!("{}\r\n{}", "y".repeat(2_000), "z"), ..mail("A4", "s", 4_000) };
    read(&mut s, account, page("F1", vec![long], false, true), "S-3");
    let subject = &here(&s, account, "A4").unwrap().subject;
    assert!(subject.chars().count() <= 998 && !subject.contains(['\r', '\n']));
}

#[test]
fn a_state_is_taken_in_only_after_the_page_it_followed_and_a_run_that_left_one_out_removes_nothing() {
    let (mut s, account) = session();
    list(&mut s, account);
    read(&mut s, account, page("F1", vec![mail("A1", "Kickoff", 1_000), mail("A2", "Budget", 2_000)], true, true), "S-1");
    // The state was lost: the fresh read's first page is refused (the host went on with S-2 in
    // memory), its second page is read from S-2, and the run ends "well".
    let first = page("F1", vec![mail("A1", "Kickoff", 1_000), mail("A\u{2}", "Odd", 1)], true, false);
    let first = EwsMessagePage { state: "S-2".into(), ..first };
    assert!(apply_ews_mail(&mut s, EwsMailResult { pages: vec![first], ..piece(account) }).is_err());
    let second = EwsMessagePage { from: "S-2".into(), state: "S-3".into(), ..page("F1", vec![mail("A3", "Agenda", 3_000)], false, true) };
    apply_ews_mail(&mut s, EwsMailResult { pages: vec![second], ..piece(account) }).unwrap();
    end(&mut s, account, true);
    // Nothing that was here is gone, and the folder is where it was: it is read again.
    assert!(here(&s, account, "A1").is_some() && here(&s, account, "A2").is_some() && here(&s, account, "A3").is_none());
    assert!(!here(&s, account, "A2").unwrap().server.as_ref().unwrap().gone);
    assert_eq!(state_of(&s, account, "F1"), "S-1");
}

#[test]
fn a_run_for_another_account_or_another_server_is_not_taken_in() {
    let (mut s, account) = session();
    list(&mut s, account);
    let other_account = EwsMailResult { email: "bob@example.org".into(), ..piece(account) };
    assert!(apply_ews_mail(&mut s, other_account).unwrap_err().to_string().contains("another account"));
    let other_server = EwsMailResult { url: "https://other.example.org/EWS/Exchange.asmx".into(), ..piece(account) };
    assert!(apply_ews_mail(&mut s, other_server).unwrap_err().to_string().contains("named before"));
    let local = s.run("account.add", &json!({"email": "local@example.org"})).unwrap()["id"].as_u64().unwrap();
    assert!(apply_ews_mail(&mut s, EwsMailResult { account: local, email: "local@example.org".into(), ..Default::default() }).is_err());
}

#[test]
fn messages_are_fetched_whole_within_what_the_account_keeps() {
    let (mut s, account) = session();
    // (Mail of 1970: kept whole only when the account keeps all of it, #966.)
    s.run("account.edit", &json!({"id": account, "keepOffline": "all"})).unwrap();
    list(&mut s, account);
    read(&mut s, account, page("F1", vec![mail("A1", "Kickoff", 1_000), mail("A2", "Budget", 2_000)], true, true), "S-1");
    let queue = ews_fetch_request(&s, account, None, 10).unwrap();
    assert_eq!(queue.ids.len(), 2);
    assert!(queue.background && queue.url == URL && queue.email == ME);
    let kickoff = here(&s, account, "A1").unwrap().id;
    let one = ews_fetch_request(&s, account, Some(kickoff), 10).unwrap();
    assert_eq!(one.ids, vec!["A1".to_owned()]);
    assert!(!one.background);
    let mime = b"From: Zoe Park <zoe@example.org>\r\nTo: Ada <ada@example.org>\r\nSubject: Kickoff\r\nMessage-ID: <A1@example.org>\r\n\r\nThe whole text.\r\n";
    let said = apply_ews_fetch(
        &mut s,
        GraphFetchResult {
            account,
            email: ME.into(),
            fetched: vec![GraphFetched { id: "A1".into(), mime: mime.to_vec() }, GraphFetched { id: "<bad>".into(), mime: mime.to_vec() }],
            missing: vec!["A2".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(said["fetched"], 1);
    assert!(!here(&s, account, "A1").unwrap().unfetched);
    // The one the server no longer has is not asked for again in the background this session.
    assert!(ews_fetch_request(&s, account, None, 10).unwrap().ids.is_empty());
    // A command that asks for it by the commands' own door gets the same.
    assert_eq!(s.run("sync.ewsFetchRequest", &json!({"account": account, "message": kickoff})).unwrap()["ids"], json!([]));
    let again = s.run("sync.applyEwsFetch", &json!({"result": {"account": account, "email": ME, "fetched": [{"id": "A2", "mime": mime.to_vec()}]}}));
    assert!(again.is_ok());
}

#[test]
fn the_commands_take_a_result_by_json_and_leave_no_server_id_in_their_errors() {
    let (mut s, account) = session();
    let result = json!({"result": {"account": account, "email": ME, "url": URL, "folders": {"changed": [{"id": "F1", "name": "Inbox", "kind": "inbox"}], "afresh": true}, "hierarchy": "H", "partial": true}});
    s.run("sync.applyEws", &result).unwrap();
    assert!(s.mailbox.folder_by_server(account, "F1").is_some());
    let bad = json!({"result": {"account": account, "email": ME, "pages": [{"folder": "F1\u{7}", "messages": []}]}});
    let why = s.run("sync.applyEws", &bad).unwrap_err().to_string();
    assert!(!why.contains("F1"), "{why}");
    assert!(s.run("sync.applyEws", &json!({"result": "x"})).is_err());
}

#[test]
fn a_page_left_out_or_cut_or_a_blocked_folder_each_keep_the_end_of_their_run_from_sweeping() {
    let sweeps = |spoil: &dyn Fn(&mut Session, Id)| {
        let (mut s, account) = session();
        list(&mut s, account);
        read(&mut s, account, page("F1", vec![mail("A1", "Kickoff", 1_000), mail("A2", "Budget", 2_000)], true, true), "S-1");
        s.run("sync.ewsRequest", &json!({"account": account})).unwrap();
        let first = EwsMessagePage { state: "S-2".into(), ..page("F1", vec![mail("A1", "Kickoff", 1_000)], true, true) };
        apply_ews_mail(&mut s, EwsMailResult { pages: vec![first], ..piece(account) }).unwrap();
        spoil(&mut s, account);
        end(&mut s, account, true);
        here(&s, account, "A2").is_none()
    };
    assert!(sweeps(&|_, _| {}), "nothing spoiled: the end sweeps");
    // A page that doesn't follow the folder's state is left out.
    assert!(!sweeps(&|s, account| {
        let lost = EwsMessagePage { from: "S-9".into(), state: "S-10".into(), ..page("F1", vec![mail("A3", "Lost", 3_000)], false, true) };
        apply_ews_mail(s, EwsMailResult { pages: vec![lost], ..piece(account) }).unwrap();
    }));
    // A piece that came cut.
    assert!(!sweeps(&|s, account| {
        // (A folder with no name to show is passed over, and the piece is a cut one.)
        let deltas = EwsFolderDeltas { changed: vec![folder("F8", "", "", FolderKind::Custom)], ..Default::default() };
        apply_ews_mail(s, EwsMailResult { folders: Some(deltas), ..piece(account) }).unwrap();
    }));
    // A folder blocked.
    assert!(!sweeps(&|s, account| {
        apply_ews_mail(s, EwsMailResult { blocked: vec!["F1".into()], ..piece(account) }).unwrap();
    }));
}

/// The folder list, read afresh with `changed` and past mail folders that couldn't be read.
fn afresh_past(s: &mut Session, account: Id, changed: Vec<GraphFolder>, unreadable_in: &[&str], anywhere: bool, hierarchy: &str) {
    let deltas = EwsFolderDeltas {
        changed,
        afresh: true,
        unreadable_in: unreadable_in.iter().map(|p| p.to_string()).collect(),
        unreadable_anywhere: anywhere,
        ..Default::default()
    };
    apply_ews_mail(s, EwsMailResult { folders: Some(deltas), hierarchy: hierarchy.into(), ..piece(account) }).unwrap();
}

/// A read afresh past a mail folder that couldn't be read keeps what lies where that folder lies,
/// removes what the server no longer has elsewhere, and the list goes on from where it ended, so
/// that a folder deleted later comes as a deletion (#1108).
#[test]
fn a_read_afresh_past_a_folder_it_could_not_read_keeps_only_what_lies_where_that_folder_lies() {
    let (mut s, account) = session();
    let mut all = folders();
    all.push(folder("F6", "", "Old Stuff", FolderKind::Custom));
    afresh_past(&mut s, account, all, &[], false, "HIER-1");
    // Apollo (in Projects) and Old Stuff (at the top) aren't listed; a folder in Projects couldn't be read.
    let part: Vec<GraphFolder> = folders().into_iter().filter(|f| f.id != "F3").collect();
    afresh_past(&mut s, account, part, &["F5"], false, "HIER-2");
    assert!(s.mailbox.folder_by_server(account, "F3").is_some(), "it may be the folder that couldn't be read");
    assert!(s.mailbox.folder_by_server(account, "F6").is_none(), "the server no longer has it");
    let server = s.mailbox.account(account).unwrap().ews.as_ref().unwrap();
    assert!(server.parents && server.hierarchy == "HIER-2", "the list goes on from where it ended");
    assert_eq!(ews_mail_request(&s, account, false).unwrap().hierarchy, "HIER-2");
    // Deleted on the server since: the delta says so, and it goes here too.
    let delta = EwsFolderDeltas { deleted: vec!["F3".into()], ..Default::default() };
    apply_ews_mail(&mut s, EwsMailResult { folders: Some(delta), hierarchy: "HIER-3".into(), ..piece(account) }).unwrap();
    assert!(s.mailbox.folder_by_server(account, "F3").is_none());
}

/// One that lay where that couldn't be told either: nothing is removed for not being listed, and
/// the list still goes on from where it ended.
#[test]
fn a_read_afresh_past_a_folder_whose_place_could_not_be_told_removes_nothing() {
    let (mut s, account) = session();
    let mut all = folders();
    all.push(folder("F6", "", "Old Stuff", FolderKind::Custom));
    afresh_past(&mut s, account, all, &[], false, "HIER-1");
    let part: Vec<GraphFolder> = folders().into_iter().filter(|f| f.id != "F3").collect();
    afresh_past(&mut s, account, part, &[], true, "HIER-2");
    assert!(s.mailbox.folder_by_server(account, "F3").is_some() && s.mailbox.folder_by_server(account, "F6").is_some());
    assert_eq!(ews_mail_request(&s, account, false).unwrap().hierarchy, "HIER-2");
}

// ---- the online archive (#1818) ----

/// The end of a run that asked about the archive, started as things stand now.
fn probed(s: &Session, account: Id, seen: ArchiveSeen) -> EwsMailResult {
    let archive_asked = ews_mail_request(s, account, true).unwrap().archive_asked;
    EwsMailResult { archive: Some(seen), archive_asked, partial: false, ..piece(account) }
}

fn probe(s: &mut Session, account: Id, seen: ArchiveSeen) -> CmdResult {
    let answer = probed(s, account, seen);
    apply_ews_mail(s, answer)
}

#[test]
fn an_archive_the_server_says_is_there_is_added_once_and_read_with_the_owners_server() {
    let (mut s, account) = session();
    probe(&mut s, account, ArchiveSeen::Present).unwrap();
    let archive = s.mailbox.archive_of(account).map(|a| a.id).expect("added");
    probe(&mut s, account, ArchiveSeen::Present).unwrap();
    assert_eq!(s.mailbox.accounts.iter().filter(|a| a.is_archive()).count(), 1);
    let request = ews_mail_request(&s, archive, false).unwrap();
    assert!(request.archive && !request.probe_archive, "an archive has no archive to ask about");
    assert_eq!((request.account, request.url.as_str(), request.email.as_str()), (archive, URL, ME));
    assert!(request.hierarchy.is_empty(), "its own folder list, read from its start");
    // What its run brings is taken in by it, at its owner's server.
    let deltas = EwsFolderDeltas { changed: vec![folder("A1", "", "2019", FolderKind::Custom)], afresh: true, ..Default::default() };
    apply_ews_mail(&mut s, EwsMailResult { folders: Some(deltas), hierarchy: "AH-1".into(), ..piece(archive) }).unwrap();
    assert!(s.mailbox.folders.iter().any(|f| f.account == archive && f.name == "2019"));
    assert!(!s.mailbox.folders.iter().any(|f| f.account == account && f.name == "2019"), "not the owner's");
}

/// The server says twice there is no archive: it goes all the same (its changes have nowhere to
/// go), and a change made in it that hadn't gone up is said to be lost, once (#1834 review).
#[test]
fn an_archive_the_server_no_longer_has_goes_saying_what_is_lost() {
    let (mut s, account) = session();
    probe(&mut s, account, ArchiveSeen::Present).unwrap();
    let archive = s.mailbox.archive_of(account).unwrap().id;
    let deltas = EwsFolderDeltas { changed: vec![folder("A1", "", "2019", FolderKind::Custom)], afresh: true, ..Default::default() };
    apply_ews_mail(&mut s, EwsMailResult { folders: Some(deltas), hierarchy: "AH-1".into(), ..piece(archive) }).unwrap();
    let year = s.mailbox.folders.iter().find(|f| f.account == archive && f.name == "2019").unwrap().id;
    s.run("folder.rename", &json!({"id": year, "name": "2020"})).unwrap();
    let gone = |s: &mut Session| apply_ews_mail(s, EwsMailResult { archive: Some(ArchiveSeen::Absent), partial: false, ..piece(account) }).unwrap();
    let said = gone(&mut s);
    assert!(s.mailbox.archive_of(account).is_some(), "one answer isn't enough");
    assert!(!said["errors"].to_string().contains("no longer has the online archive"), "{said}");
    let said = gone(&mut s);
    assert!(s.mailbox.archive_of(account).is_none(), "it goes");
    assert!(said["errors"].to_string().contains("no longer has the online archive"), "{said}");
    // An archive with nothing waiting goes without a word.
    probe(&mut s, account, ArchiveSeen::Present).unwrap();
    gone(&mut s);
    let said = gone(&mut s);
    assert!(s.mailbox.archive_of(account).is_none());
    assert!(!said["errors"].to_string().contains("no longer has the online archive"), "{said}");
}

/// An online archive is only ever read in part, so its runs are never `whole`: what a folder it
/// read says is gone still goes when the run went well, and nothing of a folder not read does
/// (#1834 review).
#[test]
fn mail_deleted_from_an_archive_folder_goes_after_a_clean_partial_run() {
    let (mut s, account) = session();
    probe(&mut s, account, ArchiveSeen::Present).unwrap();
    let archive = s.mailbox.archive_of(account).unwrap().id;
    let deltas = EwsFolderDeltas {
        changed: vec![folder("A1", "", "2019", FolderKind::Custom), folder("A2", "", "2020", FolderKind::Custom)],
        afresh: true,
        ..Default::default()
    };
    apply_ews_mail(&mut s, EwsMailResult { folders: Some(deltas), hierarchy: "AH-1".into(), ..piece(archive) }).unwrap();
    read(&mut s, archive, page("A1", vec![mail("M1", "Budget 2019", 1_700_000_000)], true, true), "S1");
    read(&mut s, archive, page("A2", vec![mail("M2", "Budget 2020", 1_700_000_100)], true, true), "S2");
    // Another program deleted M1; only 2019 is read again, and the run ends well (not whole).
    let gone = EwsMessagePage { folder: "A1".into(), removed: vec!["M1".into()], last: true, ..Default::default() };
    read(&mut s, archive, gone, "S1b");
    end(&mut s, archive, false);
    assert!(here(&s, archive, "M1").is_none(), "gone from the folder read");
    assert!(here(&s, archive, "M2").is_some(), "the folder not read keeps its mail");
}

/// A message already here, said again without a read state — a shape that leaves it out: the
/// mailbox keeps what it knew and the server's last saying stays on the record.
#[test]
fn a_message_said_again_without_a_read_state_keeps_the_read_state_it_had() {
    let (mut s, account) = session();
    list(&mut s, account);
    read(&mut s, account, page("F1", vec![mail("A1", "Kickoff", 1_000)], true, true), "S-1");
    end(&mut s, account, true);
    let a1 = here(&s, account, "A1").unwrap().id;
    s.mailbox.message_mut(a1).unwrap().read = true;
    s.mailbox.message_mut(a1).unwrap().server.as_mut().unwrap().read = Some(true); // the server said read, and it is applied
    let mut again = mail("A1", "Kickoff", 1_000);
    again.server.change_key = "CK2".into(); // said again by a shape that leaves the read state out
    read(&mut s, account, page("F1", vec![again], false, true), "S-2");
    let kickoff = here(&s, account, "A1").unwrap();
    assert!(kickoff.read, "nothing said unsaid nothing");
    assert_eq!(kickoff.server.as_ref().unwrap().read, Some(true), "the server's last saying stays on the record");
}
