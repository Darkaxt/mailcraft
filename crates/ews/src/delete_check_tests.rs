// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A folder deleted for good here is deleted on the Exchange server only when the server holds
//! nothing in it or under it that the owner wasn't shown (AU3-H7), in the mailbox and in its
//! online archive (#3141), against the strict stand-in. Every name and id is invented.

use std::future::Future;
use std::sync::atomic::AtomicBool;

use mailcraft_model::sync::{ChangeOutcome, EwsMailRequest, EwsMailResult, FolderChange, Shown};

use crate::standin::{AUTHORIZATION, StandIn, State, block_on};
use crate::*;

const URL: &str = "https://mail.example.org/EWS/Exchange.asmx";

fn client() -> Client {
    Client::new(URL, Secret::new(AUTHORIZATION)).unwrap()
}

pub(crate) fn request(changes: Vec<FolderChange>) -> EwsMailRequest {
    EwsMailRequest { email: "ada@example.org".into(), url: URL.into(), inbox_pass: false, changes, ..Default::default() }
}

fn run_with<E: HttpExchange>(exchange: &E, changes: Vec<FolderChange>) -> EwsMailResult {
    run_of(exchange, &request(changes))
}

pub(crate) fn run_of<E: HttpExchange>(exchange: &E, request: &EwsMailRequest) -> EwsMailResult {
    run_waiting(exchange, request, &mut |_| true)
}

/// [`run_of`], where `wait` is what a busy server's wait is.
pub(crate) fn run_waiting<E: HttpExchange>(exchange: &E, request: &EwsMailRequest, wait: &mut dyn FnMut(u32) -> bool) -> EwsMailResult {
    let mut all = EwsMailResult::default();
    block_on(sync_mail(&client(), exchange, request, &AtomicBool::new(false), wait, &mut |piece| all.absorb(piece))).unwrap();
    all
}

/// A stand-in with "Old projects" and "2025" in it: the ids of those two folders, and of the messages
/// in them that the owner is shown.
pub(crate) type Made = (StandIn, String, String, Vec<String>);

/// A stand-in with "Old projects" in Deleted Items, a subfolder "2025" in it, and two messages in
/// each; the ids of the two folders and of the four messages.
fn standin() -> Made {
    let standin = StandIn::new();
    let mut s = standin.state();
    let deleted = s.folder_id("deleteditems").unwrap();
    let top = s.add_folder("Old projects");
    let sub = s.add_folder("2025");
    for (id, parent) in [(&top, &deleted), (&sub, &top)] {
        if let Some(f) = s.folders.iter_mut().find(|f| f.id == *id) {
            f.parent = parent.clone();
        }
    }
    let messages = (0..4).map(|n| s.deliver(if n < 2 { &top } else { &sub }, &format!("Plan {n}"), true)).collect();
    drop(s);
    (standin, top, sub, messages)
}

/// [`standin`], whose mailbox has an online archive too, with the folders in the Deleted Items of
/// that when `archive`, and else in the mailbox's.
pub(crate) fn standin_in(archive: bool) -> Made {
    let made = standin();
    let mut s = made.0.state();
    s.add_archive(true);
    let deleted = s.folder_id(if archive { "archivedeleteditems" } else { "deleteditems" }).unwrap();
    put(&mut s, &made.1, &deleted);
    drop(s);
    made
}

/// What `make` makes for the mailbox and for the online archive, on each kind of server whose lists the
/// check reads (#3189): the case in words, whether it is of the archive, and what was made. (Zimbra
/// answers in Exchange 2010's version. That the newer version is refused first is left out here, as
/// the tests count requests: `zimbra_tests.rs` has it.)
pub(crate) fn on_each_server(make: impl Fn(bool) -> Made) -> Vec<(String, bool, Made)> {
    let servers = [("a newer server", false, false), ("Exchange 2010", true, false), ("Zimbra", true, true)];
    let cases = servers.into_iter().flat_map(|server| [(server, false), (server, true)]);
    let on = |((name, exchange2010, zimbra_ids), archive): ((&str, bool, bool), bool)| {
        let made = make(archive);
        let mut s = made.0.state();
        (s.exchange2010, s.takes_any_version, s.zimbra_ids) = (exchange2010, exchange2010, zimbra_ids);
        drop(s);
        (format!("{name}, archive {archive}"), archive, made)
    };
    cases.map(on).collect()
}

/// Puts the folder `id` in the folder `parent`.
pub(crate) fn put(s: &mut State, id: &str, parent: &str) {
    s.folders.iter_mut().filter(|f| f.id == id).for_each(|f| f.parent = parent.to_owned());
}

/// Makes a folder of the class `class` in the folder `parent`; its id.
pub(crate) fn add(s: &mut State, name: &str, class: &str, parent: &str) -> String {
    let id = s.add_folder(name);
    put(s, &id, parent);
    s.folders.iter_mut().filter(|f| f.id == id).for_each(|f| f.class = class.to_owned());
    id
}

pub(crate) fn delete(top: &str, folders: &[&String], messages: &[String]) -> FolderChange {
    let shown = Shown::of("Old projects", folders.iter().map(|f| f.as_str()), messages.iter().map(String::as_str));
    FolderChange::Delete { id: top.to_owned(), shown }
}

pub(crate) fn still_there(standin: &StandIn, id: &str) -> bool {
    standin.state().folders.iter().any(|f| f.id == id)
}

#[test]
fn a_folder_as_it_was_shown_is_deleted() {
    let (standin, top, sub, messages) = standin();
    let result = run_with(&standin, vec![delete(&top, &[&top, &sub], &messages)]);
    assert!(matches!(result.changes[0].outcome, ChangeOutcome::Done { .. }), "{:?}", result.changes);
    assert!(!result.reread_folders, "nothing is left of it to list");
    assert_eq!(standin.state().deletes, ["SoftDelete"]);
    assert!(!still_there(&standin, &top));
}

#[test]
fn mail_that_arrived_since_keeps_the_folder_and_says_how_much() {
    let (standin, top, sub, messages) = standin();
    standin.state().deliver(&top, "Arrived since", false);
    standin.state().deliver(&sub, "Arrived since too", false);
    let result = run_with(&standin, vec![delete(&top, &[&top, &sub], &messages)]);
    assert_eq!(result.changes[0].outcome, ChangeOutcome::NotShown { items: 2 }, "{:?}", result.changes);
    assert!(standin.state().deletes.is_empty(), "nothing was deleted");
    assert!(still_there(&standin, &top) && still_there(&standin, &sub));
    // The folder list is read afresh, so that the folder comes back.
    assert!(result.folders.as_ref().is_some_and(|f| f.afresh && f.changed.iter().any(|f| f.id == top)));
}

#[test]
fn a_folder_made_elsewhere_under_it_keeps_it() {
    let (standin, top, sub, messages) = standin();
    {
        let mut s = standin.state();
        let made = s.add_folder("Made on the phone");
        if let Some(f) = s.folders.iter_mut().find(|f| f.id == made) {
            f.parent = sub.clone();
        }
    }
    let result = run_with(&standin, vec![delete(&top, &[&top, &sub], &messages)]);
    assert_eq!(result.changes[0].outcome, ChangeOutcome::NotShown { items: 1 }, "{:?}", result.changes);
    assert!(standin.state().deletes.is_empty());
    assert!(still_there(&standin, &top));
}

/// Answers every request of the operation with a fault: the check can't be made.
struct Failing<'a>(&'a StandIn, &'a str);

impl HttpExchange for Failing<'_> {
    fn exchange(&self, request: &HttpRequest) -> impl Future<Output = Result<HttpResponse, TransportError>> {
        let body = String::from_utf8_lossy(request.body()).into_owned();
        let done = block_on(self.0.exchange(request)).unwrap();
        let fail = body.contains(&format!("<m:{}", self.1));
        std::future::ready(if fail { Ok(HttpResponse::new(500, b"<oops/>".to_vec())) } else { done })
    }
}

#[test]
fn a_check_that_fails_deletes_nothing() {
    for archive in [false, true] {
        for op in ["SyncFolderHierarchy", "SyncFolderItems"] {
            let (standin, top, sub, messages) = standin_in(archive);
            let changes = vec![delete(&top, &[&top, &sub], &messages)];
            let result = run_of(&Failing(&standin, op), &EwsMailRequest { archive, ..request(changes) });
            let outcome = &result.changes[0].outcome;
            assert!(matches!(outcome, ChangeOutcome::Refused { why } if why.contains("check")), "archive {archive}, {op}: {outcome:?}");
            assert!(standin.state().deletes.is_empty(), "archive {archive}, {op}");
            assert!(still_there(&standin, &top), "archive {archive}, {op}");
        }
    }
}

/// A server whose answer to a page of more than one change is too heavy to read (#964's kind).
pub(crate) struct Heavy<'a>(pub(crate) &'a StandIn);

impl HttpExchange for Heavy<'_> {
    fn exchange(&self, request: &HttpRequest) -> impl Future<Output = Result<HttpResponse, TransportError>> {
        let body = String::from_utf8_lossy(request.body());
        if body.contains("SyncFolderItems") && !body.contains("<m:MaxChangesReturned>1</m:MaxChangesReturned>") {
            return std::future::ready(Err(TransportError::BodyTooLarge));
        }
        std::future::ready(block_on(self.0.exchange(request)).unwrap())
    }
}

/// The outcome of a check that couldn't be finished.
pub(crate) fn unchecked() -> ChangeOutcome {
    ChangeOutcome::Refused { why: "what the server holds in it couldn't be checked first, so nothing was deleted".into() }
}

/// A folder's entry in the list, from its id on.
pub(crate) fn entry(id: &str) -> String {
    format!("<t:FolderId Id=\"{id}\"")
}

/// How many requests of the operation `op` the stand-in was asked.
pub(crate) fn asked(standin: &StandIn, op: &str) -> usize {
    standin.state().requests.iter().filter(|r| r.operation == op).count()
}
