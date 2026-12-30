// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The folder tree and its server's (#3304, #3343, #3362), as [`crate::Mailbox::repair`] and
//! [`crate::Mailbox::delete_folder`] keep them:
//!
//! - following a folder's parents always ends at the top;
//! - deleting a folder for good asks the server for every folder that goes, by where each lies there;
//! - a deletion waits only for a folder that isn't here;
//! - a repair is never a change the server is asked for.
//!
//! Every name and id is invented.

use proptest::prelude::*;

use crate::sync::Shown;
use crate::*;

/// An Exchange server account whose folder list was read.
fn mailbox() -> (Mailbox, Id) {
    let mut mb = Mailbox::with_local_account("Ada Lovelace", "ada@example.org");
    let account = mb.accounts[0].id;
    mb.accounts[0].kind = AccountKind::Exchange;
    mb.accounts[0].ews =
        Some(EwsServer { url: "https://exchange.example.org/EWS/Exchange.asmx".into(), hierarchy: "H".into(), parents: true, ..Default::default() });
    (mb, account)
}

/// A folder the server has at `there` (its id is its name; empty: the top), which lies there here too.
fn served(mb: &mut Mailbox, account: Id, name: &str, there: &str) -> Id {
    let parent = mb.folder_by_server(account, there);
    let id = mb.add_folder(account, parent, name).unwrap();
    mb.folder_mut(id).unwrap().server = Some(ServerFolder { id: name.into(), name: name.into(), parent: there.into(), ..Default::default() });
    id
}

/// Put `id` under `parent` with no check, as a file or an older version may have it.
fn put(mb: &mut Mailbox, id: Id, parent: Option<Id>) {
    mb.folder_mut(id).unwrap().set_parent(parent);
}

/// The mailbox as it is after it was saved and opened again.
fn reopened(mb: &Mailbox) -> Mailbox {
    let mut back: Mailbox = serde_json::from_str(&serde_json::to_string(mb).unwrap()).unwrap();
    back.repair();
    back
}

/// The folders the server would be asked to move: those that lie elsewhere here than there.
fn moves(mb: &Mailbox) -> Vec<String> {
    let there = |f: &Folder| f.parent.map_or(Some(String::new()), |p| mb.folder(p).and_then(|p| p.server.as_ref()).map(|s| s.id.clone()));
    let mut out: Vec<String> =
        mb.folders.iter().filter(|f| f.server.as_ref().is_some_and(|s| there(f).as_ref() != Some(&s.parent))).map(|f| f.name.clone()).collect();
    out.sort();
    out
}

fn deletions(mb: &Mailbox) -> Vec<&str> {
    let mut out: Vec<&str> =
        mb.queued.iter().filter_map(|q| if let Queued::DeleteFolder { id, .. } = q { Some(id.as_str()) } else { None }).collect();
    out.sort_unstable();
    out
}

fn loops(mb: &Mailbox) -> bool {
    mb.folders
        .iter()
        .any(|f| std::iter::successors(f.parent, |p| mb.folder(*p).and_then(|p| p.parent)).take(mb.folders.len() + 1).count() > mb.folders.len())
}

/// Projects with Clients and Old in it, Invoices in Clients, as the server has them.
fn tree() -> (Mailbox, Id, [Id; 4]) {
    let (mut mb, account) = mailbox();
    let projects = served(&mut mb, account, "Projects", "");
    let clients = served(&mut mb, account, "Clients", "Projects");
    let old = served(&mut mb, account, "Old", "Projects");
    let invoices = served(&mut mb, account, "Invoices", "Clients");
    (mb, account, [projects, clients, old, invoices])
}

#[test]
fn a_saved_loop_leaves_the_owners_other_moves_waiting() {
    let (mut mb, _, [projects, clients, old, invoices]) = tree();
    put(&mut mb, projects, Some(clients));
    put(&mut mb, invoices, Some(old));
    let mb = reopened(&mb);
    assert!(!loops(&mb));
    assert_eq!(moves(&mb), ["Invoices"]);
}

/// What an older version left when a listing brought back a folder whose deletion waited (#3362).
#[test]
fn a_saved_deletion_of_a_folder_that_is_here_again_is_dropped() {
    let (mut mb, account, [_, clients, ..]) = tree();
    let waits = |id: &str, folders: &[&str]| Queued::DeleteFolder { account, id: id.into(), shown: Shown::of(id, folders.iter().copied(), []) };
    // Clients is here again; of Gone, only Old, which was in it.
    mb.queued = vec![waits("Clients", &["Clients"]), waits("Gone", &["Gone", "Old"]), waits("Away", &["Away"])];
    put(&mut mb, clients, None);
    let mb = reopened(&mb);
    assert_eq!(deletions(&mb), ["Away"]);
    assert_eq!(moves(&mb), ["Clients"], "the owner's move still goes up");
    // (Gone may be on the server still: the list read afresh says so.)
    assert_eq!(mb.accounts[0].ews.as_ref().unwrap().hierarchy, "");
}

proptest! {
    /// Whatever a file says of where folders lie, here and on the server, opening it leaves no
    /// loop, and moves no folder on the server that didn't lie elsewhere here before.
    #[test]
    fn any_saved_tree_opens_without_a_loop(places in proptest::collection::vec((0usize..14, 0usize..14), 1..12)) {
        let (mut mb, account) = mailbox();
        let ids: Vec<Id> = (0..places.len()).map(|n| served(&mut mb, account, &format!("f{n}"), "")).collect();
        for (n, (here, there)) in places.iter().enumerate() {
            put(&mut mb, ids[n], ids.get(*here).copied());
            let there = if *there < ids.len() { format!("f{there}") } else { String::new() };
            mb.folder_mut(ids[n]).unwrap().server.as_mut().unwrap().parent = there;
        }
        let asked = moves(&mb);
        let after = reopened(&mb);
        prop_assert!(!loops(&after));
        prop_assert!(moves(&after).iter().all(|name| asked.contains(name)), "{:?} then {:?}", asked, moves(&after));
    }
}
