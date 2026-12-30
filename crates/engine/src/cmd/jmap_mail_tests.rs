// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A JMAP account (M6), as the engine works out what a host should read and takes in what it
//! brings back, with results made by hand. (Against the crate's JMAP server in the process itself:
//! `apps/mailcraft-cli/tests/jmap_mail.rs`.)

use mailcraft_model::sync::{FolderListing, GraphFetched, GraphFolder, GraphMessage, MessagePage, ServerMessage};
use mailcraft_model::{Address, FlagStatus, Message, SenderAddress};
use serde_json::json;

use super::*;

pub(super) const ME: &str = "ada@example.org";
pub(super) const SESSION: &str = "https://jmap.example.org/jmap/session";

/// A session with one JMAP account; its id.
pub(super) fn session() -> (Session, Id) {
    let mut s = Session::empty();
    let added = s.run("account.add", &json!({"email": ME, "kind": "jmap", "jmap": {"session": SESSION, "bearer": true}})).unwrap();
    (s, added["id"].as_u64().unwrap())
}

pub(super) fn folder(id: &str, parent: &str, name: &str, kind: FolderKind) -> GraphFolder {
    GraphFolder { id: id.into(), parent: parent.into(), name: name.into(), kind, ..Default::default() }
}

/// The server's mailboxes: the Inbox and its fellows by role, and two of the owner's, one inside
/// the other.
pub(super) fn mailboxes() -> Vec<GraphFolder> {
    vec![
        folder("M1", "", "Inbox", FolderKind::Inbox),
        folder("M2", "", "Sent", FolderKind::Sent),
        folder("M3", "", "Drafts", FolderKind::Drafts),
        folder("M4", "", "Trash", FolderKind::Deleted),
        folder("M5", "", "Projects", FolderKind::Custom),
        folder("M6", "M5", "Apollo", FolderKind::Custom),
    ]
}

/// An email as a window brings one that isn't here: what a list shows of it.
pub(super) fn email(id: &str, subject: &str, received: i64) -> GraphMessage {
    GraphMessage {
        server: ServerMessage { id: id.into(), size: 1_200, ..Default::default() },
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

pub(super) fn window(folder: &str, messages: Vec<GraphMessage>, afresh: bool) -> MessagePage {
    MessagePage { folder: folder.into(), messages, afresh, ..Default::default() }
}

/// A piece of a run of the account, more to come.
pub(super) fn piece(account: Id) -> JmapMailResult {
    JmapMailResult { account, email: ME.into(), partial: true, ..Default::default() }
}

/// A run as a host hands it over: the listing, one piece for each window, and the last piece,
/// which says whether the run went well. What taking in the last piece answered.
pub(super) fn run(s: &mut Session, account: Id, pages: Vec<MessagePage>, whole: bool) -> Value {
    apply_jmap_mail(s, JmapMailResult { listing: Some(FolderListing { folders: mailboxes(), complete: true }), ..piece(account) }).unwrap();
    for page in pages {
        apply_jmap_mail(s, JmapMailResult { pages: vec![page], ..piece(account) }).unwrap();
    }
    apply_jmap_mail(s, JmapMailResult { whole, partial: false, ..piece(account) }).unwrap()
}

/// The message of the account the server calls `id`.
pub(super) fn here<'s>(s: &'s Session, account: Id, id: &str) -> Option<&'s Message> {
    s.mailbox.messages.values().map(|m| &**m).find(|m| m.account == account && m.server.as_ref().is_some_and(|server| server.id == id))
}

pub(super) fn folder_here(s: &Session, account: Id, server: &str) -> Id {
    s.mailbox.folder_by_server(account, server).unwrap()
}

#[test]
fn a_jmap_account_is_made_with_its_server_and_no_mail_servers() {
    let (mut s, account) = session();
    let a = s.mailbox.account(account).unwrap();
    assert_eq!((a.kind, a.incoming.is_none(), a.outgoing.is_none(), a.oauth.is_none()), (AccountKind::Jmap, true, true, true));
    assert_eq!(a.jmap, Some(JmapServer { session: SESSION.into(), bearer: true }));
    // It isn't an IMAP account: no IMAP request is made of it.
    assert!(super::super::account::sync_request(&s, account).is_err());
    let listed = s.run("account.list", &json!({})).unwrap();
    let mine = listed["accounts"].as_array().unwrap().iter().find(|a| a["id"].as_u64() == Some(account)).unwrap().clone();
    assert_eq!(
        (mine["kind"].as_str(), mine["jmap"]["server"].as_str(), mine["jmap"]["bearer"].as_bool()),
        (Some("jmap"), Some("https://jmap.example.org"), Some(true))
    );
    // (The list says where it connects, not the rest of the session's address.)
    assert!(!listed.to_string().contains("/jmap/session"), "{listed}");
    // Plain http to this computer is for tests, and is taken; the secret is a password unless said.
    let local = s.run("account.add", &json!({"email": "bo@example.org", "kind": "jmap", "jmap": {"session": "http://127.0.0.1:8080/jmap"}})).unwrap();
    let local = s.mailbox.account(local["id"].as_u64().unwrap()).unwrap();
    assert_eq!(local.jmap, Some(JmapServer { session: "http://127.0.0.1:8080/jmap".into(), bearer: false }));
}

#[test]
fn a_session_address_that_cant_be_used_makes_no_account() {
    let mut s = Session::empty();
    for jmap in [
        json!({"session": "http://jmap.example.org/jmap"}),
        json!({"session": "https://ada:secret@jmap.example.org/jmap"}),
        json!({"session": "https://jmap.example.org/jmap\r\nHost: elsewhere.example"}),
        json!({"session": ""}),
        json!({}),
        json!({"session": 7}),
        json!({"session": SESSION, "bearer": "yes"}),
        json!(SESSION),
    ] {
        let why = s.run("account.add", &json!({"email": ME, "kind": "jmap", "jmap": jmap})).unwrap_err().to_string();
        assert!(why.starts_with("bad parameters: `jmap"), "{jmap}: {why}");
    }
    // Nor without one at all.
    let why = s.run("account.add", &json!({"email": ME, "kind": "jmap"})).unwrap_err().to_string();
    assert_eq!(why, "bad parameters: `jmap.session` is empty");
    assert!(s.mailbox.accounts.iter().all(|a| a.kind != AccountKind::Jmap));
    assert!(s.run("account.add", &json!({"email": ME, "kind": "carrier pigeon"})).is_err());
}

#[test]
fn an_account_doesnt_turn_into_a_jmap_account_or_out_of_one() {
    let (mut s, account) = session();
    let why = s.run("account.edit", &json!({"id": account, "kind": "imap", "incoming": {"host": "imap.example.org"}})).unwrap_err().to_string();
    assert_eq!(why, "an account becomes a JMAP account, or stops being one, only by being removed and added again");
    let imap = s.run("account.add", &json!({"email": "bo@example.org", "incoming": {"host": "imap.example.org"}})).unwrap()["id"].as_u64().unwrap();
    assert!(s.run("account.edit", &json!({"id": imap, "kind": "jmap", "jmap": {"session": SESSION}})).is_err());
    assert_eq!(s.mailbox.account(imap).map(|a| (a.kind, a.jmap.is_none())), Some((AccountKind::Imap, true)));
    // What only a JMAP server says of itself, a mailbox file said of this one (#1524): gone with the next change.
    s.mailbox.account_mut(imap).unwrap().encrypted_bodies = true;
    s.run("account.edit", &json!({"id": imap, "name": "Bo"})).unwrap();
    assert!(!s.mailbox.account(imap).unwrap().encrypted_bodies);
    // Its server is a setting like any: the address, and whether the secret is a bearer token.
    s.run("account.edit", &json!({"id": account, "jmap": {"bearer": false}})).unwrap();
    assert_eq!(s.mailbox.account(account).unwrap().jmap, Some(JmapServer { session: SESSION.into(), bearer: false }));
    assert!(s.run("account.edit", &json!({"id": account, "jmap": {"session": "http://jmap.example.org/jmap"}})).is_err());
    assert_eq!(s.mailbox.account(account).unwrap().jmap.as_ref().map(|j| j.session.as_str()), Some(SESSION));
    // Until its mail is here, it may be pointed anywhere; once it is, its session address and its
    // own stay, even for another path on the same server.
    s.run("account.edit", &json!({"id": account, "jmap": {"session": "https://mail.example.net/jmap"}})).unwrap();
    s.run("account.edit", &json!({"id": account, "jmap": {"session": SESSION}})).unwrap();
    run(&mut s, account, vec![], true);
    let why = s.run("account.edit", &json!({"id": account, "jmap": {"session": "https://mail.example.net/jmap"}})).unwrap_err().to_string();
    assert_eq!(why, "a JMAP account's server and address can't be changed once its mail is here: remove it and add the other one");
    assert!(s.run("account.edit", &json!({"id": account, "email": "bo@example.org"})).is_err());
    assert!(s.run("account.edit", &json!({"id": account, "jmap": {"session": "https://jmap.example.org/.well-known/jmap"}})).is_err());
    s.run("account.edit", &json!({"id": account, "jmap": {"session": format!(" {SESSION} "), "bearer": true}, "name": "Ada at work"})).unwrap();
    let a = s.mailbox.account(account).unwrap();
    assert_eq!((a.name.as_str(), a.jmap.as_ref().map(|j| j.session.as_str())), ("Ada at work", Some(SESSION)));
}

/// Run Rules Now with a rule that copies and flags a JMAP account's mail (#566): a message not
/// downloaded yet isn't copied, in its account or onto this computer, where the copy would never
/// be whole (its server isn't asked to make it), as one out of a Microsoft or an Exchange server
/// account isn't; the rest of the rule acts on it. One downloaded is copied.
#[test]
fn run_rules_now_doesnt_copy_jmap_mail_not_downloaded_yet() {
    let (mut s, account) = session();
    run(&mut s, account, vec![window("M1", vec![email("E1", "news", 1_000), email("E2", "news", 1_100)], true)], true);
    let (inbox, projects) = (folder_here(&s, account, "M1"), folder_here(&s, account, "M5"));
    let local = s.mailbox.local_account();
    let elsewhere = s.mailbox.folder_of_kind(local, FolderKind::Inbox).unwrap();
    let mime = b"From: Zoe Park <zoe@example.org>\r\nSubject: news\r\nMessage-ID: <E2@example.org>\r\n\r\nAll of it.\r\n".to_vec();
    apply_jmap_fetch(
        &mut s,
        GraphFetchResult { account, email: ME.into(), fetched: vec![GraphFetched { id: "E2".into(), mime }], ..Default::default() },
    )
    .unwrap();
    // (And a copy of the one not downloaded, as `mail.copy` makes it: no server id, and it never
    // fills in either.)
    s.mailbox.copy_message(here(&s, account, "E1").unwrap().id, inbox).unwrap();
    let rule = json!({"name": "Keep", "account": account, "conditions": [{"type": "subjectContains", "value": "news"}],
        "actions": [{"type": "copyTo", "value": projects}, {"type": "copyTo", "value": elsewhere}, {"type": "flag"}]});
    s.run("rules.add", &rule).unwrap();
    s.run("rules.run", &json!({"folder": inbox})).unwrap();
    let e1 = here(&s, account, "E1").unwrap();
    // (In the fork a copy into another account needs the whole message, so the whole rule waits
    // for it: nothing of the rule acts on the one not downloaded.)
    assert_eq!((e1.unfetched, e1.folder, e1.flag), (true, inbox, FlagStatus::None), "the rule waits for the download");
    let copies = |folder: Id| {
        s.mailbox.messages_in(folder).filter(|m| m.server.is_none()).map(|m| (m.unfetched, m.body.text.contains("All of it."))).collect::<Vec<_>>()
    };
    assert_eq!((copies(projects), copies(elsewhere)), (vec![(false, true)], vec![(false, true)]), "only the downloaded one is copied");
}

#[test]
fn the_identities_a_run_brings_are_the_accounts_from_list_and_a_signature_chosen_for_one_stays() {
    let (mut s, account) = session();
    assert!(jmap_mail_request(&s, account, false).unwrap().identities, "a run of every mailbox asks for them");
    assert!(!jmap_mail_request(&s, account, true).unwrap().identities, "a light run does not");
    let address = |email: &str, name: &str| SenderAddress { email: email.into(), display_name: name.into(), ..Default::default() };
    let listed = vec![address(ME, "Ada"), address("ada@work.example", "Ada at work"), address("*@example.org", ""), address("no address", "")];
    apply_jmap_mail(&mut s, JmapMailResult { identities: Some(listed.clone()), ..piece(account) }).unwrap();
    let senders = |s: &Session| s.mailbox.account(account).unwrap().sender_addresses().map(|x| x.email.clone()).collect::<Vec<_>>();
    // Its own address is the account's already; one for a whole domain and one that is none are no From.
    assert_eq!(senders(&s), ["ada@work.example"]);
    assert_eq!(s.mailbox.account(account).unwrap().from_address("ada@work.example"), Address::new("Ada at work", "ada@work.example"));

    // A signature chosen for one stays with it; one the server no longer lists goes.
    s.mailbox.account_mut(account).unwrap().sender_addresses[0].signature = "Work".into();
    let more = vec![address("ada@work.example", "Ada at work"), address("ada@home.example", "")];
    apply_jmap_mail(&mut s, JmapMailResult { identities: Some(more), ..piece(account) }).unwrap();
    assert_eq!(senders(&s), ["ada@work.example", "ada@home.example"]);
    assert_eq!(s.mailbox.account(account).unwrap().sender_addresses[0].signature, "Work");
    apply_jmap_mail(&mut s, JmapMailResult { identities: Some(vec![address("ada@home.example", "")]), ..piece(account) }).unwrap();
    assert_eq!(senders(&s), ["ada@home.example"]);

    // A piece without the list leaves it as it is; they are not typed in here.
    apply_jmap_mail(&mut s, JmapMailResult { whole: true, partial: false, ..piece(account) }).unwrap();
    assert_eq!(senders(&s), ["ada@home.example"]);
    let typed = s.run("account.setSenderAddresses", &json!({"id": account, "addresses": [{"email": "eve@example.net"}]}));
    assert!(typed.is_err());
}
