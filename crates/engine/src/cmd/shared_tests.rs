// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Shared mailboxes through Microsoft Graph (#70): opened under a Microsoft account, read with
//! its sign-in at their own address, and kept apart from it. (Against the Graph stand-in:
//! `crates/net/src/graph/mail/shared_tests.rs`.)

use mailcraft_model::sync::{FolderListing, GraphFolder, GraphMailResult, GraphMessage, MessageChange, MessagePage, ServerMessage};
use mailcraft_model::{AccountKind, FolderKind, Id};
use serde_json::json;

use crate::Session;
use crate::cmd::graph_mail::{apply_graph_mail, graph_fetch_request, graph_mail_request};

const OWNER: &str = "owner@example.org";
const SHARED: &str = "support@example.org";

/// A session with a Microsoft account kept in step through Graph, and a local one; their ids.
fn session() -> (Session, Id, Id) {
    let mut s = Session::empty();
    let local = s.run("account.add", &json!({"email": "ada@example.org"})).unwrap()["id"].as_u64().unwrap();
    let owner = s.run("account.add", &json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    (s, local, owner)
}

fn add(s: &mut Session, params: serde_json::Value) -> Result<Id, String> {
    s.run("account.addSharedMailbox", &params).map(|v| v["id"].as_u64().unwrap_or(0)).map_err(|e| e.to_string())
}

/// What a mailbox's server lists: the Inbox and the Deleted Items, by ids that every mailbox of
/// these tests uses alike.
fn listing(account: Id, email: &str) -> GraphMailResult {
    let folder = |id: &str, name: &str, kind| GraphFolder { id: id.into(), name: name.into(), kind, ..Default::default() };
    let folders = vec![folder("in", "Inbox", FolderKind::Inbox), folder("de", "Deleted Items", FolderKind::Deleted)];
    GraphMailResult { account, email: email.into(), listing: Some(FolderListing { folders, complete: true }), ..Default::default() }
}

fn page(account: Id, email: &str, ids: &[&str]) -> GraphMailResult {
    let messages = ids
        .iter()
        .map(|id| GraphMessage {
            server: ServerMessage { id: (*id).into(), folder: "in".into(), ..Default::default() },
            subject: format!("{email}: {id}"),
            ..Default::default()
        })
        .collect();
    let page = MessagePage {
        folder: "in".into(),
        messages,
        link: "https://graph.example.org/delta?$deltatoken=1".into(),
        caught_up: true,
        ..Default::default()
    };
    GraphMailResult { account, email: email.into(), pages: vec![page], whole: true, ..Default::default() }
}

#[test]
fn a_shared_mailbox_is_added_under_a_microsoft_account_and_removed_again() {
    let (mut s, local, owner) = session();
    let shared = add(&mut s, json!({"address": SHARED})).unwrap();
    let a = s.mailbox.account(shared).unwrap();
    assert_eq!((a.email.as_str(), a.kind, a.shared_of), (SHARED, AccountKind::Microsoft, Some(owner)));
    let listed = s.run("account.list", &json!({})).unwrap();
    assert!(listed["accounts"].as_array().unwrap().iter().any(|a| a["sharedOf"] == json!(owner) && a["email"] == SHARED));
    // Refused: under an account that isn't a Microsoft one, twice, an address that isn't one.
    assert!(add(&mut s, json!({"account": local, "address": "sales@example.org"})).unwrap_err().contains("Microsoft Graph"));
    assert!(add(&mut s, json!({"address": "Support@Example.org"})).unwrap_err().contains("already here"));
    assert!(add(&mut s, json!({"address": "support@example.org/../../me"})).unwrap_err().contains("isn't an e-mail address"));
    assert!(add(&mut s, json!({"account": shared, "address": "sales@example.org"})).unwrap_err().contains("can't open another"));
    assert!(add(&mut s, json!({})).is_err());
    // Removed by its address, or its id; an account that isn't one isn't removed this way.
    assert!(s.run("account.removeSharedMailbox", &json!({"id": owner})).is_err());
    assert!(s.run("account.removeSharedMailbox", &json!({"address": "nobody@example.org"})).is_err());
    s.run("account.removeSharedMailbox", &json!({"address": "SUPPORT@example.org"})).unwrap();
    assert!(s.mailbox.account(shared).is_none() && s.mailbox.folders.iter().all(|f| f.account != shared));
    let again = add(&mut s, json!({"account": owner, "address": SHARED})).unwrap();
    s.run("account.removeSharedMailbox", &json!({"id": again})).unwrap();
    assert!(s.run("account.removeSharedMailbox", &json!({"id": again})).is_err());
}

#[test]
fn an_account_goes_with_its_shared_mailboxes() {
    let mut s = Session::empty();
    let owner = s.run("account.add", &json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let shared = add(&mut s, json!({"address": SHARED})).unwrap();
    s.run("account.add", &json!({"email": "ada@example.org"})).unwrap();
    s.run("account.remove", &json!({"id": owner})).unwrap();
    assert!(s.mailbox.account(shared).is_none(), "it goes with its owner");
    assert!(s.mailbox.folder(s.view.folder).is_some(), "the folder on screen is one that is there");
}

/// #313: the only account goes the same way, and leaves an empty mailbox, as at a first start.
#[test]
fn the_only_account_goes_with_its_shared_mailboxes_too() {
    let mut s = Session::empty();
    let owner = s.run("account.add", &json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let shared = add(&mut s, json!({"address": SHARED})).unwrap();
    s.run("account.remove", &json!({"id": owner})).unwrap();
    assert!(s.mailbox.account(shared).is_none() && s.mailbox.folders.iter().all(|f| f.account != shared));
    assert!(matches!(s.mailbox.accounts.as_slice(), [a] if a.email.is_empty() && a.kind == AccountKind::Local), "{:?}", s.mailbox.accounts);
    assert!(s.mailbox.folder(s.view.folder).is_some_and(|f| s.mailbox.placeholder() == Some(f.account)));
}

/// #313: a mailbox always has an account, even when a file's only one is a shared mailbox whose
/// owner is missing (a file may say anything) and it is closed.
#[test]
fn closing_a_shared_mailbox_that_is_all_there_is_leaves_an_empty_mailbox() {
    let mut mb = mailcraft_model::Mailbox::default();
    let shared =
        mb.add_account(mailcraft_model::Account { email: SHARED.into(), kind: AccountKind::Microsoft, shared_of: Some(4_242), ..Default::default() });
    let mut s = Session::at(mb, 1_800_000_000, 0);
    s.run("account.removeSharedMailbox", &json!({"id": shared})).unwrap();
    assert!(s.mailbox.placeholder().is_some(), "{:?}", s.mailbox.accounts);
    assert!(s.mailbox.folder(s.view.folder).is_some());
}

#[test]
fn a_shared_mailbox_is_read_at_its_own_address_with_its_owners_sign_in() {
    let (mut s, _, owner) = session();
    let shared = add(&mut s, json!({"address": SHARED})).unwrap();
    let mine = graph_mail_request(&s, owner).unwrap();
    assert_eq!((mine.email.as_str(), mine.shared), (OWNER, false));
    let theirs = graph_mail_request(&s, shared).unwrap();
    assert_eq!((theirs.account, theirs.email.as_str(), theirs.shared), (shared, SHARED, true));
    let fetch = graph_fetch_request(&s, shared, None, 10).unwrap();
    assert_eq!((fetch.email.as_str(), fetch.shared), (SHARED, true));
    // Its Graph request by command says so too.
    let asked = s.run("sync.graphRequest", &json!({"account": shared})).unwrap();
    assert_eq!((asked["email"].as_str(), asked["shared"].as_bool()), (Some(SHARED), Some(true)));
    // An answer for the owner's mailbox is not taken in by the shared one, nor the other way.
    assert!(apply_graph_mail(&mut s, listing(shared, OWNER)).is_err());
    assert!(apply_graph_mail(&mut s, listing(owner, SHARED)).is_err());
    // A shared mailbox whose owner is gone (a file may say so) isn't read at all.
    if let Ok(a) = s.mailbox.account_mut(shared) {
        a.shared_of = Some(9_999);
    }
    assert!(graph_mail_request(&s, shared).unwrap_err().to_string().contains("account is gone"));
}

/// A shared mailbox and its owner's, each with its Inbox and Deleted Items and the same ids
/// ("AAkA1"…, "in", "de"): what goes up for one must never name the other's.
fn both() -> (Session, Id, Id) {
    let (mut s, _, owner) = session();
    let shared = add(&mut s, json!({"address": SHARED})).unwrap();
    apply_graph_mail(&mut s, listing(shared, SHARED)).unwrap();
    apply_graph_mail(&mut s, page(shared, SHARED, &["AAkA1", "AAkA2"])).unwrap();
    apply_graph_mail(&mut s, listing(owner, OWNER)).unwrap();
    apply_graph_mail(&mut s, page(owner, OWNER, &["AAkA1"])).unwrap();
    (s, owner, shared)
}

fn theirs(s: &Session, shared: Id) -> Vec<Id> {
    let mut all: Vec<Id> = s.mailbox.messages.values().filter(|m| m.account == shared).map(|m| m.id).collect();
    all.sort_unstable();
    all
}

/// Whole here, as fetching it makes it.
fn whole(s: &mut Session, id: Id) {
    if let Ok(m) = s.mailbox.message_mut(id) {
        m.unfetched = false;
    }
}

// ---- where it shows: search, unread counts, Favorites (#70, second slice) ----

/// The owner's rules leave a shared mailbox's mail alone however they are run, as arriving mail
/// is left alone and `rules.fromMessage` refuses one of its messages: Run Rules Now over its
/// Inbox is refused, and a rule for every account (as a mailbox from before rules had accounts
/// holds) that deletes moves nothing on the shared mailbox's server.
#[test]
fn run_rules_now_over_a_shared_mailbox_leaves_its_mail_alone() {
    let (mut s, owner, shared) = both();
    let their_inbox = s.mailbox.folder_of_kind(shared, FolderKind::Inbox).unwrap();
    let before = theirs(&s, shared);
    assert_eq!(before.len(), 2);
    let gone = json!({"name": "Gone", "conditions": [{"type": "subjectContains", "value": "support@example.org"}], "actions": [{"type": "delete"}]});
    let every = s.run("rules.add", &gone).unwrap()["id"].as_u64().unwrap();
    s.mailbox.rules.iter_mut().find(|r| r.id == every).unwrap().account = 0;
    let mut mine = gone.clone();
    (mine["account"], mine["server"]) = (json!(owner), json!(false));
    s.run("rules.add", &mine).unwrap();
    let refused = s.run("rules.run", &json!({"folder": their_inbox})).unwrap_err().to_string();
    assert!(refused.contains("shared mailbox"), "{refused}");
    // Nor by the rules run as such, nor by the agent's question.
    let ids: Vec<Id> = s.mailbox.messages_in(their_inbox).map(|m| m.id).collect();
    let clock = s.rule_clock();
    for id in ids {
        assert!(s.mailbox.run_rules(id, true, &clock).is_empty());
    }
    let asked = graph_mail_request(&s, shared).unwrap();
    assert!(!asked.messages.iter().any(|c| matches!(c, MessageChange::Delete { .. } | MessageChange::Move { .. })), "{:?}", asked.messages);
    assert_eq!(theirs(&s, shared), before);
    // (In the fork the agent is asked as for a delete whenever a rule run could delete mail; the
    // command refuses anyway.)
    let verdict = crate::agent::check(&s, "rules.run", &json!({"folder": their_inbox}), &[]);
    assert!(matches!(verdict, crate::agent::Verdict::Ask(crate::agent::Class::Delete, _)), "{verdict:?}");
}

/// Add Shared Mailbox can't be used for a personal Microsoft account (Outlook.com has no shared
/// mailboxes): the command says so before it is run, as the window's own check does, so that a
/// ribbon button that follows it is greyed rather than lit and then refused.
#[test]
fn add_shared_mailbox_is_disabled_when_the_only_microsoft_account_is_personal() {
    let mut s = Session::empty();
    s.run("account.add", &json!({"email": "ada@example.org"})).unwrap();
    assert!(!s.enabled("account.addSharedMailbox"), "a local account opens none");
    // Personal by what its sign-in said, and by an address of Outlook.com's own.
    let said = s
        .run("account.add", &json!({"email": "ada@personal.example", "kind": "microsoft", "auth": "oauth2", "directory": "personal"}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    assert!(!s.enabled("account.addSharedMailbox"), "a personal Microsoft account opens none");
    s.run("account.add", &json!({"email": "ada@outlook.com", "kind": "microsoft", "auth": "oauth2"})).unwrap();
    assert!(!s.enabled("account.addSharedMailbox"), "an Outlook.com address with nothing else said is a personal one");
    let refused = add(&mut s, json!({"address": SHARED})).unwrap_err();
    assert!(refused.contains("work or school"), "{refused}");
    let named = add(&mut s, json!({"account": said, "address": SHARED})).unwrap_err();
    assert!(named.contains("work or school"), "named, it is refused before it runs: {named}");
    assert!(s.mailbox.accounts.iter().all(|a| !a.is_shared()));
}

/// With a work or school account beside a personal one, the command is enabled and opens the
/// mailbox under the work account, the first that can have one; a shared mailbox itself never
/// counts as an account another one is opened under.
#[test]
fn add_shared_mailbox_is_enabled_for_a_work_account_and_never_for_a_shared_one() {
    let mut s = Session::empty();
    let personal = s
        .run("account.add", &json!({"email": "ada@personal.example", "kind": "microsoft", "auth": "oauth2", "directory": "personal"}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let work = s.run("account.add", &json!({"email": OWNER, "kind": "microsoft", "auth": "oauth2", "directory": "organisation"})).unwrap()["id"]
        .as_u64()
        .unwrap();
    assert!(s.enabled("account.addSharedMailbox"));
    let shared = add(&mut s, json!({"address": SHARED})).unwrap();
    assert_eq!(s.mailbox.account(shared).and_then(|a| a.shared_of), Some(work), "under the work account, not the personal one first");
    assert!(s.mailbox.account(personal).is_some_and(|a| !a.can_open_shared()));
    assert!(s.mailbox.account(shared).is_some_and(|a| !a.can_open_shared()), "a shared mailbox opens no other");
    // The work account becomes a personal one: the shared mailbox left over doesn't keep it enabled.
    if let Ok(a) = s.mailbox.account_mut(work) {
        a.oauth = Some(mailcraft_model::OAuth { directory: mailcraft_model::Directory::Personal, ..Default::default() });
    }
    assert!(!s.enabled("account.addSharedMailbox"));
}

// ---- the directory's search (Add Shared Mailbox) ----

/// A session with a work or school account, a personal one, a local one and a shared mailbox.
fn directory_session() -> (Session, Id, Id, Id, Id) {
    let mut s = Session::empty();
    let local = s.run("account.add", &json!({"email": "ada@example.org"})).unwrap()["id"].as_u64().unwrap();
    let personal = s
        .run("account.add", &json!({"email": "ada@personal.example", "kind": "microsoft", "auth": "oauth2", "directory": "personal"}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let work = s.run("account.add", &json!({"email": OWNER, "kind": "microsoft", "auth": "oauth2", "directory": "organisation"})).unwrap()["id"]
        .as_u64()
        .unwrap();
    let shared = add(&mut s, json!({"account": work, "address": SHARED})).unwrap();
    (s, local, personal, work, shared)
}

#[test]
fn a_directory_request_is_the_typed_text_as_it_is_sent() {
    let (mut s, ..) = directory_session();
    let work = s.mailbox.accounts.iter().find(|a| a.can_open_shared()).unwrap().id;
    let before = serde_json::to_string(&s.mailbox).unwrap();
    let asked = s.run("sync.directoryRequest", &json!({"account": work, "text": "  Help\tDesk & co\u{200b}  "})).unwrap();
    assert_eq!(asked, json!({"account": work, "text": "Help Desk co"}));
    // Cut to 64 characters.
    let long = "a".repeat(200);
    let asked = s.run("sync.directoryRequest", &json!({"account": work, "text": long})).unwrap();
    assert_eq!(asked["text"].as_str().unwrap().chars().count(), 64);
    // Fewer than two characters left: nothing to ask, and it says so.
    for typed in ["", "a", " a ", "&", "\u{200b}b\u{200b}"] {
        let refused = s.run("sync.directoryRequest", &json!({"account": work, "text": typed})).unwrap_err().to_string();
        assert!(refused.contains("at least two"), "{typed:?}: {refused}");
    }
    assert_eq!(serde_json::to_string(&s.mailbox).unwrap(), before, "nothing of it is kept");
}

#[test]
fn a_directory_request_is_for_a_work_or_school_account_only() {
    let (mut s, local, personal, work, shared) = directory_session();
    assert!(s.run("sync.directoryRequest", &json!({"account": work, "text": "he"})).is_ok());
    for account in [local, personal, shared, 9_999] {
        assert!(s.run("sync.directoryRequest", &json!({"account": account, "text": "help"})).is_err(), "{account}");
    }
    for params in
        [json!({}), json!({"text": "help"}), json!({"account": work}), json!({"account": work, "text": 7}), json!({"account": "x", "text": "he"})]
    {
        assert!(s.run("sync.directoryRequest", &params).is_err(), "{params}");
    }
}

#[test]
fn a_directory_request_waits_while_working_offline() {
    let (mut s, .., work, _) = directory_session();
    s.run("sync.offline", &json!({"value": true})).unwrap();
    assert!(s.run("sync.directoryRequest", &json!({"account": work, "text": "help"})).is_err());
}

#[test]
fn an_agent_never_searches_the_directory_nor_answers_its_permission() {
    use crate::agent::{Access, Class, Verdict, access, check};
    let (s, .., work, _) = directory_session();
    for id in ["sync.directoryRequest", "ui.searchDirectory", "ui.allowDirectory"] {
        assert_eq!(access(id), Some(Access::Never), "{id}");
        for allow in [&[][..], &Class::ALL[..]] {
            for params in [json!({"account": work, "text": "help"}), json!({"account": work, "confirmed": true}), json!({})] {
                assert!(matches!(check(&s, id, &params, allow), Verdict::Refuse(_)), "{id} {params} {allow:?}");
            }
        }
    }
}
