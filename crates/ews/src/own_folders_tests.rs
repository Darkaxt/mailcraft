// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The server's own folders (Conversation History, Sync Issues and the folders in it, #779) against
//! the strict stand-in: told apart by the ids the server gives for their distinguished names, in a
//! request of their own that never fails the run but for a refused sign-in or a busy server, and
//! never renamed, moved or deleted.

use std::sync::atomic::AtomicBool;

use mailcraft_model::sync::{ChangeOutcome, EwsMailRequest, EwsMailResult, FolderChange};

use crate::standin::{AUTHORIZATION, StandIn, block_on};
use crate::*;

const URL: &str = "https://mail.example.org/EWS/Exchange.asmx";

fn client() -> Client {
    Client::new(URL, Secret::new(AUTHORIZATION)).unwrap()
}

fn request() -> EwsMailRequest {
    EwsMailRequest { email: "ada@example.org".into(), url: URL.into(), list_folders: true, ..Default::default() }
}

/// Every piece of the run, taken in one after the other.
fn run(standin: &StandIn, request: &EwsMailRequest) -> EwsMailResult {
    let mut all = EwsMailResult::default();
    block_on(sync_mail(&client(), standin, request, &AtomicBool::new(false), &mut |_| true, &mut |piece| all.absorb(piece))).unwrap();
    all
}

/// A stand-in whose mailbox has Conversation History and Sync Issues with its three folders, and a
/// folder of the owner's that is also called "Conversation History", in the Inbox. The ids of the
/// server's five and of the owner's.
fn mailbox(standin: &StandIn) -> (Vec<String>, String) {
    let mut s = standin.state();
    let mut own = vec![s.add_own_folder("conversationhistory", "Conversation History", "msgfolderroot")];
    own.push(s.add_own_folder("syncissues", "Sync Issues", "msgfolderroot"));
    for (name, shown) in [("conflicts", "Conflicts"), ("localfailures", "Local Failures"), ("serverfailures", "Server Failures")] {
        own.push(s.add_own_folder(name, shown, "syncissues"));
    }
    let mine = s.add_own_folder("", "Conversation History", "inbox");
    (own, mine)
}

fn marked(result: &EwsMailResult) -> &[String] {
    &result.folders.as_ref().unwrap().well_known
}

#[test]
fn the_servers_own_folders_are_marked_by_id_and_the_owners_namesake_is_not() {
    let standin = StandIn::new();
    let (own, mine) = mailbox(&standin);
    let result = run(&standin, &request());
    for id in &own {
        assert!(marked(&result).contains(id), "one of the server's own is marked");
    }
    let inbox = standin.state().folder_id("inbox").unwrap();
    assert!(marked(&result).contains(&inbox), "the special folders are the server's own too");
    assert!(!marked(&result).contains(&mine), "a folder of the owner's of the same name is not");
    let top = standin.state().folder_id("msgfolderroot").unwrap();
    assert!(!marked(&result).contains(&top), "the top of the mail is no folder here");
    assert!(result.errors.is_empty() && result.whole, "{:?}", result.errors);
}

#[test]
fn a_refused_lookup_is_taken_as_none_there_and_the_run_goes_on() {
    let standin = StandIn::new();
    let (own, _) = mailbox(&standin);
    standin.state().deliver("inbox", "Kickoff", false);
    standin.state().refuse_names = Some((vec!["conversationhistory".into()], 403));
    let result = run(&standin, &request());
    assert!(own.iter().all(|id| !marked(&result).contains(id)), "none of them is taken as there");
    let inbox = standin.state().folder_id("inbox").unwrap();
    assert!(marked(&result).contains(&inbox), "the special folders are still marked");
    assert!(result.errors.is_empty() && result.whole, "the run went well: {:?}", result.errors);
    assert!(result.pages.iter().flat_map(|p| &p.messages).any(|m| m.subject == "Kickoff"), "the Inbox was read");
}

#[test]
fn a_change_of_one_of_the_servers_own_is_refused_without_asking_and_the_list_is_read_afresh() {
    let standin = StandIn::new();
    let (own, mine) = mailbox(&standin);
    let first = run(&standin, &request());
    let history = own[0].clone();
    let changes = vec![
        FolderChange::Rename { folder: 10, id: history.clone(), name: "Chats".into() },
        FolderChange::Move { folder: 10, id: own[1].clone(), name: String::new(), parent: mine.clone() },
        FolderChange::Delete { id: history.clone(), shown: Default::default() },
        FolderChange::Rename { folder: 11, id: mine.clone(), name: "My chats".into() },
    ];
    let result = run(&standin, &EwsMailRequest { changes, hierarchy: first.hierarchy.clone(), ..request() });
    for done in result.changes.iter().take(3) {
        assert!(matches!(&done.outcome, ChangeOutcome::Refused { why } if why.contains("server's own")), "{:?}", done.outcome);
    }
    assert!(matches!(&result.changes[3].outcome, ChangeOutcome::Done { .. }), "the owner's folder is renamed");
    let state = standin.state();
    // (Twice: the second names it with its change key, which Exchange wants.)
    assert_eq!(state.writes, ["UpdateFolder", "UpdateFolder"], "only the owner's folder was asked about");
    assert!(state.deletes.is_empty());
    assert!(state.folders.iter().any(|f| f.id == history && f.name == "Conversation History"));
    drop(state);
    // A folder deleted here comes back from a read of the list afresh, marked.
    let folders = result.folders.as_ref().unwrap();
    assert!(folders.afresh && folders.changed.iter().any(|f| f.id == history), "the folder list is read afresh");
    assert!(folders.well_known.contains(&history));
}

#[test]
fn a_change_of_the_servers_outbox_is_refused_without_asking() {
    let standin = StandIn::new();
    mailbox(&standin);
    // (One that holds mail is listed as a folder like any other.)
    standin.state().deliver("outbox", "Waiting", true);
    let outbox = standin.state().folder_id("outbox").unwrap();
    let changes = vec![FolderChange::Rename { folder: 10, id: outbox.clone(), name: "Mine".into() }];
    let result = run(&standin, &EwsMailRequest { changes, ..request() });
    assert!(matches!(&result.changes[0].outcome, ChangeOutcome::Refused { why } if why.contains("server's own")));
    assert!(standin.state().writes.is_empty());
    assert!(marked(&result).contains(&outbox));
}

/// A folder deleted while Deleted Items has one of its name goes there numbered: renamed first,
/// with the change key Exchange wants, and then moved. (Refused the rename, it couldn't be moved
/// either, and came back.)
#[test]
fn a_folder_is_renamed_with_its_change_key_and_goes_beside_its_namesake() {
    let standin = StandIn::new();
    let (mine, deleted) = {
        let mut s = standin.state();
        s.add_own_folder("", "Suppliers", "deleteditems");
        (s.add_own_folder("", "Suppliers", "inbox"), s.folder_id("deleteditems").unwrap())
    };
    let changes = vec![
        FolderChange::Rename { folder: 7, id: mine.clone(), name: "Suppliers (2)".into() },
        FolderChange::Move { folder: 7, id: mine.clone(), name: String::new(), parent: deleted },
    ];
    let result = run(&standin, &EwsMailRequest { changes, ..request() });
    assert_eq!(result.changes.len(), 2);
    for change in &result.changes {
        assert!(matches!(change.outcome, ChangeOutcome::Done { .. }), "{:?}", change.outcome);
    }
    let codes: Vec<String> = standin.state().requests.iter().filter(|r| r.operation == "UpdateFolder").map(|r| r.code.clone()).collect();
    assert_eq!(codes, ["ErrorChangeKeyRequiredForWriteOperations", "NoError"]);
}
