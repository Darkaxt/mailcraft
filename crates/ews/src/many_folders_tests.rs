// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A mailbox with more folders than are listed (#3144): the list is taken in part, says so, and
//! never has anything look deleted.

use std::sync::atomic::AtomicBool;

use mailcraft_model::sync::{EwsMailRequest, EwsMailResult, MAX_LISTED_FOLDERS};

use crate::standin::{AUTHORIZATION, StandIn, block_on};
use crate::*;

const URL: &str = "https://mail.example.org/EWS/Exchange.asmx";

fn run_from(standin: &StandIn, hierarchy: &str) -> Vec<EwsMailResult> {
    let client = Client::new(URL, Secret::new(AUTHORIZATION)).unwrap();
    let request =
        EwsMailRequest { email: "ada@example.org".into(), url: URL.into(), list_folders: true, hierarchy: hierarchy.into(), ..Default::default() };
    let mut pieces = Vec::new();
    block_on(sync_mail(&client, standin, &request, &AtomicBool::new(false), &mut |_| true, &mut |piece| pieces.push(piece))).unwrap();
    pieces
}

fn list_of(pieces: &[EwsMailResult]) -> &EwsMailResult {
    pieces.iter().find(|p| p.folders.is_some()).unwrap()
}

/// `count` folders, with short ids so that the test is quick, ahead of the server's own ones in its
/// list when `first`.
fn crowded(count: usize, first: bool) -> StandIn {
    let standin = StandIn::new();
    {
        let mut state = standin.state();
        state.deliver("inbox", "Kickoff", false);
        let own = if first { std::mem::take(&mut state.folders) } else { Vec::new() };
        let top = own.iter().chain(&state.folders).find(|f| f.distinguished == "msgfolderroot").unwrap().id.clone();
        for n in 0..count {
            let folder = standin::Folder {
                distinguished: String::new(),
                id: format!("AAMkF{n}"),
                name: format!("Case {n}"),
                total: 0,
                unread: 0,
                parent: top.clone(),
                class: "IPF.Note".into(),
            };
            state.folders.push(folder);
        }
        state.folders.extend(own);
    }
    standin
}

/// Before, the run said it couldn't read the folders and read no mail at all, every time.
#[test]
fn a_list_of_more_folders_than_are_listed_is_taken_in_part() {
    // (The server names its own folders last: they are listed first all the same.)
    let standin = crowded(MAX_LISTED_FOLDERS + 10, true);
    let pieces = run_from(&standin, "");
    let piece = list_of(&pieces);
    assert!(piece.folders.as_ref().unwrap().in_part, "so that no state kept from before is gone on from");
    piece.check().unwrap();
    let list = piece.folders.as_ref().unwrap();
    assert!((MAX_LISTED_FOLDERS - 1..=MAX_LISTED_FOLDERS).contains(&list.changed.len()), "{}", list.changed.len());
    for name in ["Inbox", "Drafts", "Sent Items", "Deleted Items"] {
        assert!(list.changed.iter().any(|f| f.name == name), "{name}");
    }
    // Nothing is gone for not being in it, and it is read from its start again next time.
    assert!(!list.afresh && piece.hierarchy.is_empty());
    let outbox = &list.left_out;
    assert!(list.deleted.iter().all(|id| outbox.contains(id)), "only the empty Outbox is left out: {:?}", list.deleted.len());
    // The Inbox's mail came, and the run is not a whole one, so its end sweeps nothing.
    let last = pieces.last().unwrap();
    assert!(pieces.iter().any(|p| p.pages.iter().any(|page| page.messages.iter().any(|m| m.subject == "Kickoff"))));
    assert!(!last.whole && !last.partial);
    assert_eq!(last.errors.iter().filter(|line| line.contains("more folders")).count(), 1, "{:?}", last.errors);
}

/// More changes than are taken in, in a mailbox that has fewer folders than that: the list is read
/// from its start, whole, and goes on from there. Before, every run met the same changes.
#[test]
fn a_delta_of_more_changes_than_are_taken_in_reads_the_list_afresh() {
    let standin = StandIn::new();
    let from = list_of(&run_from(&standin, "")).hierarchy.clone();
    {
        let mut state = standin.state();
        for n in 0..=MAX_LISTED_FOLDERS {
            state.folder_log.push(standin_mail::FolderLog { rev: u64::MAX, id: format!("AAMkGone{n}"), kind: "Delete" });
        }
    }
    let pieces = run_from(&standin, &from);
    let piece = list_of(&pieces);
    piece.check().unwrap();
    let list = piece.folders.as_ref().unwrap();
    assert!(list.afresh && !piece.hierarchy.is_empty() && list.changed.iter().any(|f| f.name == "Inbox"), "{list:?}");
    assert!(pieces.last().unwrap().errors.is_empty(), "{:?}", pieces.last().unwrap().errors);
}
