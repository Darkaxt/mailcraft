// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A Zimbra account (Z3), as the engine works out what a host should read and takes in what it
//! brings back, with results made by hand. (Against `mailcraft-zimbra`'s stand-in: the desktop
//! app's runner.)

use mailcraft_model::Address;
use mailcraft_model::sync::{FolderListing, GraphFolder, GraphMessage, ServerMessage, ZimbraMessagePage, ZimbraResume};
use serde_json::json;

use super::*;

const ME: &str = "ada@example.org";
const URL: &str = "https://zimbra.example.org";

fn session() -> (Session, Id) {
    let mut s = Session::empty();
    s.zimbra = true;
    let added = s.run("account.add", &json!({"email": ME, "kind": "zimbra", "zimbra": {"url": URL}})).unwrap();
    (s, added["id"].as_u64().unwrap())
}

fn folder(id: &str, parent: &str, name: &str, kind: FolderKind) -> GraphFolder {
    GraphFolder { id: id.into(), parent: parent.into(), name: name.into(), kind, ..Default::default() }
}

fn listing() -> FolderListing {
    FolderListing {
        folders: vec![
            folder("2", "", "Inbox", FolderKind::Inbox),
            folder("5", "", "Sent", FolderKind::Sent),
            folder("3", "", "Trash", FolderKind::Deleted),
            folder("300", "2", "Projects", FolderKind::Custom),
        ],
        complete: true,
    }
}

fn mail(id: &str, folder: &str, subject: &str, read: bool) -> GraphMessage {
    GraphMessage {
        server: ServerMessage { id: id.into(), folder: folder.into(), read: Some(read), size: 1_200, ..Default::default() },
        message_id: format!("{id}@example.org"),
        subject: subject.into(),
        from: Address::new("Bob", "bob@example.org"),
        to: vec![Address::new("", ME)],
        received: 1_700_000_000,
        sent: 1_700_000_000,
        preview: format!("Preview of {id}"),
        ..Default::default()
    }
}

fn result(account: Id, from: &str) -> ZimbraMailResult {
    ZimbraMailResult { account, email: ME.into(), url: URL.into(), username: ME.into(), from: from.into(), ..Default::default() }
}

fn apply(s: &mut Session, r: ZimbraMailResult) -> Value {
    s.run("sync.applyZimbra", &json!({"result": r})).unwrap()
}

#[test]
fn missing_folders_keep_their_mail_until_reconciliation_finishes() {
    for finish in [true, false] {
        let (mut s, account) = session();
        first_read(&mut s, account);
        let id = s.mailbox.messages.values().find(|m| m.subject == "Filed").unwrap().id;
        let mut listed = result(account, "4711");
        let mut folders = listing();
        folders.folders.retain(|f| f.id != "300");
        folders.folders.push(folder("301", "", "Archive", FolderKind::Custom));
        listed.listing = Some(folders.clone());
        listed.partial = true;
        apply(&mut s, listed);
        assert!(s.mailbox.folder_by_server(account, "300").is_some());
        assert!(s.mailbox.messages.contains_key(&id));
        let mut end = result(account, "4711");
        if finish {
            let mut moved = result(account, "4711");
            moved.partial = true;
            moved.pages.push(ZimbraMessagePage { messages: vec![mail("259", "301", "Filed", true)], ..Default::default() });
            apply(&mut s, moved);
            end.listing = Some(folders);
            (end.token, end.whole, end.resume) = ("4712".into(), true, Some(Vec::new()));
        } else {
            end.listing = Some(folders);
            end.errors.push("Read failed".into());
        }
        apply(&mut s, end);
        assert_eq!(s.mailbox.folder_by_server(account, "300").is_none(), finish);
        let message = s.mailbox.messages.get(&id).unwrap();
        assert_eq!(message.server.as_ref().unwrap().folder, if finish { "301" } else { "300" });
    }
}

#[test]
fn an_incomplete_success_keeps_its_checkpoint_without_sweeping() {
    for resume in [Vec::new(), vec![ZimbraResume { folder: "2".into(), cursor: "257".into(), sort: 1 }]] {
        let (mut s, account) = session();
        first_read(&mut s, account);
        let mut removal = result(account, "4711");
        removal.partial = true;
        removal.pages.push(ZimbraMessagePage { removed: vec!["257".into()], ..Default::default() });
        apply(&mut s, removal);
        let mut checkpoint = result(account, "4711");
        checkpoint.token = "4712".into();
        checkpoint.resume = Some(resume.clone());
        let answer = apply(&mut s, checkpoint);
        assert_eq!(answer["summary"], "Stopped; carries on from here next time");
        let server = s.mailbox.account(account).unwrap().zimbra.as_ref().unwrap();
        assert_eq!(server.token, "4712");
        assert_eq!(server.resume, resume);
        assert_eq!(subjects(&s, account, "Inbox"), ["Hello", "Later"]);
    }
}

#[test]
fn the_end_of_a_run_removes_and_moves_on_only_as_its_reads_allow() {
    // Every way a run can end, by what it brings (a token or none; no list of half-read folders,
    // an empty one or one with a folder in it; whole or not), what the account was left at (a
    // folder half-read or none) and whether a piece of the run was lost. One rule for all of
    // them: a refused or cut end changes nothing; the token moves, with its list, only when one
    // comes; and mail goes only when the run was whole and no folder is half-read after it.
    let open = || vec![ZimbraResume { folder: "2".into(), cursor: "257".into(), sort: 1 }];
    let mut wrong = Vec::new();
    for saved_open in [false, true] {
        for token in ["", "4712"] {
            for resume in [None, Some(false), Some(true)] {
                for whole in [false, true] {
                    for lost in [false, true] {
                        let (mut s, account) = session();
                        first_read(&mut s, account);
                        if saved_open {
                            s.mailbox.account_mut(account).unwrap().zimbra.as_mut().unwrap().resume = open();
                        }
                        let mut removal = result(account, "4711");
                        removal.partial = true;
                        removal.pages.push(ZimbraMessagePage { removed: vec!["257".into()], ..Default::default() });
                        apply(&mut s, removal);
                        if lost {
                            let mut odd = serde_json::to_value(result(account, "4711")).unwrap();
                            odd["pages"] = json!(7);
                            assert!(s.run("sync.applyZimbra", &json!({"result": odd})).is_err());
                        }
                        let mut end = result(account, "4711");
                        (end.token, end.whole) = (token.into(), whole);
                        end.resume = resume.map(|folders| if folders { open() } else { Vec::new() });
                        let refused = s.run("sync.applyZimbra", &json!({"result": end})).is_err();
                        // (A token comes with its list, or the piece is no end of a run.)
                        let kept = lost || (!token.is_empty() && resume.is_none());
                        let moved = !kept && !token.is_empty();
                        let left_open = if moved { resume == Some(true) } else { saved_open };
                        let removed = !kept && whole && !token.is_empty() && !left_open && resume != Some(true);
                        let server = s.mailbox.account(account).unwrap().zimbra.as_ref().unwrap();
                        let got = (refused, server.token.clone(), !server.resume.is_empty(), subjects(&s, account, "Inbox").len());
                        let want = (
                            !token.is_empty() && resume.is_none(),
                            if moved { "4712" } else { "4711" }.to_string(),
                            left_open,
                            if removed { 1 } else { 2 },
                        );
                        if got != want {
                            wrong.push(format!(
                                "saved_open={saved_open} token={token:?} resume={resume:?} whole={whole} lost={lost}: {got:?}, not {want:?}"
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_fresh_read_cut_short_then_a_delta_that_ends_whole_removes_nothing_the_server_has() {
    let (mut s, account) = session();
    first_read(&mut s, account);
    // The server can't go on from the token and falls back to a fresh read: the Inbox's first
    // page marks what the folder held as gone until the read brings it again.
    let mut inbox = result(account, "4711");
    inbox.pages =
        vec![ZimbraMessagePage { folder: "2".into(), messages: vec![mail("257", "2", "Hello", false)], afresh: true, ..Default::default() }];
    inbox.partial = true;
    apply(&mut s, inbox);
    // The run is cut there (a last piece that says something went wrong, no token kept): the
    // account is still at the old token, and the half-read folder is named to be read again.
    let mut bad = result(account, "4711");
    bad.errors = vec!["Couldn't send and receive with the Zimbra server while reading messages: refused".into()];
    apply(&mut s, bad);
    let server = s.mailbox.account(account).unwrap().zimbra.as_ref().unwrap();
    let again = ZimbraResume { folder: "2".into(), ..Default::default() };
    assert_eq!((server.token.as_str(), server.resume.as_slice()), ("4711", [again.clone()].as_slice()));
    // The request still goes on from the token, and names the folder to read from its start.
    let request = s.run("sync.zimbraRequest", &json!({"account": account})).unwrap();
    assert_eq!((request["token"].as_str(), &request["resume"]), (Some("4711"), &json!([{"folder": "2", "sort": 0}])), "{request}");
    // A run that ends whole but brings no token and no fresh resume list — a piece that
    // can't move the token can't wipe the saved entry either — sweeps nothing the marks
    // left: the half-read folder named in the saved list holds removal off.
    let mut end = result(account, "4711");
    end.whole = true;
    apply(&mut s, end);
    assert_eq!(subjects(&s, account, "Inbox"), ["Hello", "Later"]);
    assert_eq!(subjects(&s, account, "Projects"), ["Filed"]);
    let server = s.mailbox.account(account).unwrap().zimbra.as_ref().unwrap();
    assert_eq!((server.token.as_str(), server.resume.as_slice()), ("4711", [again].as_slice()));
    // The run the request asks for reads the folder from its start (both messages back), and its
    // end's empty list lets the token stand; nothing was ever gone for good.
    let mut inbox = result(account, "4711");
    inbox.pages = vec![ZimbraMessagePage {
        folder: "2".into(),
        messages: vec![mail("257", "2", "Hello", false), mail("258", "2", "Later", true)],
        afresh: true,
        last: true,
        ..Default::default()
    }];
    inbox.partial = true;
    apply(&mut s, inbox);
    let mut end = result(account, "4711");
    (end.token, end.whole, end.resume) = ("4800".into(), true, Some(Vec::new()));
    apply(&mut s, end);
    assert_eq!(subjects(&s, account, "Inbox"), ["Hello", "Later"]);
    assert_eq!(subjects(&s, account, "Projects"), ["Filed"]);
    let server = s.mailbox.account(account).unwrap().zimbra.as_ref().unwrap();
    assert_eq!((server.token.as_str(), server.resume.is_empty()), ("4800", true));
}

#[test]
fn rules_leave_zimbra_arrivals_alone_but_a_blocked_sender_still_sorts() {
    let (mut s, account) = session();
    s.mailbox.junk_lists_mut(account).blocked.push("zoe@example.org".into());
    first_read(&mut s, account);
    let projects = s.mailbox.folder_by_server(account, "300").unwrap();
    // A rule that would file Bob's mail into Projects waits for nothing yet: nothing of a
    // Zimbra account's changes goes up in this part, so no rule sorts its arrivals.
    let rule = json!({"name": "File Bob", "account": account, "server": false,
        "conditions": [{"type": "fromContains", "value": "bob"}],
        "actions": [{"type": "moveTo", "value": projects}]});
    s.run("rules.add", &rule).unwrap();
    let mut listed = result(account, "4711");
    let mut folders = listing();
    folders.folders.push(folder("4", "", "Junk", FolderKind::Junk));
    listed.listing = Some(folders);
    listed.partial = true;
    apply(&mut s, listed);
    let mut zoe = mail("261", "2", "Blocked arrival", false);
    zoe.from = Address::new("Zoe", "zoe@example.org");
    let mut next = result(account, "4711");
    next.partial = true;
    next.pages.push(ZimbraMessagePage {
        folder: "2".into(),
        messages: vec![mail("260", "2", "Rule arrival", false), zoe],
        last: true,
        ..Default::default()
    });
    apply(&mut s, next);
    // The rule's move didn't happen; the Blocked Senders list still sorts.
    assert_eq!(subjects(&s, account, "Inbox"), ["Hello", "Later", "Rule arrival"]);
    assert_eq!(subjects(&s, account, "Junk"), ["Blocked arrival"]);
    assert_eq!(subjects(&s, account, "Projects"), ["Filed"]);
}
fn subjects(s: &Session, account: Id, kind_or_name: &str) -> Vec<String> {
    let folder = s.mailbox.folders.iter().find(|f| f.account == account && f.name == kind_or_name).map(|f| f.id).unwrap();
    let mut out: Vec<String> = s.mailbox.messages.values().filter(|m| m.folder == folder).map(|m| m.subject.clone()).collect();
    out.sort();
    out
}

/// A first read: the folders, then each folder afresh, then the token in the last piece.
fn first_read(s: &mut Session, account: Id) {
    let mut listed = result(account, "");
    (listed.listing, listed.well_known, listed.partial) = (Some(listing()), vec!["2".into(), "3".into(), "5".into()], true);
    apply(s, listed);
    let mut inbox = result(account, "");
    inbox.pages = vec![ZimbraMessagePage {
        folder: "2".into(),
        messages: vec![mail("257", "2", "Hello", false), mail("258", "2", "Later", true)],
        afresh: true,
        last: true,
        ..Default::default()
    }];
    inbox.partial = true;
    apply(s, inbox);
    let mut projects = result(account, "");
    projects.pages = vec![ZimbraMessagePage {
        folder: "300".into(),
        messages: vec![mail("259", "300", "Filed", true)],
        afresh: true,
        last: true,
        ..Default::default()
    }];
    projects.partial = true;
    apply(s, projects);
    let mut last = result(account, "");
    (last.token, last.whole, last.resume) = ("4711".into(), true, Some(Vec::new()));
    apply(s, last);
}

#[test]
fn a_piece_from_another_token_or_server_is_refused_and_a_cut_run_keeps_no_token() {
    let (mut s, account) = session();
    first_read(&mut s, account);
    // Went on from a token the account isn't at.
    let mut stale = result(account, "1");
    stale.pages = vec![ZimbraMessagePage { removed: vec!["257".into()], last: true, ..Default::default() }];
    assert!(s.run("sync.applyZimbra", &json!({"result": stale})).is_err());
    let mut elsewhere = result(account, "4711");
    elsewhere.url = "https://other.example.org".into();
    assert!(s.run("sync.applyZimbra", &json!({"result": elsewhere})).is_err());
    assert_eq!(subjects(&s, account, "Inbox"), ["Hello", "Later"]);
    // A run that went wrong keeps the mailbox at its token, and removes nothing.
    let mut removal = result(account, "4711");
    removal.pages = vec![ZimbraMessagePage { removed: vec!["257".into()], last: true, ..Default::default() }];
    removal.partial = true;
    apply(&mut s, removal);
    let mut failed = result(account, "4711");
    (failed.token, failed.resume, failed.errors) = ("4712".into(), Some(Vec::new()), vec!["Couldn't send and receive".into()]);
    apply(&mut s, failed);
    assert_eq!(s.mailbox.account(account).unwrap().zimbra.as_ref().unwrap().token, "4711");
    assert_eq!(subjects(&s, account, "Inbox"), ["Hello", "Later"]);
}

#[test]
fn hostile_pieces_are_held_to_their_sizes() {
    let (mut s, account) = session();
    first_read(&mut s, account);
    let mut odd = result(account, "4711");
    let mut bad = mail("bad\u{0}id", "2", "x", true);
    bad.server.folder = "2".into();
    odd.pages = vec![ZimbraMessagePage { messages: vec![bad, mail("261", "2", "Line\r\nbreak", false)], last: true, ..Default::default() }];
    (odd.token, odd.whole, odd.resume) = ("4712".into(), true, Some(Vec::new()));
    assert!(s.run("sync.applyZimbra", &json!({"result": odd.clone()})).is_err());
    // Past the model's check, a piece that had to be cut keeps no token.
    odd.pages[0].messages.remove(0);
    odd.pages[0].messages[0].server.categories = vec!["\u{7}".into()];
    apply(&mut s, odd);
    assert!(subjects(&s, account, "Inbox").contains(&"Line break".to_string()));
}
