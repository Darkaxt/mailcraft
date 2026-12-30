// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Rules on this computer that read what a server's list of new mail doesn't give (the text,
//! headers such as Sensitivity, the size) have their say once the message is fetched whole (#566):
//! for a Microsoft account and an Exchange server account, and through a JMAP account's fetch
//! too, though its runs don't yet put new mail through the rules as it arrives.

use mailcraft_model::sync::{
    EwsFolderDeltas, EwsMailResult, EwsMessagePage, FolderListing, GraphFetchResult, GraphFetched, GraphFolder, GraphMailResult, GraphMessage,
    JmapMailResult, MessagePage, ServerMessage,
};
use mailcraft_model::{Address, FlagStatus, FolderKind, Id, Message, ServerFolder};
use serde_json::json;

use crate::Session;
use crate::cmd::{ews_mail, graph_mail, jmap_mail};

const ME: &str = "ada@example.org";

/// What a server's list gives of a new message: its headers and a preview, no text. (An Exchange
/// server's gives its size too; a Microsoft account's doesn't, which
/// `a_size_rule_on_microsoft_new_mail_listed_without_a_size_waits_for_the_download` takes.)
fn listed(id: &str, folder: &str, subject: &str) -> GraphMessage {
    GraphMessage {
        server: ServerMessage { id: id.into(), folder: folder.into(), size: 1_200, change_key: "CK1".into(), ..Default::default() },
        message_id: format!("{id}@example.org"),
        subject: subject.into(),
        from: Address::new("Zoe Park", "zoe@example.org"),
        to: vec![Address::new("Ada", ME)],
        sent: 1_000,
        received: 1_060,
        preview: format!("About {subject}"),
        ..Default::default()
    }
}

/// The whole message, as a fetch brings it.
fn whole(id: &str, subject: &str, headers: &str, text: &str) -> GraphFetched {
    let mime = format!(
        "From: Zoe Park <zoe@example.org>\r\nTo: Ada <{ME}>\r\nSubject: {subject}\r\nMessage-ID: <{id}@example.org>\r\n{headers}Content-Type: text/plain\r\n\r\n{text}\r\n"
    );
    GraphFetched { id: id.into(), mime: mime.into_bytes() }
}

/// Two rules of this computer: one with an exception that reads the text, one whose condition
/// reads the Sensitivity header.
fn rules(s: &mut Session) {
    let unless = json!({
        "name": "Zoe", "server": false,
        "conditions": [{"type": "fromContains", "value": "zoe"}],
        "exceptions": [{"type": "bodyContains", "value": "unsubscribe"}],
        "actions": [{"type": "flag"}],
    });
    s.run("rules.add", &unless).unwrap();
    let private =
        json!({"name": "Private", "server": false, "conditions": [{"type": "sensitivity", "value": "private"}], "actions": [{"type": "markRead"}]});
    s.run("rules.add", &private).unwrap();
}

fn here<'s>(s: &'s Session, account: Id, id: &str) -> &'s Message {
    s.mailbox.messages.values().map(|m| &**m).find(|m| m.account == account && m.server.as_ref().is_some_and(|server| server.id == id)).unwrap()
}

/// Whether rules wait for `m` to be here whole: upstream's rules that couldn't tell
/// ([`Message::rules_waiting`]), or the fork's wait, in which a rule that reads the text or copies
/// the mail into another account holds back every rule until the message is here whole
/// (`RuleProcessing::WaitingForContent`), and all of them run then as it is taken in.
fn waits(m: &Message) -> bool {
    m.rules_waiting.is_some() || m.rules_wait_for_content()
}

/// After the arrival: neither rule could tell, so neither acted; once the messages are here whole,
/// each has its say: the one whose text holds the exception's word is left alone, the private one
/// is marked read.
fn check(s: &mut Session, account: Id, fetch: impl Fn(&mut Session, Vec<GraphFetched>)) {
    for id in ["N1", "N2", "N3"] {
        let m = here(s, account, id);
        assert!(m.unfetched && m.flag == FlagStatus::None && !m.read, "{id}: {m:?}");
        assert!(waits(m), "{id}");
    }
    fetch(
        s,
        vec![
            whole("N1", "Plan", "", "The plan."),
            whole("N2", "Plan", "", "To unsubscribe, write back."),
            whole("N3", "Plan", "Sensitivity: Private\r\n", "Between us."),
        ],
    );
    let got = |s: &Session, id: &str| {
        let m = here(s, account, id);
        assert!(!m.unfetched && !waits(m), "{id}");
        (m.flag, m.read)
    };
    assert_eq!(got(s, "N1"), (FlagStatus::Flagged, false));
    assert_eq!(got(s, "N2"), (FlagStatus::None, false));
    assert_eq!(got(s, "N3"), (FlagStatus::Flagged, true));
}

#[test]
fn a_microsoft_accounts_new_mail_has_the_rules_that_read_its_text_once_it_is_fetched() {
    let mut s = Session::empty();
    let account = s.run("account.add", &json!({"email": ME, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    // Its first round has ended: what comes now arrives.
    s.mailbox.folder_mut(inbox).unwrap().server = Some(ServerFolder { id: "F-in".into(), caught_up: true, ..Default::default() });
    rules(&mut s);
    let page = MessagePage {
        folder: "F-in".into(),
        messages: ["N1", "N2", "N3"].iter().map(|id| listed(id, "F-in", "Plan")).collect(),
        ..Default::default()
    };
    graph_mail::apply_graph_mail(&mut s, GraphMailResult { account, email: ME.into(), pages: vec![page], partial: true, ..Default::default() })
        .unwrap();
    check(&mut s, account, |s, fetched| {
        graph_mail::apply_graph_fetch(s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
    });
}

#[test]
fn a_jmap_fetch_gives_the_rules_waiting_on_a_listed_message_their_say() {
    let mut s = Session::empty();
    let jmap = json!({"email": ME, "kind": "jmap", "jmap": {"session": "https://jmap.example.org/jmap/session", "bearer": true}});
    let account = s.run("account.add", &jmap).unwrap()["id"].as_u64().unwrap();
    rules(&mut s);
    let folders = vec![GraphFolder { id: "M1".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }];
    let piece = || JmapMailResult { account, email: ME.into(), partial: true, ..Default::default() };
    let run = |s: &mut Session, messages: Vec<GraphMessage>, afresh: bool| {
        let listing = Some(FolderListing { folders: folders.clone(), complete: true });
        jmap_mail::apply_jmap_mail(s, JmapMailResult { listing, ..piece() }).unwrap();
        let window = MessagePage { folder: "M1".into(), messages, afresh, ..Default::default() };
        jmap_mail::apply_jmap_mail(s, JmapMailResult { pages: vec![window], ..piece() }).unwrap();
        jmap_mail::apply_jmap_mail(s, JmapMailResult { whole: true, partial: false, ..piece() }).unwrap();
    };
    run(&mut s, vec![], true);
    run(&mut s, ["N1", "N2", "N3"].iter().map(|id| listed(id, "M1", "Plan")).collect(), false);
    // A JMAP account's runs don't put what they bring through the rules yet (nor did they before);
    // the rules run here on what was listed, as they do on a Microsoft account's new mail, and a
    // JMAP fetch then gives those that couldn't tell their say.
    let clock = s.rule_clock();
    for id in ["N1", "N2", "N3"] {
        let m = here(&s, account, id).id;
        s.mailbox.apply_rules(m, &clock);
    }
    check(&mut s, account, |s, fetched| {
        jmap_mail::apply_jmap_fetch(s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
    });
}

#[test]
fn an_exchange_server_accounts_new_mail_has_the_rules_that_read_its_text_once_it_is_fetched() {
    let mut s = Session::empty();
    let url = "https://exchange.example.org/EWS/Exchange.asmx";
    let account = s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": url}})).unwrap()["id"].as_u64().unwrap();
    rules(&mut s);
    let piece = || EwsMailResult { account, email: ME.into(), url: url.into(), partial: true, ..Default::default() };
    let inbox = vec![GraphFolder { id: "F1".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }];
    let deltas = EwsFolderDeltas { changed: inbox, afresh: true, ..Default::default() };
    ews_mail::apply_ews_mail(&mut s, EwsMailResult { folders: Some(deltas), hierarchy: "HIER-1".into(), ..piece() }).unwrap();
    // The first read of the Inbox, and the run's end: mail from now on arrives.
    let first = EwsMessagePage { folder: "F1".into(), afresh: true, last: true, state: "S-1".into(), ..Default::default() };
    ews_mail::apply_ews_mail(&mut s, EwsMailResult { pages: vec![first], ..piece() }).unwrap();
    ews_mail::apply_ews_mail(&mut s, EwsMailResult { whole: true, partial: false, ..piece() }).unwrap();
    let delta = EwsMessagePage {
        folder: "F1".into(),
        messages: ["N1", "N2", "N3"].iter().map(|id| listed(id, "F1", "Plan")).collect(),
        last: true,
        from: "S-1".into(),
        state: "S-2".into(),
        ..Default::default()
    };
    ews_mail::apply_ews_mail(&mut s, EwsMailResult { pages: vec![delta], ..piece() }).unwrap();
    check(&mut s, account, |s, fetched| {
        ews_mail::apply_ews_fetch(s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
    });
}

/// New mail older than the account's mail to keep offline (moved back into the Inbox from an
/// archive on another device, say): the background doesn't fetch it, so a rule that reads the
/// text acts on it once the owner opens it, while it is open (#966 gave Exchange server accounts
/// the window a Microsoft account has).
#[test]
fn an_exchange_rule_reading_text_waits_on_new_mail_older_than_mail_to_keep_offline_until_it_is_opened() {
    // 2026-10-15.
    const NOW: i64 = 1_792_000_000;
    const DAY: i64 = 86_400;
    let mut s = Session::at(mailcraft_model::Mailbox::with_local_account("", ""), NOW, 0);
    let url = "https://exchange.example.org/EWS/Exchange.asmx";
    let account = s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": url}})).unwrap()["id"].as_u64().unwrap();
    let rule =
        json!({"name": "Invoices", "server": false, "conditions": [{"type": "bodyContains", "value": "invoice"}], "actions": [{"type": "markRead"}]});
    s.run("rules.add", &rule).unwrap();
    let piece = || EwsMailResult { account, email: ME.into(), url: url.into(), partial: true, ..Default::default() };
    let inbox = vec![GraphFolder { id: "F1".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }];
    let deltas = EwsFolderDeltas { changed: inbox, afresh: true, ..Default::default() };
    ews_mail::apply_ews_mail(&mut s, EwsMailResult { folders: Some(deltas), hierarchy: "HIER-1".into(), ..piece() }).unwrap();
    let first = EwsMessagePage { folder: "F1".into(), afresh: true, last: true, state: "S-1".into(), ..Default::default() };
    ews_mail::apply_ews_mail(&mut s, EwsMailResult { pages: vec![first], ..piece() }).unwrap();
    ews_mail::apply_ews_mail(&mut s, EwsMailResult { whole: true, partial: false, ..piece() }).unwrap();
    let at = |id: &str, received: i64| GraphMessage { sent: received - 60, received, ..listed(id, "F1", "Plan") };
    let delta = EwsMessagePage {
        folder: "F1".into(),
        messages: vec![at("NEW", NOW - DAY), at("OLD", NOW - 400 * DAY)],
        last: true,
        from: "S-1".into(),
        state: "S-2".into(),
        ..Default::default()
    };
    ews_mail::apply_ews_mail(&mut s, EwsMailResult { pages: vec![delta], ..piece() }).unwrap();
    assert!(waits(here(&s, account, "NEW")) && waits(here(&s, account, "OLD")));
    // (In the fork the text a rule waits for is fetched in the background even outside the mail
    // to keep offline, newest first: the old one is fetched too, and opening it fetches it all
    // the same.)
    assert_eq!(ews_mail::ews_fetch_request(&s, account, None, 100).unwrap().ids, ["NEW", "OLD"], "fetched for the rule that waits");
    let old = here(&s, account, "OLD").id;
    assert_eq!(ews_mail::ews_fetch_request(&s, account, Some(old), 1).unwrap().ids, ["OLD"], "opened, it is");
    let fetched = vec![whole("OLD", "Plan", "", "The invoice.")];
    ews_mail::apply_ews_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
    let m = here(&s, account, "OLD");
    assert!(m.read && !waits(m));
}

#[test]
fn a_fetch_names_the_messages_a_waiting_rule_shows_a_desktop_alert_for() {
    let mut s = Session::empty();
    let account = s.run("account.add", &json!({"email": ME, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    s.mailbox.folder_mut(inbox).unwrap().server = Some(ServerFolder { id: "F-in".into(), caught_up: true, ..Default::default() });
    // An alert and nothing else, for mail whose text says "invoice"; and one for the subject,
    // which tells as the mail arrives.
    let text =
        json!({"name": "Invoices", "server": false, "conditions": [{"type": "bodyContains", "value": "invoice"}], "actions": [], "alert": true});
    s.run("rules.add", &text).unwrap();
    let subject =
        json!({"name": "Urgent", "server": false, "conditions": [{"type": "subjectContains", "value": "urgent"}], "actions": [], "alert": true});
    s.run("rules.add", &subject).unwrap();
    let messages = vec![listed("N1", "F-in", "Plan"), listed("N2", "F-in", "Plan"), listed("N3", "F-in", "Urgent")];
    let page = MessagePage { folder: "F-in".into(), messages, ..Default::default() };
    graph_mail::apply_graph_mail(&mut s, GraphMailResult { account, email: ME.into(), pages: vec![page], partial: true, ..Default::default() })
        .unwrap();
    assert!(!here(&s, account, "N1").rule_alert);
    // (In the fork the rule that reads the text holds back every rule until the message is here
    // whole, the one for the subject too: nothing is told of as it arrives, and the fetch names
    // each message a rule then shows its alert for.)
    assert!(!here(&s, account, "N3").rule_alert && waits(here(&s, account, "N3")), "waits with the rest");
    let fetched = vec![
        whole("N1", "Plan", "", "The invoice for May."),
        whole("N2", "Plan", "", "Nothing to pay."),
        whole("N3", "Urgent", "", "The invoice, urgently."),
    ];
    let said = graph_mail::apply_graph_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
    assert_eq!(said["alerts"], json!([here(&s, account, "N1").id, here(&s, account, "N3").id]));
    assert!(here(&s, account, "N1").rule_alert && !here(&s, account, "N2").rule_alert);
    // Fetched again, nothing more.
    let again = vec![whole("N1", "Plan", "", "The invoice for May.")];
    let said = graph_mail::apply_graph_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched: again, ..Default::default() }).unwrap();
    assert_eq!(said["alerts"], json!([]));
}

/// A Microsoft account with Inbox and a folder `name` on its server; their ids here.
fn microsoft_with(s: &mut Session, name: &str) -> (Id, Id, Id) {
    let account = s.run("account.add", &json!({"email": ME, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    s.mailbox.folder_mut(inbox).unwrap().server = Some(ServerFolder { id: "F-in".into(), caught_up: true, ..Default::default() });
    let kept = s.mailbox.add_folder(account, None, name).unwrap();
    s.mailbox.folder_mut(kept).unwrap().server = Some(ServerFolder { id: "F-kept".into(), name: name.into(), ..Default::default() });
    (account, inbox, kept)
}

/// Whether a message `subject` of `account` lies in its Deleted Items, where a rule's Delete puts it.
fn binned(s: &Session, account: Id, subject: &str) -> bool {
    let deleted = s.mailbox.folder_of_kind(account, FolderKind::Deleted).unwrap();
    s.mailbox.messages.values().any(|m| m.subject == subject && m.folder == deleted)
}

fn arrives(s: &mut Session, account: Id, subject: &str) {
    let page = MessagePage { folder: "F-in".into(), messages: vec![listed("N1", "F-in", subject)], ..Default::default() };
    graph_mail::apply_graph_mail(s, GraphMailResult { account, email: ME.into(), pages: vec![page], partial: true, ..Default::default() }).unwrap();
}

/// An IMAP account beside the one under test, read once: its Inbox, which a rule of the other
/// account copies Zoe's mail into, and the account.
fn imap_inbox(s: &mut Session) -> (Id, Id) {
    use mailcraft_model::sync::{FolderDelta, SyncResult};
    let servers = json!({"email": "blake@other.example", "incoming": {"host": "imap.other.example"}, "outgoing": {"host": "smtp.other.example"}});
    let b = s.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    let delta = FolderDelta { remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 9, ..Default::default() };
    crate::cmd::account::apply_sync(s, SyncResult { account: b, folders: vec![delta], ..Default::default() }).unwrap();
    (s.mailbox.folder_of_kind(b, FolderKind::Inbox).unwrap(), b)
}

/// A rule of `account`'s, on this computer, that copies Zoe's mail into `to`.
fn copy_out(s: &mut Session, account: Id, to: Id) {
    let rule = json!({"name": "Zoe to Blake", "account": account, "server": false,
        "conditions": [{"type": "fromContains", "value": "zoe"}], "actions": [{"type": "copyTo", "value": to}]});
    s.run("rules.add", &rule).unwrap();
}

/// The copies in `to`, and those waiting to be made on the server of `b`.
fn copies(s: &Session, to: Id, b: Id) -> (usize, usize) {
    let made = s.mailbox.messages.values().filter(|m| m.folder == to).count();
    let placed = s.mailbox.queued.iter().filter(|q| matches!(q, mailcraft_model::Queued::PlaceMessage { account, .. } if *account == b)).count();
    (made, placed)
}

/// New mail is listed before it is fetched, and a copy in another mailbox is made of the whole
/// message: a rule on this computer that copies it into another account's folder waits for the
/// download and copies it then, as Outlook's rule copies new mail into another account while it
/// is open (#566). For a Microsoft account, an Exchange server account and a JMAP account's fetch.
fn copies_once_fetched(s: &mut Session, account: Id, to: Id, b: Id, fetch: impl Fn(&mut Session, Vec<GraphFetched>)) {
    assert_eq!(copies(s, to, b), (0, 0), "nothing is copied of mail not here yet");
    assert!(waits(here(s, account, "N1")));
    fetch(s, vec![whole("N1", "Plan", "", "The plan.")]);
    assert!(!here(s, account, "N1").unfetched && !waits(here(s, account, "N1")));
    assert_eq!(copies(s, to, b), (1, 1), "copied once it is here whole");
    // The original stays where it came.
    assert_eq!(s.mailbox.folder(here(s, account, "N1").folder).map(|f| f.kind), Some(FolderKind::Inbox));
}

#[test]
fn a_microsoft_rule_copying_new_mail_into_another_account_copies_it_once_it_is_fetched() {
    let mut s = Session::empty();
    let account = s.run("account.add", &json!({"email": ME, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    s.mailbox.folder_mut(inbox).unwrap().server = Some(ServerFolder { id: "F-in".into(), caught_up: true, ..Default::default() });
    let (to, b) = imap_inbox(&mut s);
    copy_out(&mut s, account, to);
    arrives(&mut s, account, "Plan");
    copies_once_fetched(&mut s, account, to, b, |s, fetched| {
        graph_mail::apply_graph_fetch(s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
    });
}

#[test]
fn an_exchange_rule_copying_new_mail_into_another_account_copies_it_once_it_is_fetched() {
    let mut s = Session::empty();
    let url = "https://exchange.example.org/EWS/Exchange.asmx";
    let account = s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": url}})).unwrap()["id"].as_u64().unwrap();
    let (to, b) = imap_inbox(&mut s);
    copy_out(&mut s, account, to);
    let piece = || EwsMailResult { account, email: ME.into(), url: url.into(), partial: true, ..Default::default() };
    let inbox = vec![GraphFolder { id: "F1".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }];
    let deltas = EwsFolderDeltas { changed: inbox, afresh: true, ..Default::default() };
    ews_mail::apply_ews_mail(&mut s, EwsMailResult { folders: Some(deltas), hierarchy: "HIER-1".into(), ..piece() }).unwrap();
    let first = EwsMessagePage { folder: "F1".into(), afresh: true, last: true, state: "S-1".into(), ..Default::default() };
    ews_mail::apply_ews_mail(&mut s, EwsMailResult { pages: vec![first], ..piece() }).unwrap();
    ews_mail::apply_ews_mail(&mut s, EwsMailResult { whole: true, partial: false, ..piece() }).unwrap();
    let delta = EwsMessagePage {
        folder: "F1".into(),
        messages: vec![listed("N1", "F1", "Plan")],
        last: true,
        from: "S-1".into(),
        state: "S-2".into(),
        ..Default::default()
    };
    ews_mail::apply_ews_mail(&mut s, EwsMailResult { pages: vec![delta], ..piece() }).unwrap();
    copies_once_fetched(&mut s, account, to, b, |s, fetched| {
        ews_mail::apply_ews_fetch(s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
    });
}

/// The download never comes: the server says it has no such message, then lists it as gone (it
/// was deleted on a phone, say). Nothing was copied meanwhile, nothing waits in the queue for it:
/// the message goes as the server says, and that is all.
#[test]
fn a_copy_into_another_account_that_waits_for_a_download_that_never_comes_leaves_nothing_waiting() {
    use mailcraft_model::Queued;
    let mut s = Session::empty();
    let account = s.run("account.add", &json!({"email": ME, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    s.mailbox.folder_mut(inbox).unwrap().server = Some(ServerFolder { id: "F-in".into(), caught_up: true, ..Default::default() });
    let (to, b) = imap_inbox(&mut s);
    copy_out(&mut s, account, to);
    arrives(&mut s, account, "Plan");
    let id = here(&s, account, "N1").id;
    let about = |s: &Session| {
        s.mailbox.queued.iter().any(|q| match q {
            Queued::PlaceMessage { message, .. } => *message == id,
            Queued::DeleteMessage { account: a, .. } => *a == account,
            _ => false,
        })
    };
    // The copy waits: nothing goes before the download. (In the fork every rule waits for the
    // whole message with it.)
    assert!(here(&s, account, "N1").rules_wait_for_content());
    assert!(!about(&s) && super::graph_up::message_changes(&s, account, 100).0.is_empty());
    assert_eq!(copies(&s, to, b), (0, 0));
    // The fetch says the server has no such message.
    let missing = GraphFetchResult { account, email: ME.into(), missing: vec!["N1".into()], ..Default::default() };
    graph_mail::apply_graph_fetch(&mut s, missing).unwrap();
    assert!(!about(&s) && super::graph_up::message_changes(&s, account, 100).0.is_empty());
    // Then its listing drops it.
    let page = MessagePage { folder: "F-in".into(), removed: vec!["N1".into()], link: "L2".into(), caught_up: true, ..Default::default() };
    graph_mail::apply_graph_mail(&mut s, GraphMailResult { account, email: ME.into(), pages: vec![page], whole: true, ..Default::default() })
        .unwrap();
    assert!(s.mailbox.message(id).is_none());
    assert!(!about(&s) && super::graph_up::message_changes(&s, account, 100).0.is_empty());
    assert_eq!(copies(&s, to, b), (0, 0));
    assert!(s.mailbox.messages.values().all(|m| m.rules_waiting.is_none()));
}

/// An agent's edit of mail waiting for its rules: the last rule copies "Plan" into another
/// account's folder. The rule "Keep", which stops the others,
/// would have kept the message off the other server; the agent's unasked Clear All Categories
/// makes it not apply once the text is here. With the marks changed meanwhile, the rules that
/// waited copy and move nothing onto another account's server, with or without the agent's edit
/// (an agent's own copy there asks `send`).
#[test]
fn an_agents_edit_of_mail_waiting_for_its_rules_doesnt_let_a_later_rule_copy_it_onto_another_server() {
    use crate::agent::{Verdict, check};
    let mut outcome = Vec::new();
    for agent in [false, true] {
        let mut s = Session::empty();
        let (account, _, _) = microsoft_with(&mut s, "Kept");
        let (to, b) = imap_inbox(&mut s);
        let boss = json!({"name": "Boss", "account": account, "server": false, "conditions": [{"type": "fromContains", "value": "zoe"}],
            "actions": [{"type": "categorize", "value": "Boss"}]});
        s.run("rules.add", &boss).unwrap();
        let keep = json!({"name": "Keep", "account": account, "server": false, "stop": true,
            "conditions": [{"type": "category", "value": "Boss"}, {"type": "bodyContains", "value": "keep"}], "actions": [{"type": "flag"}]});
        s.run("rules.add", &keep).unwrap();
        let plans = json!({"name": "Plans to Blake", "account": account, "server": false,
            "conditions": [{"type": "subjectContains", "value": "Plan"}], "actions": [{"type": "copyTo", "value": to}]});
        s.run("rules.add", &plans).unwrap();
        arrives(&mut s, account, "Plan");
        let m = here(&s, account, "N1").id;
        // (In the fork the rule that reads the text holds back every rule, "Boss" too, until the
        // message is here whole; they all run then on the message as it is, so an edit meanwhile
        // can't make a later rule act past one that acted on what it was.)
        assert!(s.mailbox.message(m).is_some_and(|x| x.rules_wait_for_content() && !x.has_category("Boss")));
        if agent {
            let params = json!({"ids": [m]});
            assert_eq!(check(&s, "mail.clearCategories", &params, &[]), Verdict::Run, "asked about nothing");
            s.agent = Some(Vec::new());
            s.run("mail.clearCategories", &params).unwrap();
            s.agent = None;
        }
        let fetched = vec![whole("N1", "Plan", "", "Please keep this.")];
        graph_mail::apply_graph_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
        outcome.push(format!("agent {agent}: copies here and on their way to the other server {:?}", copies(&s, to, b)));
    }
    assert_eq!(
        outcome,
        [
            "agent false: copies here and on their way to the other server (0, 0)",
            "agent true: copies here and on their way to the other server (0, 0)"
        ],
        "an agent's unasked Clear All Categories made a rule copy the message onto another account's server"
    );
}

/// Rules that wait for time to read the text, none of which has run, run as they would have
/// when the message is fetched: one that copies it into another account copies it, though its
/// flag changed meanwhile (no rule read the flag before).
#[test]
#[ignore = "fork: a listed message whose rules need it whole is reported and its rules run when it is fetched (rule_requiring_content), it is not kept waiting"]
fn a_fetch_runs_rules_that_waited_for_time_as_they_would_have_run() {
    let mut s = Session::empty();
    let (account, _, _) = microsoft_with(&mut s, "Kept");
    let (to, b) = imap_inbox(&mut s);
    let out = json!({"name": "Plans to Blake", "account": account, "server": false,
        "conditions": [{"type": "subjectContains", "value": "Plan"}], "actions": [{"type": "copyTo", "value": to}]});
    s.run("rules.add", &out).unwrap();
    arrives(&mut s, account, "Plan");
    let m = here(&s, account, "N1").id;
    let message = std::sync::Arc::make_mut(s.mailbox.messages.get_mut(&m).unwrap());
    let waiting = message.rules_waiting.as_mut().unwrap();
    (waiting.deferred, waiting.rules) = (true, vec![mailcraft_model::RuleWaiting { rule: s.mailbox.rules[0].id, delete_only: false }]);
    s.run("mail.flag", &json!({"id": m})).unwrap();
    let fetched = vec![whole("N1", "Plan", "", "The plan.")];
    graph_mail::apply_graph_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
    assert_eq!(copies(&s, to, b), (1, 1), "copied into the other account");
    assert!(s.mailbox.messages.values().all(|m| m.rules_waiting.is_none()));
}

/// The owner's first rule keeps Private mail where it is ("sensitivity is private: flag it, stop
/// processing more rules"); the second files Zoe's mail into an IMAP account's Inbox. New mail
/// on a Microsoft account is listed before it is fetched, so the first rule can't tell yet: a
/// move into the other account waits for the download and for that rule's say, as a copy does,
/// and doesn't go onto the other server on a guess (#566).
#[test]
fn a_move_onto_another_server_waits_for_an_earlier_stop_rule_that_cant_tell_yet() {
    for action in ["copyTo", "moveTo"] {
        let mut s = Session::empty();
        let (account, _, _) = microsoft_with(&mut s, "Kept");
        let (to, b) = imap_inbox(&mut s);
        let private = json!({"name": "Private stays", "account": account, "server": false, "stop": true,
            "conditions": [{"type": "sensitivity", "value": "private"}], "actions": [{"type": "flag"}]});
        s.run("rules.add", &private).unwrap();
        let zoe = json!({"name": "Zoe to Blake", "account": account, "server": false,
            "conditions": [{"type": "fromContains", "value": "zoe"}], "actions": [{"type": action, "value": to}]});
        s.run("rules.add", &zoe).unwrap();
        arrives(&mut s, account, "Plan");
        let here = s.mailbox.messages.values().find(|m| m.subject == "Plan" && m.folder != to).map(|m| m.account == account);
        // (In the fork the copy holds back every rule until the message is here whole; the move waits
        // behind the rule that can't tell, as upstream's does.)
        let waiting = s.mailbox.messages.values().any(|m| m.subject == "Plan" && waits(m));
        assert_eq!((here, waiting, copies(&s, to, b)), (Some(true), true, (0, 0)), "{action}: gone onto the other server on a guess");
    }
}

/// An agent asks to Run Rules Now over the Inbox while a message there has only its preview: "To
/// Blake" (move it into another account's Inbox, except if the text says "keep") can't tell, so it
/// leaves the message alone. While the question is up the message is downloaded (the agent opened
/// it, say): the text doesn't say "keep". Every condition and exception holds of it as before; only
/// whether the exception can be told changed. The yes runs nothing (#566).
///
/// (In the fork a rule that only moves mail, onto another server too, is run without asking: there
/// is no yes for the download to ride. Run after the download, "To Blake" takes it.)
#[test]
fn a_download_while_run_rules_now_is_asked_doesnt_ride_the_yes() {
    use crate::agent::{Verdict, check};
    let mut s = Session::empty();
    let account = s.run("account.add", &json!({"email": ME, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    s.mailbox.folder_mut(inbox).unwrap().server = Some(ServerFolder { id: "F-in".into(), caught_up: true, ..Default::default() });
    let page = MessagePage { folder: "F-in".into(), messages: vec![listed("N1", "F-in", "Plan")], ..Default::default() };
    graph_mail::apply_graph_mail(&mut s, GraphMailResult { account, email: ME.into(), pages: vec![page], partial: true, ..Default::default() })
        .unwrap();
    let (to, _) = imap_inbox(&mut s);
    let away = json!({"name": "To Blake", "account": account, "server": false, "conditions": [{"type": "subjectContains", "value": "Plan"}],
        "exceptions": [{"type": "bodyContains", "value": "keep"}], "actions": [{"type": "moveTo", "value": to}]});
    s.run("rules.add", &away).unwrap();
    let m = here(&s, account, "N1").id;
    assert!(s.mailbox.message(m).unwrap().unfetched);
    let params = json!({"folder": inbox});
    assert_eq!(check(&s, "rules.run", &params, &[]), Verdict::Run, "a rule that deletes no mail isn't asked about");
    let fetched = vec![whole("N1", "Plan", "", "The plan.")];
    graph_mail::apply_graph_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
    assert!(s.mailbox.message(m).is_some_and(|m| !m.unfetched), "downloaded, and still here");
    s.run("rules.run", &params).unwrap();
    assert!(s.mailbox.messages.values().any(|m| m.subject == "Plan" && m.folder == to), "Run Rules Now now moves it onto Blake's server");
}

/// The first rule files Zoe's new mail into "Kept"; the next copies it into an IMAP account (or,
/// behind a rule that stops and can't tell yet, moves it there) and waits for the download. The
/// owner deletes "Kept" meanwhile, and the message goes into Deleted Items with it, the folder
/// keeping its id: once downloaded, it goes onto no other server.
#[test]
fn mail_in_a_folder_deleted_before_the_download_isnt_put_onto_another_server_by_a_rule_that_waited() {
    let mut outcome = Vec::new();
    for action in ["copyTo", "moveTo"] {
        let mut s = Session::empty();
        let (account, _, kept) = microsoft_with(&mut s, "Kept");
        let (to, b) = imap_inbox(&mut s);
        let file = json!({"name": "Zoe to Kept", "account": account, "server": false,
            "conditions": [{"type": "fromContains", "value": "zoe"}], "actions": [{"type": "moveTo", "value": kept}]});
        s.run("rules.add", &file).unwrap();
        if action == "moveTo" {
            let private = json!({"name": "Private stays", "account": account, "server": false, "stop": true,
                "conditions": [{"type": "sensitivity", "value": "private"}], "actions": [{"type": "flag"}]});
            s.run("rules.add", &private).unwrap();
        }
        let out = json!({"name": "Zoe to Blake", "account": account, "server": false,
            "conditions": [{"type": "fromContains", "value": "zoe"}], "actions": [{"type": action, "value": to}]});
        // (In the fork a second rule moving the same mail somewhere else is refused as a filing
        // conflict, so the move never waits behind "Kept" to begin with.)
        if action == "moveTo" {
            let refused = s.run("rules.add", &out).unwrap_err().to_string();
            assert!(refused.contains("filing conflict"), "{refused}");
            outcome.push("moveTo: refused as a filing conflict".to_string());
            continue;
        }
        s.run("rules.add", &out).unwrap();
        arrives(&mut s, account, "Plan");
        let m = here(&s, account, "N1").id;
        // (In the fork the copy into another account holds back every rule until the message is
        // here whole, the filing into Kept too: it waits in the Inbox, isn't deleted with Kept, and
        // the copy is made once it is here. The move behind the rule that can't tell files it and
        // waits, as upstream's does.)
        let waiting = s.mailbox.message(m).map(|m| (m.folder == kept, waits(m)));
        assert_eq!(waiting, Some((action == "moveTo", true)), "{action}: filed into Kept or not, a rule waiting");
        // The owner deletes the folder, and the message with it, before it is downloaded.
        assert_eq!(s.run("folder.delete", &json!({"id": kept})).unwrap()["permanently"], false);
        let deleted = s.mailbox.folder_of_kind(account, FolderKind::Deleted).unwrap();
        assert_eq!(s.mailbox.folder(kept).and_then(|f| f.parent), Some(deleted));
        let fetched = vec![whole("N1", "Plan", "", "The plan.")];
        graph_mail::apply_graph_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
        let in_b = s.mailbox.messages.values().filter(|m| m.subject == "Plan" && m.account == b).count();
        outcome.push(format!("{action}: in the other account {in_b}, (made, placed) {:?}", copies(&s, to, b)));
    }
    assert_eq!(
        outcome,
        ["copyTo: in the other account 1, (made, placed) (1, 1)", "moveTo: refused as a filing conflict"],
        "mail the owner deleted with its folder went onto another account's server"
    );
}

/// One rule copies Zoe's new mail into an IMAP account (it waits for the download), another
/// deletes it (it acts as the mail arrives: Deleted Items). The copy is made once the message is
/// downloaded, in either order: a rule put it in Deleted Items, the owner deleted no folder.
#[test]
fn a_copy_that_waited_is_made_when_another_rule_put_the_mail_in_deleted_items() {
    let mut outcome = Vec::new();
    for copy_first in [true, false] {
        let mut s = Session::empty();
        let account = s.run("account.add", &json!({"email": ME, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
        let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
        s.mailbox.folder_mut(inbox).unwrap().server = Some(ServerFolder { id: "F-in".into(), caught_up: true, ..Default::default() });
        let (to, b) = imap_inbox(&mut s);
        let bin = json!({"name": "Zoe binned", "account": account, "server": false,
            "conditions": [{"type": "fromContains", "value": "zoe"}], "actions": [{"type": "delete"}]});
        if copy_first {
            copy_out(&mut s, account, to);
            s.run("rules.add", &bin).unwrap();
        } else {
            s.run("rules.add", &bin).unwrap();
            copy_out(&mut s, account, to);
        }
        arrives(&mut s, account, "Plan");
        let m = here(&s, account, "N1");
        // (In the fork the copy holds back the delete too until the message is here whole; both
        // act then.)
        assert!(!binned(&s, account, "Plan") && m.rules_wait_for_content(), "the copy and the delete waiting");
        let fetched = vec![whole("N1", "Plan", "", "The plan.")];
        graph_mail::apply_graph_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
        outcome.push(format!("copy first {copy_first}: (made, placed) {:?}", copies(&s, to, b)));
    }
    assert_eq!(outcome, ["copy first true: (made, placed) (1, 1)", "copy first false: (made, placed) (1, 1)"]);
}

/// A draft to Ben is here whole on an Exchange 2010 account. It is changed on a phone, or sent
/// from it, and the server doesn't give the recipients of what it is now (its GetItem failed): it
/// is listed `cut`, with no To. A rule deletes mail when my address isn't in To: Run Rules Now
/// leaves it alone until it is downloaded, and doesn't take the recipients it had before as known.
/// (Exchange gives a draft sent from a phone a new id: the half that sends it is how a Microsoft
/// 365 or JMAP account lists one, through the same code.)
#[test]
fn a_downloaded_draft_relisted_without_its_recipients_isnt_deleted_by_a_rule_about_them() {
    for sent in [false, true] {
        let mut s = Session::empty();
        let url = "https://exchange.example.org/EWS/Exchange.asmx";
        let account = s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": url}})).unwrap()["id"].as_u64().unwrap();
        let rule = json!({"name": "Not me", "account": account, "conditions": [{"type": "notToMe"}], "actions": [{"type": "delete"}]});
        s.run("rules.add", &rule).unwrap();
        let piece = || EwsMailResult { account, email: ME.into(), url: url.into(), partial: true, ..Default::default() };
        let folder = |id: &str, name: &str, kind| GraphFolder { id: id.into(), name: name.into(), kind, ..Default::default() };
        let folders = vec![
            folder("F1", "Inbox", FolderKind::Inbox),
            folder("F2", "Drafts", FolderKind::Drafts),
            folder("F3", "Sent Items", FolderKind::Sent),
            folder("F4", "Deleted Items", FolderKind::Deleted),
        ];
        let deltas = EwsFolderDeltas { changed: folders, afresh: true, ..Default::default() };
        ews_mail::apply_ews_mail(&mut s, EwsMailResult { folders: Some(deltas), hierarchy: "HIER-1".into(), ..piece() }).unwrap();
        let draft = GraphMessage { to: vec![Address::new("Ben", "ben@example.org")], draft: Some(true), ..listed("D1", "F2", "Plan") };
        let first = |folder: &str, messages: Vec<GraphMessage>| EwsMessagePage {
            folder: folder.into(),
            messages,
            afresh: true,
            last: true,
            state: "S-1".into(),
            ..Default::default()
        };
        let pages = vec![first("F1", Vec::new()), first("F2", vec![draft]), first("F3", Vec::new()), first("F4", Vec::new())];
        ews_mail::apply_ews_mail(&mut s, EwsMailResult { pages, ..piece() }).unwrap();
        ews_mail::apply_ews_mail(&mut s, EwsMailResult { whole: true, partial: false, ..piece() }).unwrap();
        let to_ben = GraphFetched {
            id: "D1".into(),
            mime: "From: Ada <ada@example.org>\r\nTo: Ben <ben@example.org>\r\nSubject: Plan\r\nMessage-ID: <D1@example.org>\r\n\r\nHi Ben.\r\n"
                .as_bytes()
                .to_vec(),
        };
        ews_mail::apply_ews_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched: vec![to_ben], ..Default::default() }).unwrap();
        assert!(!here(&s, account, "D1").unfetched && !here(&s, account, "D1").headers_cut);
        // What it is now, as the server lists it without its recipients.
        let (into, change_key) = if sent { ("F3", "CK1") } else { ("F2", "CK2") };
        let mut now = GraphMessage { to: Vec::new(), cut: true, draft: Some(!sent), ..listed("D1", into, "Plan") };
        now.server.change_key = change_key.into();
        let delta =
            EwsMessagePage { folder: into.into(), messages: vec![now], last: true, from: "S-1".into(), state: "S-2".into(), ..Default::default() };
        ews_mail::apply_ews_mail(&mut s, EwsMailResult { pages: vec![delta], ..piece() }).unwrap();
        let m = here(&s, account, "D1");
        assert_eq!((m.unfetched, m.draft, m.to.len(), m.headers_cut), (true, !sent, 0, true), "sent {sent}: its recipients aren't said cut");
        let (id, in_folder) = (m.id, m.folder);
        // (In the fork Run Rules Now runs on received mail only: it refuses drafts and sent mail.)
        assert!(s.run("rules.run", &json!({"folder": in_folder})).is_err());
        let binned = s.mailbox.message(id).and_then(|m| s.mailbox.folder(m.folder)).is_some_and(|f| f.kind == FolderKind::Deleted);
        assert!(!binned, "sent {sent}: deleted on recipients the listing didn't give");
    }
}

/// A draft with a file is here whole on an Exchange 2010 account; on a phone
/// the file is taken out and the draft changed or sent. The server lists what it is now, with no
/// attachment. A rule deletes mail with an attachment: Run Rules Now doesn't go by the file the old
/// download had, but waits for the download.
#[test]
fn a_downloaded_draft_relisted_without_its_file_isnt_deleted_by_a_rule_about_files() {
    for sent in [true, false] {
        let mut s = Session::empty();
        let url = "https://exchange.example.org/EWS/Exchange.asmx";
        let account = s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": url}})).unwrap()["id"].as_u64().unwrap();
        let rule = json!({"name": "Files", "account": account, "conditions": [{"type": "hasAttachment"}], "actions": [{"type": "delete"}]});
        s.run("rules.add", &rule).unwrap();
        let piece = || EwsMailResult { account, email: ME.into(), url: url.into(), partial: true, ..Default::default() };
        let folder = |id: &str, name: &str, kind| GraphFolder { id: id.into(), name: name.into(), kind, ..Default::default() };
        let folders = vec![
            folder("F1", "Inbox", FolderKind::Inbox),
            folder("F2", "Drafts", FolderKind::Drafts),
            folder("F3", "Sent Items", FolderKind::Sent),
            folder("F4", "Deleted Items", FolderKind::Deleted),
        ];
        let deltas = EwsFolderDeltas { changed: folders, afresh: true, ..Default::default() };
        ews_mail::apply_ews_mail(&mut s, EwsMailResult { folders: Some(deltas), hierarchy: "HIER-1".into(), ..piece() }).unwrap();
        let draft = GraphMessage { has_attachments: Some(true), draft: Some(true), ..listed("D1", "F2", "Plan") };
        let first = |folder: &str, messages: Vec<GraphMessage>| EwsMessagePage {
            folder: folder.into(),
            messages,
            afresh: true,
            last: true,
            state: "S-1".into(),
            ..Default::default()
        };
        let pages = vec![first("F1", Vec::new()), first("F2", vec![draft]), first("F3", Vec::new()), first("F4", Vec::new())];
        ews_mail::apply_ews_mail(&mut s, EwsMailResult { pages, ..piece() }).unwrap();
        ews_mail::apply_ews_mail(&mut s, EwsMailResult { whole: true, partial: false, ..piece() }).unwrap();
        let mime = "From: Ada <ada@example.org>\r\nTo: Ada <ada@example.org>\r\nSubject: Plan\r\nMessage-ID: <D1@example.org>\r\n\
MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHi.\r\n\
--b\r\nContent-Type: application/pdf; name=\"plan.pdf\"\r\nContent-Disposition: attachment; filename=\"plan.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\r\nJVBERi0xLjQK\r\n--b--\r\n";
        let with_file = GraphFetched { id: "D1".into(), mime: mime.as_bytes().to_vec() };
        ews_mail::apply_ews_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched: vec![with_file], ..Default::default() }).unwrap();
        assert!(!here(&s, account, "D1").unfetched && here(&s, account, "D1").has_attachments());
        // What it is now, as the server lists it: no attachment.
        let (into, change_key) = if sent { ("F3", "CK1") } else { ("F2", "CK2") };
        let mut now = GraphMessage { has_attachments: Some(false), draft: Some(!sent), ..listed("D1", into, "Plan") };
        now.server.change_key = change_key.into();
        let delta =
            EwsMessagePage { folder: into.into(), messages: vec![now], last: true, from: "S-1".into(), state: "S-2".into(), ..Default::default() };
        ews_mail::apply_ews_mail(&mut s, EwsMailResult { pages: vec![delta], ..piece() }).unwrap();
        let m = here(&s, account, "D1");
        assert!(m.unfetched && !m.attachments_on_server, "sent {sent}: {m:?}");
        let (id, in_folder) = (m.id, m.folder);
        // (In the fork Run Rules Now runs on received mail only: it refuses drafts and sent mail.)
        assert!(s.run("rules.run", &json!({"folder": in_folder})).is_err());
        let binned = s.mailbox.message(id).and_then(|m| s.mailbox.folder(m.folder)).is_some_and(|f| f.kind == FolderKind::Deleted);
        assert!(!binned, "sent {sent}: deleted for the file the server says it no longer has");
    }
}

/// A draft with a large file is here whole on a Microsoft account; on a phone
/// the file is taken out and the draft sent. Graph lists the sent message under the draft's id,
/// with no size (a delta never says one). A rule deletes mail of 64 KB or more: Run Rules Now
/// doesn't decide on the size of the draft as it was, but waits for the download.
#[test]
fn a_downloaded_draft_sent_elsewhere_isnt_judged_by_its_old_size() {
    let mut s = Session::empty();
    let account = s.run("account.add", &json!({"email": ME, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    for (kind, id) in [(FolderKind::Drafts, "F2"), (FolderKind::Sent, "F3")] {
        let f = s.mailbox.folder_of_kind(account, kind).unwrap();
        s.mailbox.folder_mut(f).unwrap().server = Some(ServerFolder { id: id.into(), caught_up: true, ..Default::default() });
    }
    let big = json!({"name": "Big", "account": account, "server": false,
        "conditions": [{"type": "sizeBetween", "value": {"min": 64, "max": 100000}}], "actions": [{"type": "delete"}]});
    s.run("rules.add", &big).unwrap();
    let mut draft = GraphMessage { draft: Some(true), has_attachments: Some(true), ..listed("D1", "F2", "Plan") };
    draft.server.size = 0;
    let page = MessagePage { folder: "F2".into(), messages: vec![draft], ..Default::default() };
    graph_mail::apply_graph_mail(&mut s, GraphMailResult { account, email: ME.into(), pages: vec![page], partial: true, ..Default::default() })
        .unwrap();
    let file = "A".repeat(200 * 1024);
    let mime = format!(
        "From: Ada <ada@example.org>\r\nTo: Ben <ben@example.org>\r\nSubject: Plan\r\nMessage-ID: <D1@example.org>\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHi.\r\n--b\r\n\
Content-Type: application/octet-stream; name=\"big.bin\"\r\nContent-Disposition: attachment; filename=\"big.bin\"\r\n\r\n{file}\r\n--b--\r\n"
    );
    let fetched = vec![GraphFetched { id: "D1".into(), mime: mime.into_bytes() }];
    graph_mail::apply_graph_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched, ..Default::default() }).unwrap();
    assert!(!here(&s, account, "D1").unfetched && here(&s, account, "D1").draft);
    // Sent from the phone without the file: filed in Sent Items under its id, no size said.
    let mut now = GraphMessage { draft: Some(false), has_attachments: Some(false), ..listed("D1", "F3", "Plan") };
    now.server.size = 0;
    let page = MessagePage { folder: "F3".into(), messages: vec![now], ..Default::default() };
    graph_mail::apply_graph_mail(&mut s, GraphMailResult { account, email: ME.into(), pages: vec![page], partial: true, ..Default::default() })
        .unwrap();
    let m = here(&s, account, "D1");
    assert!(m.unfetched && !m.draft, "{m:?}");
    let (id, in_folder) = (m.id, m.folder);
    // (In the fork Run Rules Now runs on received mail only: it refuses drafts and sent mail.)
    assert!(s.run("rules.run", &json!({"folder": in_folder})).is_err());
    let binned = s.mailbox.message(id).and_then(|m| s.mailbox.folder(m.folder)).is_some_and(|f| f.kind == FolderKind::Deleted);
    assert!(!binned, "deleted on the size of the draft before it was sent");
}

/// A draft here whole on an Exchange account, to Ben with Carl in Bcc, private, with "budget" in
/// its text and a file, is changed on a phone, or sent from it. Until what it is now is
/// downloaded, what is here of it stays as it was (its text, file, Bcc and header lines), and no
/// condition holds of it or can be told, as a condition or an exception: Run Rules Now neither
/// deletes it for a word of the version before nor copies it into another account. Once the new
/// version is here, the rules go by it.
#[test]
fn a_downloaded_draft_relisted_keeps_what_it_was_and_no_rule_decides_on_it_until_it_is_fetched() {
    use mailcraft_model::{Action, Condition, Importance, Matching, Rule, Sensitivity};
    let conditions = [
        Condition::FromContains(vec!["ada".into()]),
        Condition::ToContains(vec!["ben".into()]),
        Condition::SubjectContains(vec!["plan".into()]),
        Condition::BodyContains(vec!["budget".into()]),
        Condition::SubjectOrBodyContains(vec!["budget".into()]),
        Condition::HasAttachment,
        Condition::Importance(Importance::Normal),
        Condition::From(vec![ME.into()]),
        Condition::SentTo(vec!["ben@example.org".into()]),
        Condition::SentOnlyToMe,
        Condition::ToMe,
        Condition::CcMe,
        Condition::ToOrCcMe,
        Condition::NotToMe,
        Condition::Sensitivity(Sensitivity::Private),
        Condition::SizeBetween { min: 0, max: 100_000 },
        Condition::MeetingRequest,
        Condition::AutomaticReply,
        Condition::HeaderContains(vec!["carl@example.org".into()]),
        Condition::Category(vec!["Blue".into()]),
        Condition::Flagged,
        Condition::ReceivedBetween { from: None, to: None },
    ];
    // Every kind of condition is in the list: the match has no catch-all, so a new kind can't be
    // left out of it.
    let kind = |c: &Condition| match c {
        Condition::FromContains(_) => 0,
        Condition::ToContains(_) => 1,
        Condition::SubjectContains(_) => 2,
        Condition::BodyContains(_) => 3,
        Condition::SubjectOrBodyContains(_) => 4,
        Condition::HasAttachment => 5,
        Condition::Importance(_) => 6,
        Condition::From(_) => 7,
        Condition::SentTo(_) => 8,
        Condition::SentOnlyToMe => 9,
        Condition::ToMe => 10,
        Condition::CcMe => 11,
        Condition::ToOrCcMe => 12,
        Condition::NotToMe => 13,
        Condition::Sensitivity(_) => 14,
        Condition::SizeBetween { .. } => 15,
        Condition::MeetingRequest => 16,
        Condition::AutomaticReply => 17,
        Condition::HeaderContains(_) => 18,
        Condition::Category(_) => 19,
        Condition::Flagged => 20,
        Condition::ReceivedBetween { .. } => 21,
        // The fork's local conditions, not among upstream's list above.
        Condition::FromAny(_) | Condition::FromAddresses(_) | Condition::ToAddresses(_) | Condition::Text(_) | Condition::Unless(_) => usize::MAX,
    };
    assert_eq!(conditions.iter().map(kind).collect::<Vec<_>>(), (0..conditions.len()).collect::<Vec<_>>());
    for sent in [false, true] {
        let mut s = Session::empty();
        let url = "https://exchange.example.org/EWS/Exchange.asmx";
        let account = s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": url}})).unwrap()["id"].as_u64().unwrap();
        let rule = json!({"name": "Budget", "account": account, "server": false,
            "conditions": [{"type": "bodyContains", "value": "budget"}], "actions": [{"type": "delete"}]});
        s.run("rules.add", &rule).unwrap();
        // (And one with words in the header, so that the header lines as they came are kept.)
        let carl = json!({"name": "Carl", "account": account, "server": false,
            "conditions": [{"type": "headerContains", "value": "carl@example.org"}], "actions": [{"type": "delete"}]});
        s.run("rules.add", &carl).unwrap();
        let (to, b) = imap_inbox(&mut s);
        let copy = json!({"name": "Ada to Blake", "account": account, "server": false,
            "conditions": [{"type": "fromContains", "value": "ada"}], "actions": [{"type": "copyTo", "value": to}]});
        s.run("rules.add", &copy).unwrap();
        let piece = || EwsMailResult { account, email: ME.into(), url: url.into(), partial: true, ..Default::default() };
        let folder = |id: &str, name: &str, kind| GraphFolder { id: id.into(), name: name.into(), kind, ..Default::default() };
        let folders = vec![
            folder("F1", "Inbox", FolderKind::Inbox),
            folder("F2", "Drafts", FolderKind::Drafts),
            folder("F3", "Sent Items", FolderKind::Sent),
            folder("F4", "Deleted Items", FolderKind::Deleted),
        ];
        let deltas = EwsFolderDeltas { changed: folders, afresh: true, ..Default::default() };
        ews_mail::apply_ews_mail(&mut s, EwsMailResult { folders: Some(deltas), hierarchy: "HIER-1".into(), ..piece() }).unwrap();
        let draft = GraphMessage { draft: Some(true), has_attachments: Some(true), ..listed("D1", "F2", "Plan") };
        let first = |folder: &str, messages: Vec<GraphMessage>| EwsMessagePage {
            folder: folder.into(),
            messages,
            afresh: true,
            last: true,
            state: "S-1".into(),
            ..Default::default()
        };
        let pages = vec![first("F1", Vec::new()), first("F2", vec![draft]), first("F3", Vec::new()), first("F4", Vec::new())];
        ews_mail::apply_ews_mail(&mut s, EwsMailResult { pages, ..piece() }).unwrap();
        ews_mail::apply_ews_mail(&mut s, EwsMailResult { whole: true, partial: false, ..piece() }).unwrap();
        let mime = |text: &str| {
            format!(
                "From: Ada <{ME}>\r\nTo: Ben <ben@example.org>\r\nBcc: Carl <carl@example.org>\r\nSubject: Plan\r\nMessage-ID: <D1@example.org>\r\n\
Sensitivity: Private\r\nAuto-Submitted: auto-replied\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
--b\r\nContent-Type: text/plain\r\n\r\n{text}\r\n--b\r\nContent-Type: application/pdf; name=\"plan.pdf\"\r\n\
Content-Disposition: attachment; filename=\"plan.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERi0xLjQK\r\n--b--\r\n"
            )
            .into_bytes()
        };
        let whole = GraphFetched { id: "D1".into(), mime: mime("Hi Ben. The budget is attached.") };
        ews_mail::apply_ews_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched: vec![whole], ..Default::default() }).unwrap();
        let m = here(&s, account, "D1");
        assert!(
            !m.unfetched && !m.stale && m.body.text.contains("budget") && m.has_attachments() && !m.bcc.is_empty() && m.read_header.contains("carl@")
        );
        // What it is now, as the server lists it: to me alone, no file.
        let (into, change_key) = if sent { ("F3", "CK1") } else { ("F2", "CK2") };
        let mut now = GraphMessage { draft: Some(!sent), from: Address::new("Ada", ME), ..listed("D1", into, "Plan") };
        now.server.change_key = change_key.into();
        let delta =
            EwsMessagePage { folder: into.into(), messages: vec![now], last: true, from: "S-1".into(), state: "S-2".into(), ..Default::default() };
        ews_mail::apply_ews_mail(&mut s, EwsMailResult { pages: vec![delta], ..piece() }).unwrap();
        let m = here(&s, account, "D1");
        assert!(m.unfetched && m.stale, "sent {sent}");
        // Nothing of it is dropped meanwhile.
        assert!(
            m.body.text.contains("budget")
                && m.has_attachments()
                && !m.bcc.is_empty()
                && m.has_header("Sensitivity")
                && m.read_header.contains("carl@"),
            "sent {sent}: {m:?}"
        );
        let how = Matching { addresses_only: false, me: ME, zone: s.zone(), shown: None, files: None };
        for c in &conditions {
            assert!(!c.holds_in(m, &how) && c.unread_in(m), "sent {sent}: {c:?}");
            let when = Rule { enabled: true, conditions: vec![c.clone()], actions: vec![Action::MarkRead], ..Default::default() };
            let unless = Rule { conditions: vec![Condition::HasAttachment], exceptions: vec![c.clone()], ..when.clone() };
            for r in [when, unless] {
                assert!(!r.matches_in(m, &how) && r.undecided_in(m, &how), "sent {sent}: {r:?}");
            }
        }
        let (id, in_folder) = (m.id, m.folder);
        // (In the fork Run Rules Now runs on received mail only: it refuses drafts and sent mail.)
        assert!(s.run("rules.run", &json!({"folder": in_folder})).is_err());
        let binned = |s: &Session| s.mailbox.message(id).and_then(|m| s.mailbox.folder(m.folder)).is_some_and(|f| f.kind == FolderKind::Deleted);
        assert!(!binned(&s), "sent {sent}: deleted for a word of the version downloaded before");
        assert_eq!(copies(&s, to, b), (0, 0), "sent {sent}: copied into another account");
        // The new version comes: the rules go by it.
        let whole = GraphFetched { id: "D1".into(), mime: mime("Hi Ben. The budget, as of today.") };
        ews_mail::apply_ews_fetch(&mut s, GraphFetchResult { account, email: ME.into(), fetched: vec![whole], ..Default::default() }).unwrap();
        let m = here(&s, account, "D1");
        assert!(!m.unfetched && !m.stale && m.body.text.contains("as of today"), "sent {sent}");
        assert!(Condition::BodyContains(vec!["budget".into()]).holds_in(m, &how), "sent {sent}");
        // (In the fork Run Rules Now runs on received mail only: it refuses drafts and sent mail.)
        assert!(s.run("rules.run", &json!({"folder": in_folder})).is_err());
        assert!(!binned(&s), "sent {sent}: a rule ran on a draft");
    }
}
