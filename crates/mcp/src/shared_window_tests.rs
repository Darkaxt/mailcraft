// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An agent and the owner share one window (#620): the agent names the messages it acts on, and
//! reading doesn't move the owner's folder, search or selection.

use mailcraft_engine::Session;
use mailcraft_engine::agent::Class;
use mailcraft_engine::model::FolderKind;
use serde_json::json;

use crate::Headless;
use crate::tools::{Policy, call_tool};

fn sample() -> Session {
    Session::new(mailcraft_engine::sample::mailbox(1_791_993_600, 0))
}

fn failed(h: &mut Headless, pol: &Policy, command: &str, params: serde_json::Value) -> Option<String> {
    let r = call_tool(h, pol, "execute", &json!({"command": command, "params": params}));
    r.is_error.then(|| r.content[0]["text"].as_str().unwrap_or("").to_string())
}

#[test]
fn an_agent_names_the_messages_it_deletes() {
    let mut h = Headless::new(sample(), Class::ALL.to_vec());
    let pol = Policy { files: None, allow: Class::ALL.to_vec() };
    let ids: Vec<u64> = h.session.mailbox.messages.values().filter(|m| !m.draft).map(|m| m.id).take(2).collect();
    let (selected, named) = (ids[0], ids[1]);
    h.session.sel.messages = vec![selected];
    // Nothing named: the owner's selection is not the agent's to delete.
    for params in [json!({}), json!({"ids": []}), json!({"id": null})] {
        let e = failed(&mut h, &pol, "mail.delete", params);
        assert!(e.is_some_and(|e| e.contains("needs `ids`")));
    }
    assert!(h.session.mailbox.message(selected).is_some_and(|m| !in_bin(&h.session, m.folder)));
    // Named, it works.
    assert!(failed(&mut h, &pol, "mail.delete", json!({"ids": [named]})).is_none());
    assert!(h.session.mailbox.message(named).is_none_or(|m| in_bin(&h.session, m.folder)));
    assert!(h.session.mailbox.message(selected).is_some_and(|m| !in_bin(&h.session, m.folder)));
}

/// (The fork.) A window whose index still reads the search for the first `pending` listings.
struct Searching {
    pending: usize,
    /// The folder it lists, one more each time when the window moves on.
    folder: u64,
    moves: bool,
}

impl crate::backend::Backend for Searching {
    fn call(&mut self, _: &str, _: serde_json::Value) -> Result<serde_json::Value, String> {
        let running = self.pending > 0;
        self.folder += u64::from(self.moves);
        self.pending = self.pending.saturating_sub(1);
        Ok(
            json!({"folder": self.folder, "place": self.folder.to_string(), "messages": if running { json!([]) } else { json!([{"id": 7}]) }, "searchIndex": {"queryPending": running}}),
        )
    }
    fn has_ui(&self) -> bool {
        true
    }
    fn describe(&self) -> String {
        "searching".into()
    }
}

#[test]
fn a_listing_waits_for_its_search_to_be_over() {
    let pol = Policy { files: None, allow: Vec::new() };
    let search = json!({"query": "subject:daybreak", "scope": "mailbox"});
    let r = call_tool(&mut Searching { pending: 2, folder: 1, moves: false }, &pol, "list_messages", &search);
    let listed: serde_json::Value = serde_json::from_str(r.content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(listed["messages"][0]["id"], 7, "what was found before the search was over isn't the answer: {listed}");
    assert!(listed.get("searchUnfinished").is_none());
    // The window went to another folder meanwhile, or the search is the window's own: said, not waited for.
    for (moves, args) in [(true, search), (false, json!({"scope": "mailbox"}))] {
        let r = call_tool(&mut Searching { pending: 9, folder: 0, moves }, &pol, "list_messages", &args);
        let listed: serde_json::Value = serde_json::from_str(r.content[0]["text"].as_str().unwrap()).unwrap();
        assert!(listed["searchUnfinished"].is_string() && listed["folder"] == u64::from(moves), "{listed}");
    }
}

fn in_bin(s: &Session, folder: u64) -> bool {
    s.mailbox.folder(folder).is_some_and(|f| f.kind == FolderKind::Deleted)
}

/// The owner's filter and order are for the owner's list: an agent gets the folder whole, newest
/// first, and the window keeps them (#3413).
#[test]
fn listing_messages_isnt_narrowed_or_reordered_by_the_window() {
    let mut h = Headless::new(sample(), Vec::new());
    let pol = Policy { files: None, allow: Vec::new() };
    let listed = |h: &mut Headless, args: serde_json::Value| {
        let r = call_tool(h, &pol, "list_messages", &args);
        assert!(!r.is_error, "{:?}", r.content);
        r.content[0]["text"].as_str().unwrap_or("").to_string()
    };
    let asked = [json!({"folder": "inbox"}), json!({"folder": "inbox", "query": "is:read"}), json!({"folder": "inbox", "limit": 3})];
    let before: Vec<String> = asked.iter().map(|a| listed(&mut h, a.clone())).collect();
    h.session.run("view.filter", &json!({"value": "unread"})).unwrap();
    h.session.run("view.sort", &json!({"by": "subject", "then": [{"by": "from"}]})).unwrap();
    let view = h.session.view.clone();
    for (args, before) in asked.iter().zip(&before) {
        assert_eq!(&listed(&mut h, args.clone()), before, "{args}");
    }
    assert_eq!(h.session.view, view);
    // The list in view is still the owner's, filter and all. (The fork: it is what an agent gets that
    // names neither a folder nor a search.)
    let named_nothing: serde_json::Value = serde_json::from_str(&listed(&mut h, json!({}))).unwrap();
    assert!(named_nothing["messages"].as_array().unwrap().iter().all(|m| m["read"] == false), "{named_nothing}");
    let in_view = h.session.run("mail.list", &json!({})).unwrap();
    assert!(in_view["messages"].as_array().unwrap().iter().all(|m| m["read"] == false), "{in_view}");
}

#[test]
fn the_owners_delete_still_uses_the_selection() {
    let mut s = sample();
    let id = s.mailbox.messages.values().find(|m| !m.draft).map(|m| m.id).unwrap();
    s.sel.messages = vec![id];
    s.run("mail.delete", &json!({})).unwrap();
    assert!(s.mailbox.message(id).is_none_or(|m| in_bin(&s, m.folder)));
}

#[test]
fn listing_messages_leaves_the_owners_folder_search_and_selection() {
    let mut h = Headless::new(sample(), Vec::new());
    let pol = Policy { files: None, allow: Vec::new() };
    let folder_of = |h: &Headless, kind| h.session.mailbox.folders.iter().find(|f| f.kind == kind).unwrap().id;
    let (inbox, sent) = (folder_of(&h, FolderKind::Inbox), folder_of(&h, FolderKind::Sent));
    h.session.run("folder.select", &json!({"id": inbox})).unwrap();
    h.session.run("view.search", &json!({"query": "roadmap"})).unwrap();
    let id = h.session.rows().first().map(|r| r.id).unwrap();
    h.session.run("mail.select", &json!({"id": id})).unwrap();
    let (folder, search, sel) = (h.session.view.folder, h.session.view.search.clone(), h.session.sel.clone());
    for args in [json!({"folder": sent, "query": "is:unread"}), json!({"folder": "Inbox"}), json!({"query": "atlas"}), json!({})] {
        let r = call_tool(&mut h, &pol, "list_messages", &args);
        assert!(!r.is_error, "{:?}", r.content);
        assert_eq!((h.session.view.folder, &h.session.view.search, &h.session.sel), (folder, &search, &sel), "{args}");
    }
    // And it still answers for the folder it was asked about.
    let r = call_tool(&mut h, &pol, "list_messages", &json!({"folder": "Inbox", "query": "is:unread"}));
    let text = r.content[0]["text"].as_str().unwrap_or("");
    assert!(text.contains("\"messages\""), "{text}");
}

#[test]
fn omitted_query_uses_the_selected_saved_search_and_explicit_folder_does_not() {
    let mut mailbox = mailcraft_engine::model::Mailbox::with_local_account("Owner", "owner@example.org");
    let account = mailbox.accounts[0].id;
    let inbox = mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    for subject in ["SavedQueryNeedle", "Different mail"] {
        mailbox.add_message(mailcraft_engine::model::Message { account, folder: inbox, subject: subject.into(), ..Default::default() }).unwrap();
    }
    let mut h = Headless::new(Session::new(mailbox), Vec::new());
    let pol = Policy { files: None, allow: Vec::new() };
    let inbox = h.session.mailbox.folders.iter().find(|f| f.kind == FolderKind::Inbox).unwrap().id;
    let id = h
        .session
        .run("folder.newSearchFolder", &json!({"name":"Selected subject","query":"subject:SavedQueryNeedle","scope":"mailbox","folder":inbox}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    h.session.run("searchFolders.select", &json!({"id":id})).unwrap();
    let expected = h.session.run("mail.list", &json!({})).unwrap();
    assert_eq!(expected["total"], 1, "the fixture must exercise a strict subset of mail");
    let view = h.session.view.clone();
    let selection = h.session.sel.clone();
    let result = call_tool(&mut h, &pol, "list_messages", &json!({}));
    assert!(!result.is_error, "{:?}", result.content);
    let actual: serde_json::Value = serde_json::from_str(result.content[0]["text"].as_str().unwrap()).unwrap();
    let ids = |value: &serde_json::Value| value["messages"].as_array().unwrap().iter().map(|row| row["id"].as_u64().unwrap()).collect::<Vec<_>>();
    assert_eq!(actual["total"], expected["total"]);
    assert_eq!(ids(&actual), ids(&expected));
    let expected = h.session.run("mail.list", &json!({"folder":inbox})).unwrap();
    let result = call_tool(&mut h, &pol, "list_messages", &json!({"folder":inbox}));
    assert!(!result.is_error, "{:?}", result.content);
    let actual: serde_json::Value = serde_json::from_str(result.content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(actual["total"], expected["total"]);
    assert_eq!(ids(&actual), ids(&expected));
    assert_eq!(h.session.view, view);
    assert_eq!(h.session.sel, selection);
}

/// A conversation open in the window lists its messages again under its row: an agent's list of
/// that folder had them twice, and out of their order.
#[test]
fn a_conversation_open_in_the_window_is_listed_to_an_agent_as_closed() {
    let mut h = Headless::new(sample(), Vec::new());
    h.session.run("folder.select", &json!({"kind": "inbox"})).unwrap();
    h.session.run("view.conversations", &json!({"value": true})).unwrap();
    let inbox = json!({"folder": "inbox"});
    let closed = h.session.run("mail.list", &inbox).unwrap();
    let row = closed["messages"].as_array().unwrap().iter().find(|m| m.get("conversation").is_some()).unwrap()["id"].clone();
    assert_eq!(h.session.run("mail.expandConversation", &json!({"id": row})).unwrap()["open"], true);
    let view = h.session.view.clone();
    assert_eq!(h.session.run("mail.list", &inbox).unwrap(), closed);
    assert_eq!(h.session.view, view);
}
