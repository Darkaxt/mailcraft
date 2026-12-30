// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Folders moved and deleted for good while the server refuses, answers late or lists them again
//! (#3304, #3343, #3362), for the accounts whose folder changes go up: an Exchange server account,
//! its online archive and a Microsoft account. Results are made by hand; every name and id is
//! invented. (The tree itself: `mailcraft-model`'s `folder_tree_tests`. Against the stand-in:
//! `apps/mailcraft/src/ews_up_flow.rs`.)

use mailcraft_model::sync::{
    ArchiveSeen, ChangeOutcome, EwsFolderDeltas, EwsMailResult, FolderChange, FolderChangeDone, FolderListing, GraphFolder, GraphMailResult,
};
use mailcraft_model::{FolderKind, Id, Queued};
use serde_json::{Value, json};

use super::ews_mail::{apply_ews_mail, ews_mail_request};
use super::graph_mail::{apply_graph_mail, graph_mail_request};
use crate::Session;

const ME: &str = "ada@example.org";
const URL: &str = "https://exchange.example.org/EWS/Exchange.asmx";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Exchange,
    Archive,
    Microsoft,
}

const KINDS: [Kind; 3] = [Kind::Exchange, Kind::Archive, Kind::Microsoft];

/// An account of a kind, and its server's folders as the server has them: (id, the folder it lies
/// in, name). An id is its folder's name.
struct Desk {
    s: Session,
    kind: Kind,
    account: Id,
    there: Vec<(String, String)>,
}

fn listed(id: &str, parent: &str) -> GraphFolder {
    let kind = if id == "Deleted Items" { FolderKind::Deleted } else { FolderKind::Custom };
    GraphFolder { id: id.into(), parent: parent.into(), name: id.into(), kind, ..Default::default() }
}

impl Desk {
    /// Deleted Items and the folders `there`, listed.
    fn new(kind: Kind, there: &[(&str, &str)]) -> Desk {
        let mut s = Session::empty();
        let added = match kind {
            Kind::Microsoft => s.run("account.add", &json!({"email": ME, "kind": "microsoft"})),
            _ => s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": URL}})),
        };
        let mut account = added.unwrap()["id"].as_u64().unwrap();
        if kind == Kind::Archive {
            let seen = EwsMailResult { account, email: ME.into(), url: URL.into(), archive: Some(ArchiveSeen::Present), ..Default::default() };
            apply_ews_mail(&mut s, seen).unwrap();
            account = s.mailbox.archive_of(account).unwrap().id;
        }
        let there = std::iter::once(&("Deleted Items", "")).chain(there).map(|(id, parent)| ((*id).into(), (*parent).into())).collect();
        let mut desk = Desk { s, kind, account, there };
        let all: Vec<String> = desk.there.iter().map(|(id, _)| id.clone()).collect();
        desk.run(Vec::new(), &all.iter().map(String::as_str).collect::<Vec<_>>());
        desk
    }

    /// A run that brings what became of `changes`, and the folder list: the whole of it for a
    /// Microsoft account; for the others `named` alone, as changed.
    fn run(&mut self, changes: Vec<FolderChangeDone>, named: &[&str]) -> Value {
        let account = self.account;
        let mut list: Vec<GraphFolder> = self.there.iter().map(|(id, parent)| listed(id, parent)).collect();
        if self.kind == Kind::Microsoft {
            let listing = Some(FolderListing { folders: list, complete: true });
            return apply_graph_mail(&mut self.s, GraphMailResult { account, email: ME.into(), changes, listing, ..Default::default() }).unwrap();
        }
        list.retain(|f| named.contains(&f.id.as_str()));
        let first = self.s.mailbox.folders.iter().all(|f| f.account != account || f.server.is_none());
        let folders = Some(EwsFolderDeltas { changed: list, afresh: first, ..Default::default() });
        let hierarchy = "H".into();
        apply_ews_mail(&mut self.s, EwsMailResult { account, email: ME.into(), url: URL.into(), changes, folders, hierarchy, ..Default::default() })
            .unwrap()
    }

    /// A run that ended after the server answered `changes`, before the folder list.
    fn cut(&mut self, changes: Vec<FolderChangeDone>) -> Value {
        let (account, email) = (self.account, ME.to_owned());
        match self.kind {
            Kind::Microsoft => apply_graph_mail(&mut self.s, GraphMailResult { account, email, changes, stopped: true, ..Default::default() }),
            _ => apply_ews_mail(&mut self.s, EwsMailResult { account, email, url: URL.into(), changes, stopped: true, ..Default::default() }),
        }
        .unwrap()
    }

    /// What the next run would ask for.
    fn asks(&self) -> Vec<FolderChange> {
        match self.kind {
            Kind::Microsoft => graph_mail_request(&self.s, self.account).unwrap().changes,
            _ => ews_mail_request(&self.s, self.account, false).unwrap().changes,
        }
    }

    fn deletions(&self) -> Vec<String> {
        let id = |c: FolderChange| if let FolderChange::Delete { id, .. } = c { Some(id) } else { None };
        self.asks().into_iter().filter_map(id).collect()
    }

    fn moves(&self) -> Vec<(String, String)> {
        let of = |c: FolderChange| if let FolderChange::Move { id, parent, .. } = c { Some((id, parent)) } else { None };
        self.asks().into_iter().filter_map(of).collect()
    }

    fn id(&self, server: &str) -> Id {
        self.find(server).unwrap_or_else(|| panic!("{server} isn't here ({:?})", self.kind))
    }

    fn find(&self, server: &str) -> Option<Id> {
        self.s.mailbox.folder_by_server(self.account, server)
    }

    fn path(&self, server: &str) -> String {
        self.s.mailbox.folder_path(self.id(server))
    }

    fn move_to(&mut self, server: &str, to: Option<&str>) {
        let (id, to) = (self.id(server), to.map(|t| self.id(t)));
        self.s.run("folder.move", &json!({"id": id, "parent": to})).unwrap();
    }

    /// Deleted for good: a folder in Deleted Items already.
    fn delete(&mut self, server: &str) {
        let id = self.id(server);
        assert_eq!(self.s.run("folder.delete", &json!({"id": id})).unwrap()["permanently"], true);
    }
}

fn refused(change: &FolderChange) -> FolderChangeDone {
    FolderChangeDone { change: change.clone(), outcome: ChangeOutcome::Refused { why: "a folder of that name is there".into() } }
}

/// Clients in Projects, with Old beside it and Invoices in it; Clients moved to the top here, and
/// Projects then into Clients.
fn crossed(kind: Kind) -> Desk {
    let mut desk = Desk::new(kind, &[("Projects", ""), ("Clients", "Projects"), ("Old", "Projects"), ("Invoices", "Clients")]);
    desk.move_to("Clients", None);
    desk.move_to("Projects", Some("Clients"));
    desk
}

/// Everything lies as the server has it, and nothing is asked of it.
fn as_the_server_has_them(desk: &Desk, what: &str) {
    let paths: Vec<String> = ["Projects", "Clients", "Old", "Invoices"].iter().map(|f| desk.path(f)).collect();
    assert_eq!(paths, ["Projects", "Projects/Clients", "Projects/Old", "Projects/Clients/Invoices"], "{:?}, {what}", desk.kind);
    assert_eq!(desk.asks(), [], "{:?}, {what}", desk.kind);
}

#[test]
fn a_refused_move_whose_old_parent_was_moved_into_it_leaves_no_loop() {
    for kind in KINDS {
        let mut desk = crossed(kind);
        let asks = desk.asks();
        let [first, second] = asks.as_slice() else { panic!("{asks:?}") };
        assert!(matches!(first, FolderChange::Move { id, .. } if id == "Clients"), "{first:?}");
        // The run ended before the second move was answered.
        let said = desk.cut(vec![refused(first)]);
        as_the_server_has_them(&desk, "one answer");
        let lines = said["errors"].to_string();
        assert!(lines.contains("Clients") && lines.contains("Couldn't move the folder \\\"Projects\\\" on the server"), "{kind:?}: {lines}");
        // Both answered, in either order: each is said once.
        for order in [[first, second], [second, first]] {
            let mut desk = crossed(kind);
            let said = desk.cut(order.iter().map(|c| refused(c)).collect());
            as_the_server_has_them(&desk, "two answers");
            assert_eq!(said["errors"].as_array().unwrap().len(), 2, "{kind:?}: {said}");
        }
    }
}

/// Clients, with 2025 in it, deleted for good from Deleted Items.
fn deleted(kind: Kind) -> Desk {
    let mut desk = Desk::new(kind, &[("Clients", "Deleted Items"), ("2025", "Clients"), ("Work", "")]);
    desk.delete("Clients");
    desk
}

#[test]
fn a_folder_whose_deletion_waits_is_not_brought_back_by_a_listing() {
    for kind in KINDS {
        let mut desk = deleted(kind);
        for _ in 0..2 {
            desk.run(Vec::new(), &["Clients", "2025"]);
            assert_eq!((desk.find("Clients"), desk.find("2025")), (None, None), "{kind:?}");
            assert_eq!(desk.deletions(), ["Clients"], "{kind:?}");
        }
    }
}

#[test]
fn a_new_folder_of_the_same_name_isnt_taken_for_the_one_being_deleted() {
    for kind in KINDS {
        let mut desk = deleted(kind);
        let bin = desk.id("Deleted Items");
        let made = desk.s.mailbox.add_folder(desk.account, Some(bin), "Clients").unwrap();
        desk.run(Vec::new(), &["Clients"]);
        assert!(desk.s.mailbox.folder(made).unwrap().server.is_none(), "{kind:?}");
        assert_eq!(desk.deletions(), ["Clients"], "{kind:?}");
    }
}

/// The run lists the folders before the move out is answered: the move still waits, or the folder
/// would be shown at the top while the server has it in the one that goes.
#[test]
fn a_folder_moved_out_of_one_being_deleted_keeps_its_move() {
    for kind in KINDS {
        // (Straight in it, and in a folder under it.)
        for from in ["Clients", "2025"] {
            let mut desk = Desk::new(kind, &[("Clients", "Deleted Items"), ("2025", "Clients"), ("Kept", from)]);
            desk.move_to("Kept", None);
            desk.delete("Clients");
            for named in [&["Clients", "2025", "Kept"][..], &[]] {
                desk.run(Vec::new(), named);
                assert_eq!(desk.path("Kept"), "Kept", "{kind:?}");
                assert_eq!(desk.moves(), [("Kept".to_owned(), String::new())], "{kind:?}, {from}");
            }
        }
    }
}

#[test]
fn a_deletion_of_a_folder_that_is_here_is_not_sent() {
    for kind in KINDS {
        let mut desk = Desk::new(kind, &[("Clients", "")]);
        desk.s.mailbox.queued.push(Queued::DeleteFolder { account: desk.account, id: "Clients".into(), shown: Default::default() });
        assert_eq!(desk.asks(), [], "{kind:?}");
    }
}
