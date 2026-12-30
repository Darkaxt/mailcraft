// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Runs against the stand-in: a first read, a delta, a token the server lost, a refused sign-in,
//! and messages fetched whole; and what goes over the wire.

use std::sync::atomic::AtomicBool;

use mailcraft_model::FolderKind;
use mailcraft_model::sync::{ZimbraMailRequest, ZimbraMailResult};

use crate::http::Secret;
use crate::standin::{PASSWORD, StandIn, TOKEN, USER, block_on};
use crate::sync_mail;

const URL: &str = "http://127.0.0.1:7070";

fn request(token: &str) -> ZimbraMailRequest {
    ZimbraMailRequest { account: 3, email: USER.into(), url: URL.into(), token: token.into(), ..Default::default() }
}

fn run(server: &StandIn, request: &ZimbraMailRequest, password: &str) -> Vec<ZimbraMailResult> {
    let mut pieces = Vec::new();
    block_on(sync_mail(server, request, &Secret::new(password), &AtomicBool::new(false), &mut |piece| pieces.push(piece))).unwrap();
    pieces
}

fn whole(pieces: &[ZimbraMailResult]) -> ZimbraMailResult {
    let mut all = ZimbraMailResult::default();
    for piece in pieces {
        assert_eq!(piece.check(), Ok(()), "{piece:?}");
        all.absorb(piece.clone());
    }
    all
}

#[test]
fn each_piece_binds_the_login_and_a_successful_finish_repeats_the_complete_listing() {
    for username in [String::new(), USER.into(), format!(" {USER} ")] {
        let server = StandIn::new();
        let mut request = request("");
        request.username = username;
        let pieces = run(&server, &request, PASSWORD);
        assert!(pieces.iter().all(|piece| piece.username == USER));
        let last = pieces.last().unwrap();
        assert!(last.whole);
        assert!(last.listing.as_ref().is_some_and(|listing| listing.complete && !listing.folders.is_empty()));
    }
}

#[test]
fn a_first_read_lists_the_folders_of_mail_and_reads_each_from_its_start() {
    let server = StandIn::new();
    let projects = server.add_folder(2, "Projects");
    let first = server.deliver(2, "First", "u");
    let second = server.deliver(2, "Second", "f");
    server.deliver(projects, "Filed", "");
    server.deliver(14, "A chat", "");
    let pieces = run(&server, &request(""), PASSWORD);
    let all = whole(&pieces);
    assert_eq!(all.errors, Vec::<String>::new());
    assert!(all.whole && !all.partial && !all.token.is_empty());
    assert!(pieces.iter().take(pieces.len() - 1).all(|p| p.partial) && !pieces.last().unwrap().partial);
    let listing = all.listing.clone().unwrap();
    let names: Vec<(&str, &str, FolderKind)> = listing.folders.iter().map(|f| (f.id.as_str(), f.name.as_str(), f.kind)).collect();
    assert!(listing.complete);
    assert!(names.contains(&("2", "Inbox", FolderKind::Inbox)) && names.contains(&("3", "Trash", FolderKind::Deleted)));
    assert!(names.iter().all(|(id, _, _)| !["7", "10", "14", "1"].contains(id)), "{names:?}");
    let sub = listing.folders.iter().find(|f| f.id == projects.to_string()).unwrap();
    assert_eq!((sub.parent.as_str(), sub.well_known), ("2", false));
    assert!(all.well_known.contains(&"2".to_string()) && !all.well_known.contains(&projects.to_string()));
    // The Inbox first, newest first; a fresh read of each folder, begun and ended.
    let inbox: Vec<_> = all.pages.iter().filter(|p| p.folder == "2").collect();
    assert_eq!(all.pages.first().map(|p| p.folder.as_str()), Some("2"));
    assert!(inbox.first().unwrap().afresh && inbox.last().unwrap().last);
    let ids: Vec<&str> = inbox.iter().flat_map(|p| p.messages.iter().map(|m| m.server.id.as_str())).collect();
    assert_eq!(ids, [second.to_string(), first.to_string()]);
    let m = &inbox[0].messages[0];
    assert_eq!((m.subject.as_str(), m.from.email.as_str(), m.server.folder.as_str()), ("Second", "bob@example.org", "2"));
    assert_eq!(
        (m.server.read, m.server.flag, m.message_id.as_str()),
        (Some(true), mailcraft_model::FlagStatus::Flagged, format!("{second}@example.org").as_str())
    );
    assert!(!inbox.iter().flat_map(|p| &p.messages).any(|m| m.subject == "A chat"));
    // Every page went on from the token the run asked from, and the password went once.
    assert!(all.pages.iter().all(|p| !p.folder.is_empty()));
    let log = server.state.borrow().log.clone();
    assert_eq!(log.iter().filter(|l| *l == "AuthRequest").count(), 1);
    // The token is asked for before the folders are listed, so that a change made while the
    // folders are read is part of the delta that goes on from the run.
    assert_eq!(log.get(1).map(String::as_str), Some("SyncRequest"));
    assert_eq!(log.get(2).map(String::as_str), Some("GetFolderRequest"));
}

#[test]
fn a_delta_brings_what_changed_since_the_token_and_what_was_deleted() {
    let server = StandIn::new();
    let kept = server.deliver(2, "Kept", "u");
    let gone = server.deliver(2, "Gone", "");
    let token = whole(&run(&server, &request(""), PASSWORD)).token;
    server.change(kept, |m| m.flags.clear());
    server.delete(gone);
    let new = server.deliver(5, "Sent elsewhere", "");
    let chat = server.deliver(2, "Moved to the chats", "");
    server.change(chat, |m| m.folder = 14);
    let all = whole(&run(&server, &request(&token), PASSWORD));
    assert_eq!(all.errors, Vec::<String>::new());
    assert!(all.whole && all.token != token && !all.token.is_empty());
    assert_eq!(all.from, token);
    let changes: Vec<_> = all.pages.iter().filter(|p| p.folder.is_empty()).collect();
    assert_eq!(changes.len(), 1);
    let page = changes[0];
    assert!(page.last && !page.afresh);
    let read: Vec<(&str, Option<bool>)> = page.messages.iter().map(|m| (m.server.id.as_str(), m.server.read)).collect();
    assert!(read.contains(&(kept.to_string().as_str(), Some(true))) && read.iter().any(|(id, _)| *id == new.to_string()));
    assert!(page.removed.contains(&gone.to_string()) && page.removed.contains(&chat.to_string()));
    // Nothing changed: the next delta is empty and the token stays where it is.
    let again = whole(&run(&server, &request(&all.token), PASSWORD));
    assert!(again.pages.iter().all(|p| p.messages.is_empty() && p.removed.is_empty()));
    assert_eq!(again.token, all.token);
}

#[test]
fn a_message_moved_to_trash_is_not_the_deleted_one() {
    let server = StandIn::new();
    let trashed = server.deliver(2, "Moved to Trash", "");
    let deleted = server.deliver(2, "Really deleted", "");
    let token = whole(&run(&server, &request(""), PASSWORD)).token;
    // One delta page names both: one moved to Trash in webmail (a search with no scope would
    // leave it out), one deleted before the read. The batch faults on the deletion, the probe
    // names each by itself: the Trash message comes back, `mail.NO_SUCH_MSG` is the deleted one's
    // own word. Only the deleted one is removed — the moved one must not vanish here.
    server.change(trashed, |m| m.folder = 3);
    server.change(deleted, |m| m.flags = "u".into());
    server.vanish(deleted);
    let all = whole(&run(&server, &request(&token), PASSWORD));
    assert_eq!(all.errors, Vec::<String>::new());
    assert!(all.whole && !all.token.is_empty());
    let removed: Vec<&str> = all.pages.iter().flat_map(|p| p.removed.iter().map(String::as_str)).collect();
    assert_eq!(removed, [deleted.to_string().as_str()]);
    assert!(all.pages.iter().any(|p| p.messages.iter().any(|m| m.server.id == trashed.to_string() && m.server.folder == "3")));
}

#[test]
fn the_token_goes_in_the_header_or_a_cookie_and_never_in_an_address() {
    let token = Secret::new(TOKEN);
    for request in [
        crate::folders::request(URL, &token).unwrap(),
        crate::delta::request(URL, &token, "12").unwrap(),
        crate::items::by_id(URL, &token, &["1".into()]).unwrap(),
        crate::fetch::request(URL, &token, "257").unwrap(),
    ] {
        assert!(!request.url().contains(TOKEN), "{}", request.url());
        let in_body = String::from_utf8_lossy(request.body()).contains(TOKEN);
        let in_cookie = request.field("Cookie").is_some_and(|c| c.contains(TOKEN));
        assert!(in_body != in_cookie, "one place only: {request:?}");
        assert!(!format!("{request:?}").contains(TOKEN));
    }
    let auth = crate::auth::request(URL, "ada\r\nX: y", &Secret::new(PASSWORD)).unwrap();
    // (Read back as the server reads it: a `\r` written as JSON's `\\r` would pass a look at the
    // raw body, and still reach the server.)
    let sent: serde_json::Value = serde_json::from_slice(auth.body()).unwrap();
    assert_eq!(sent.pointer("/Body/AuthRequest/account/_content").and_then(serde_json::Value::as_str), Some("adaX: y"));
    assert!(crate::auth::request("http://zimbra.example.org", "ada", &Secret::new(PASSWORD)).is_err());
    assert!(crate::fetch::request(URL, &token, "1&zauthtoken=x").is_err());
}
