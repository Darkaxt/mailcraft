// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! `test_account`, `send`, `sync` and `sync_with` end to end, against the fake servers on loopback.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use mailcraft_model::sync::{Created, Deleted, FlagsPushed, FolderState, Moved, RemoteFlags, RemoteOp, SyncRequest, SyncResult};
use mailcraft_model::{Account, AccountKind, Address, FlagStatus, FolderKind, Id, Message, OAuth, OAuthProvider, Security, Server};
use mailcraft_proto::ProtoError;

use crate::fake::{Fake, FakeImap, FakeMailbox, FakeMessage, FakeSmtp, ImapWorld, SmtpWorld};
use crate::sync::{Host, Limits, sync_as};
use crate::transport::Patience;
use crate::{NetError, send, sync, test_account};

const PASSWORD: &str = "hunter2";
/// The access token of the accounts that sign in with OAuth.
const TOKEN: &str = "eyJ0eXAi.tok-en_123.c2ln";
/// `Date:` of every test message.
const SENT_AT: i64 = 1_057_049_557;
/// `INTERNALDATE` of every test message: an hour later.
const ARRIVED_AT: i64 = SENT_AT + 3_600;

fn eml(subject: &str) -> Vec<u8> {
    format!(
        "From: Bob <bob@example.org>\r\nTo: Ada <ada@example.org>\r\nSubject: {subject}\r\nDate: Tue, 01 Jul 2003 10:52:37 +0200\r\n\
         Message-ID: <{}@example.org>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nThe body of {subject}.\r\n",
        subject.to_lowercase().replace(' ', "-")
    )
    .into_bytes()
}

fn message(uid: u32, flags: &str, subject: &str) -> FakeMessage {
    FakeMessage::new(uid, flags, eml(subject))
}

fn mailbox(raw: &str, flags: &str, uid_validity: u32, messages: Vec<FakeMessage>) -> FakeMailbox {
    FakeMailbox::new(raw, flags, uid_validity, messages)
}

/// A small account: an Inbox with a message on its way out, flagged and plainly named folders,
/// a folder that can't be opened and a view of everything.
fn imap_world() -> ImapWorld {
    ImapWorld {
        user: "ada".into(),
        password: PASSWORD.into(),
        mailboxes: vec![
            mailbox("Projects", "\\HasNoChildren", 31, vec![message(1, "", "Project one")]),
            mailbox(
                "INBOX",
                "\\HasNoChildren",
                11,
                vec![
                    message(1, "\\Seen", "One"),
                    message(2, "\\Flagged \\Answered", "Two"),
                    message(5, "\\Draft $Forwarded", "Five"),
                    message(6, "\\Deleted", "Six"),
                ],
            ),
            mailbox("[Gmail]", "\\Noselect \\HasChildren", 0, Vec::new()),
            mailbox("[Gmail]/All Mail", "\\HasNoChildren \\All", 51, vec![message(1, "", "Everything")]),
            mailbox("Sent Items", "\\HasNoChildren \\Sent", 21, vec![message(3, "\\Seen", "Sent three")]),
            mailbox("Entw&APw-rfe", "\\Drafts", 41, Vec::new()),
        ],
        ..Default::default()
    }
}

fn smtp_world() -> SmtpWorld {
    SmtpWorld { user: "ada".into(), password: PASSWORD.into(), auth: true, ..Default::default() }
}

fn account(imap: Option<&FakeImap>, smtp: Option<&FakeSmtp>) -> Account {
    fn server<W>(fake: &Fake<W>) -> Server {
        Server { host: "127.0.0.1".into(), port: fake.port, security: Security::None }
    }
    Account {
        id: 7,
        name: "Ada".into(),
        email: "ada@example.org".into(),
        display_name: "Ada Lovelace".into(),
        kind: AccountKind::Imap,
        incoming: imap.map(server),
        outgoing: smtp.map(server),
        username: "ada".into(),
        signature: String::new(),
        oauth: None,
        ..Default::default()
    }
}

/// The same account signing in with OAuth, under its address.
fn oauth_account(imap: Option<&FakeImap>, smtp: Option<&FakeSmtp>) -> Account {
    Account { username: String::new(), oauth: Some(OAuth { client_id: "client-1".into(), ..Default::default() }), ..account(imap, smtp) }
}

/// Servers that know the account of [`oauth_account`] by its token as well as by its password.
fn token_servers() -> (FakeImap, FakeSmtp) {
    let imap = Fake::imap(ImapWorld { user: "ada@example.org".into(), token: TOKEN.into(), ..imap_world() });
    let smtp = Fake::smtp(SmtpWorld { user: "ada@example.org".into(), token: TOKEN.into(), ..smtp_world() });
    (imap, smtp)
}

fn hello() -> Message {
    Message { id: 9, to: vec![Address::new("Bob", "bob@example.org")], subject: "Hello".into(), ..Default::default() }
}

/// The folders a new mailbox has: one of each standard kind, none tied to the server yet.
fn local_folders() -> Vec<FolderState> {
    FolderKind::STANDARD.iter().zip(100..).map(|(kind, id)| FolderState { id, kind: *kind, ..Default::default() }).collect()
}

fn request(account: Account, folders: Vec<FolderState>) -> SyncRequest {
    SyncRequest { account, password: PASSWORD.into(), folders, ..Default::default() }
}

/// What the mailbox's folders look like once `result` is applied, as the engine would do it.
fn applied(before: &[FolderState], result: &SyncResult) -> Vec<FolderState> {
    let mut folders = before.to_vec();
    // A folder that only existed here follows its new mailbox, and a moved message has the UID
    // the server said it has now.
    for made in &result.created {
        folders.iter_mut().find(|f| f.id == made.folder).unwrap().remote = made.remote.clone();
    }
    for moved in result.moved.iter().filter(|moved| moved.new_uid != 0) {
        folders.iter_mut().find(|f| f.id == moved.to_folder).unwrap().known_uids.push(moved.new_uid);
    }
    for delta in &result.folders {
        let known = delta.id.and_then(|id| folders.iter().position(|f| f.id == id));
        let at = match known.or_else(|| folders.iter().position(|f| f.remote == delta.remote)) {
            Some(at) => at,
            None => {
                folders.push(FolderState { id: 1_000 + folders.len() as u64, kind: delta.kind, ..Default::default() });
                folders.len() - 1
            }
        };
        let folder = &mut folders[at];
        // The count of how far a mailbox was read never goes back, unless it was made anew.
        let anew = folder.uid_validity != 0 && delta.uid_validity != 0 && folder.uid_validity != delta.uid_validity;
        folder.remote = delta.remote.clone();
        folder.uid_validity = delta.uid_validity;
        folder.uid_seen = if anew { delta.uid_seen } else { delta.uid_seen.max(folder.uid_seen) };
        if anew || delta.uid_from != 0 {
            folder.uid_from = delta.uid_from;
        }
        if anew {
            folder.uid_gaps.clear();
        }
        if let Some(gaps) = &delta.uid_gaps {
            folder.uid_gaps.clone_from(gaps);
        }
        // (For an hour, which no test here takes.)
        folder.gmail_sorted = delta.gmail_sorted.unwrap_or(folder.gmail_sorted) && !anew;
        folder.known_uids.retain(|uid| !anew && !delta.removed.contains(uid));
        // (A message that came down to be matched with one already here has its UID now too.)
        folder.known_uids.extend(delta.new.iter().map(|m| m.uid));
    }
    folders
}

fn uids(messages: &[Message]) -> Vec<u32> {
    messages.iter().map(|m| m.uid).collect()
}

fn remotes(result: &SyncResult) -> Vec<&str> {
    result.folders.iter().map(|f| f.remote.as_str()).collect()
}

fn inbox(world: &mut ImapWorld) -> &mut FakeMailbox {
    world.mailboxes.iter_mut().find(|m| m.raw == "INBOX").unwrap()
}

/// How many whole messages the server was asked for, including every UID in a group fetch.
fn downloads(imap: &FakeImap) -> usize {
    imap.world()
        .log
        .iter()
        .filter(|line| line.contains("BODY.PEEK[]"))
        .filter_map(|line| line.split_whitespace().nth(3))
        .flat_map(|set| set.split(','))
        .map(|range| {
            let (first, last) = range.split_once(':').unwrap_or((range, range));
            last.parse::<usize>().unwrap() - first.parse::<usize>().unwrap() + 1
        })
        .sum()
}

fn batch_inbox() -> ImapWorld {
    let mut world = imap_world();
    world.mailboxes.retain(|m| m.raw == "INBOX");
    inbox(&mut world).messages = (1..=12).map(|uid| message(uid, "", &format!("Message {uid}"))).collect();
    world
}

#[test]
fn a_partial_body_batch_keeps_received_messages_and_fetches_only_the_missing_ones_again() {
    let mut world = batch_inbox();
    let body = &inbox(&mut world).messages.iter().find(|m| m.uid == 8).unwrap().body;
    let reply = format!("* 8 FETCH (UID 8 FLAGS () BODY[] {{{}}}\r\n{})\r\n{{tag}} OK done\r\n", body.len(), String::from_utf8_lossy(body));
    world.answers.push(("UID FETCH 1:11 (UID FLAGS INTERNALDATE BODY.PEEK[])".into(), reply));
    let imap = Fake::imap(world);
    let result = sync(&request(account(Some(&imap), None), local_folders()));
    assert!(result.errors.is_empty());
    let inbox = delta(&result, "INBOX");
    assert_eq!(uids(&inbox.new), (1..=12).collect::<Vec<_>>());
    assert_eq!(sent(&imap, "UID FETCH 1:11 (UID FLAGS INTERNALDATE BODY.PEEK[])"), 1);
    assert_eq!(sent(&imap, "UID FETCH 8 (UID FLAGS INTERNALDATE BODY.PEEK[])"), 0);
    assert_eq!(sent(&imap, "UID FETCH 7 (UID FLAGS INTERNALDATE BODY.PEEK[])"), 1);
}

#[test]
fn the_first_sync_downloads_everything() {
    let imap = Fake::imap(imap_world());
    let result = sync(&request(account(Some(&imap), None), local_folders()));
    assert_eq!(result.errors, Vec::<String>::new());
    assert_eq!(result.account, 7);
    assert!(result.sent.is_empty());
    // The Inbox first, then the other standard folders, then the rest; no view, nothing unopenable.
    assert_eq!(remotes(&result), ["INBOX", "Sent Items", "Entwürfe", "Projects"]);
    assert_eq!(result.new_count(), 5);

    let inbox = &result.folders[0];
    assert_eq!((inbox.id, inbox.kind, inbox.uid_validity, inbox.uid_seen), (Some(100), FolderKind::Inbox, 11, 6));
    // The message marked as deleted stays on the server.
    assert_eq!(uids(&inbox.new), [1, 2, 5]);
    assert!(inbox.flags.is_empty() && inbox.removed.is_empty());

    let one = &inbox.new[0];
    assert_eq!((one.subject.as_str(), one.from.email.as_str(), one.message_id.as_str()), ("One", "bob@example.org", "one@example.org"));
    assert!(one.body.text.contains("The body of One."), "{:?}", one.body.text);
    assert_eq!((one.date, one.received), (SENT_AT, ARRIVED_AT));
    assert_eq!((one.id, one.account, one.folder), (0, 0, 0));
    assert_eq!((one.read, one.flag, one.answered, one.draft, one.forwarded), (true, FlagStatus::None, false, false, false));
    let two = &inbox.new[1];
    assert_eq!((two.read, two.flag, two.answered, two.draft), (false, FlagStatus::Flagged, true, false));
    let five = &inbox.new[2];
    assert_eq!((five.read, five.flag, five.draft, five.forwarded), (false, FlagStatus::None, true, true));

    let sent = &result.folders[1];
    assert_eq!((sent.id, sent.kind, sent.uid_validity, sent.uid_seen, uids(&sent.new)), (Some(102), FolderKind::Sent, 21, 3, vec![3]));
    let drafts = &result.folders[2];
    assert_eq!((drafts.id, drafts.kind, drafts.uid_validity, drafts.uid_seen, drafts.new.len()), (Some(101), FolderKind::Drafts, 41, 0, 0));
    let projects = &result.folders[3];
    assert_eq!((projects.id, projects.kind, projects.uid_seen, uids(&projects.new)), (None, FolderKind::Custom, 1, vec![1]));

    let world = imap.world();
    assert_eq!(world.connections, 1);
    // Mailboxes are only looked at, never changed; the name goes back as the server wrote it.
    assert!(world.log.iter().any(|line| line.ends_with("EXAMINE \"Entw&APw-rfe\"")));
    assert!(
        !world
            .log
            .iter()
            .any(|line| line.contains("SELECT") || line.contains("STORE") || line.contains("All Mail") || line.contains("EXAMINE \"[Gmail]\""))
    );
    assert!(world.log.last().unwrap().ends_with("LOGOUT"));
}

#[test]
fn the_next_sync_brings_only_changes() {
    let imap = Fake::imap(imap_world());
    let account = account(Some(&imap), None);
    let first = sync(&request(account.clone(), local_folders()));
    let folders = applied(&local_folders(), &first);
    assert_eq!(folders.iter().find(|f| f.remote == "INBOX").unwrap().known_uids, [1, 2, 5]);
    let downloaded = downloads(&imap);

    // Nothing happened on the server: nothing is downloaded again.
    let quiet = sync(&request(account.clone(), folders.clone()));
    assert_eq!((quiet.errors.len(), quiet.new_count(), downloads(&imap)), (0, 0, downloaded));
    assert_eq!(remotes(&quiet), ["INBOX", "Sent Items", "Entwürfe", "Projects"]);
    // Every folder is the local one it became.
    assert_eq!(quiet.folders.iter().map(|f| f.id).collect::<Vec<_>>(), [Some(100), Some(102), Some(101), Some(1_007)]);
    assert!(quiet.folders.iter().all(|f| f.removed.is_empty()));
    assert_eq!(quiet.summary(), "Up to date");

    // One was read elsewhere and flagged, one was deleted, the one marked as deleted was expunged.
    {
        let mut world = imap.world();
        let inbox = inbox(&mut world);
        inbox.messages.retain(|m| m.uid != 2 && m.uid != 6);
        inbox.messages[0].flags = "\\Flagged".into();
    }
    let changed = sync(&request(account.clone(), folders.clone()));
    assert_eq!(changed.errors, Vec::<String>::new());
    let delta = &changed.folders[0];
    assert_eq!((delta.new.len(), delta.uid_seen, delta.removed.as_slice()), (0, 5, &[2][..]));
    assert_eq!(
        delta.flags,
        [
            RemoteFlags { uid: 1, read: false, flagged: true, answered: false, draft: false },
            RemoteFlags { uid: 5, read: false, flagged: false, answered: false, draft: true }
        ]
    );
    assert_eq!(downloads(&imap), downloaded);

    // A new message arrives; another is marked as deleted, which is as good as gone.
    let folders = applied(&folders, &changed);
    {
        let mut world = imap.world();
        let inbox = inbox(&mut world);
        inbox.messages.push(message(7, "", "Seven"));
        inbox.messages[0].flags = "\\Seen \\Deleted".into();
    }
    let third = sync(&request(account, folders));
    let delta = &third.folders[0];
    assert_eq!((uids(&delta.new), delta.uid_seen, delta.removed.as_slice()), (vec![7], 7, &[1][..]));
    assert_eq!(delta.new[0].subject, "Seven");
    assert_eq!(delta.flags.iter().map(|f| f.uid).collect::<Vec<_>>(), [5]);
    assert_eq!(downloads(&imap), downloaded + 1);
    assert_eq!(third.summary(), "1 new message");
}

#[test]
fn a_new_uid_validity_starts_the_folder_over() {
    let imap = Fake::imap(imap_world());
    let account = account(Some(&imap), None);
    let folders = applied(&local_folders(), &sync(&request(account.clone(), local_folders())));
    {
        let mut world = imap.world();
        let inbox = inbox(&mut world);
        inbox.uid_validity = 12;
        inbox.messages = vec![message(1, "\\Seen", "New one"), message(2, "", "New two")];
    }
    let result = sync(&request(account, folders));
    assert_eq!(result.errors, Vec::<String>::new());
    let delta = &result.folders[0];
    assert_eq!((delta.id, delta.uid_validity, delta.uid_seen), (Some(100), 12, 2));
    // Everything we had is gone, and what is there now is new, whatever its UIDs.
    assert_eq!(delta.removed, [1, 2, 5]);
    assert!(delta.flags.is_empty());
    assert_eq!(delta.new.iter().map(|m| (m.uid, m.subject.as_str(), m.read)).collect::<Vec<_>>(), [(1, "New one", true), (2, "New two", false)]);
    // The other folders are as they were.
    assert!(result.folders.iter().skip(1).all(|f| f.new.is_empty() && f.removed.is_empty()));
}

#[test]
fn a_wrong_password_is_an_error_line_without_the_password() {
    let imap = Fake::imap(imap_world());
    let smtp = Fake::smtp(smtp_world());
    let account = account(Some(&imap), Some(&smtp));
    let mut request = request(account.clone(), local_folders());
    request.password = "wrong-horse".into();
    request.outbox = vec![Message { id: 9, to: vec![Address::new("Bob", "bob@example.org")], subject: "Hello".into(), ..Default::default() }];
    let result = sync(&request);
    assert_eq!(result.errors.len(), 2, "{:?}", result.errors);
    assert!(result.errors[0].starts_with("Couldn't send mail: sign-in failed: "), "{}", result.errors[0]);
    assert!(result.errors[1].starts_with("Couldn't check for new mail: sign-in failed: "), "{}", result.errors[1]);
    assert!(result.folders.is_empty() && result.sent.is_empty());
    assert!(!format!("{result:?} {request:?}").contains("wrong-horse"));
    // The servers did get it, and wrote it back in their answers.
    assert!(imap.world().log.iter().any(|line| line.contains("wrong-horse")));
    assert!(smtp.world().delivered.is_empty());

    let error = test_account(&account, "wrong-horse").unwrap_err();
    assert!(matches!(error, NetError::Proto(ProtoError::Auth(_))), "{error:?}");
    assert!(!format!("{error} {error:?}").contains("wrong-horse"));
    assert!(error.to_string().contains("***"), "{error}");

    // The same when only the outgoing server minds.
    smtp.world().password = "another".into();
    let error = test_account(&account, PASSWORD).unwrap_err();
    assert!(matches!(error, NetError::Proto(ProtoError::Auth(_))), "{error:?}");
    assert!(!format!("{error} {error:?}").contains(PASSWORD));
    let message = Message { to: vec![Address::new("Bob", "bob@example.org")], ..Default::default() };
    let error = send(&account, PASSWORD, &message).unwrap_err();
    assert!(matches!(error, NetError::Proto(ProtoError::Auth(_))), "{error:?}");
    assert!(!format!("{error} {error:?}").contains(PASSWORD));
}

#[test]
fn google_xoauth2_reuses_imap_smtp_without_sending_a_password() {
    let (imap, smtp) = token_servers();
    let mut account = oauth_account(Some(&imap), Some(&smtp));
    account.oauth.as_mut().unwrap().provider = mailcraft_model::OAuthProvider::Google;
    assert_eq!(test_account(&account, TOKEN), Ok(()));
    let mut request = request(account.clone(), local_folders());
    request.access_token = TOKEN.into();
    request.outbox = vec![hello()];
    let result = sync(&request);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(send(&account, TOKEN, &hello()), Ok(()));
    let (imap, smtp) = (imap.world(), smtp.world());
    assert!(imap.log.iter().any(|line| line.contains("AUTHENTICATE XOAUTH2")));
    assert!(smtp.log.iter().any(|line| line.starts_with("AUTH XOAUTH2")));
    assert!(!imap.log.iter().chain(smtp.log.iter()).any(|line| line.contains(PASSWORD) || line.contains(TOKEN)));
}

#[test]
fn oauth_destinations_cannot_cross_providers_or_protocols() {
    for (provider, incoming, outgoing) in [
        (OAuthProvider::Google, "outlook.office365.com", "smtp.office365.com"),
        (OAuthProvider::Google, "smtp.gmail.com", "imap.gmail.com"),
        (OAuthProvider::Google, "mail.example.org", "relay.example.org"),
        (OAuthProvider::Google, "imap.gmail.com.attacker.example", "smtp.gmail.com.attacker.example"),
        (OAuthProvider::Google, "other.imap.gmail.com", "other.smtp.gmail.com"),
        (OAuthProvider::Google, "imap.googlemail.com", "smtp.googlemail.com"),
        (OAuthProvider::Microsoft, "imap.gmail.com", "smtp.gmail.com"),
        (OAuthProvider::Microsoft, "mail.example.org", "relay.example.org"),
        (OAuthProvider::Microsoft, "office365.com.attacker.example", "evil-outlook.com"),
    ] {
        let mut account = oauth_account(None, None);
        account.oauth.as_mut().unwrap().provider = provider;
        // Even a broken destination guard would stop at the encryption check without reaching
        // a real server; the provider-specific error proves the guard ran first on each path.
        account.incoming = Some(Server { host: incoming.into(), port: 0, security: Security::None });
        account.outgoing = Some(Server { host: outgoing.into(), port: 0, security: Security::None });
        let expected = match provider {
            OAuthProvider::Google => "Google OAuth access tokens may only be sent",
            OAuthProvider::Microsoft => "a Microsoft sign-in is only used",
            OAuthProvider::Custom => "a sign-in with your identity provider",
        };
        for error in [test_account(&account, TOKEN).unwrap_err(), send(&account, TOKEN, &hello()).unwrap_err()] {
            assert!(matches!(&error, NetError::Config(why) if why.to_string().starts_with(expected)), "{provider:?}: {error:?}");
            assert!(!format!("{error} {error:?}").contains(TOKEN));
        }
    }
}

#[test]
fn google_access_tokens_never_go_to_untrusted_imap_or_smtp_servers() {
    let (imap, smtp) = token_servers();
    let mut account = oauth_account(Some(&imap), Some(&smtp));
    account.oauth.as_mut().unwrap().provider = mailcraft_model::OAuthProvider::Google;
    account.incoming.as_mut().unwrap().host = "imap.attacker.example".into();
    let error = test_account(&account, TOKEN).unwrap_err();
    assert!(matches!(error, NetError::Config(_)));
    assert_eq!(imap.world().connections, 0);
    assert_eq!(smtp.world().connections, 0);

    // An SMTP server supplied through a hostile mailbox cannot receive Google's bearer token.
    account.incoming = None;
    account.outgoing.as_mut().unwrap().host = "smtp.attacker.example".into();
    let error = send(&account, TOKEN, &hello()).unwrap_err();
    assert!(matches!(error, NetError::Config(_)));
    assert_eq!(smtp.world().connections, 0);
    assert!(!format!("{error:?}").contains(TOKEN));
}

#[test]
fn a_microsoft_token_goes_only_to_microsoft_servers() {
    // AU2-V8: a mailbox file can name any server for an account; the token stays home.
    let account = Account {
        incoming: Some(Server { host: "imap.elsewhere.example".into(), port: 993, security: Security::Tls }),
        outgoing: Some(Server { host: "smtp.elsewhere.example".into(), port: 465, security: Security::Tls }),
        ..oauth_account(None, None)
    };
    for error in [test_account(&account, TOKEN).unwrap_err(), send(&account, TOKEN, &hello()).unwrap_err()] {
        assert!(matches!(error, NetError::Config(_)), "{error:?}");
        assert!(!format!("{error} {error:?}").contains(TOKEN));
    }
    for host in ["outlook.office365.com", "smtp.office365.com", "imap-mail.outlook.com", "Outlook.Office365.com."] {
        assert!(crate::sync::is_microsoft_host(host), "{host}");
    }
    for host in ["office365.com.elsewhere.example", "evil-outlook.com", "outlook.com.evil.example", "example.org"] {
        assert!(!crate::sync::is_microsoft_host(host), "{host}");
    }
}

#[test]
fn no_password_goes_out_unencrypted_to_another_machine() {
    let mut elsewhere = account(None, None);
    elsewhere.incoming = Some(Server { host: "mail.example.org".into(), port: 0, security: Security::None });
    elsewhere.outgoing = Some(Server { host: "192.0.2.25".into(), port: 0, security: Security::None });
    let message = Message { id: 3, to: vec![Address::new("Bob", "bob@example.org")], subject: "Hello".into(), ..Default::default() };

    let started = std::time::Instant::now();
    assert!(matches!(test_account(&elsewhere, PASSWORD), Err(NetError::Config(why)) if why.to_string().contains("mail.example.org")));
    assert!(matches!(send(&elsewhere, PASSWORD, &message), Err(NetError::Config(why)) if why.to_string().contains("192.0.2.25")));
    let mut request = request(elsewhere, local_folders());
    request.outbox = vec![message];
    let result = sync(&request);
    assert_eq!(result.errors.len(), 2, "{:?}", result.errors);
    assert!(result.errors[0].starts_with("Couldn't send mail: 192.0.2.25 is set to use no encryption"), "{}", result.errors[0]);
    assert!(result.errors[1].starts_with("Couldn't check for new mail: mail.example.org is set to use no encryption"), "{}", result.errors[1]);
    assert!(result.sent.is_empty() && result.folders.is_empty());
    // Refused outright: no name was looked up, no connection waited for.
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn starttls_is_never_given_up_for_plain_text() {
    // Servers that don't offer it.
    let imap = Fake::imap(imap_world());
    let smtp = Fake::smtp(smtp_world());
    let mut strict = account(Some(&imap), Some(&smtp));
    strict.incoming.as_mut().unwrap().security = Security::StartTls;
    strict.outgoing.as_mut().unwrap().security = Security::StartTls;
    let error = test_account(&strict, PASSWORD).unwrap_err();
    assert_eq!(error, NetError::Tls { host: "127.0.0.1".into(), reason: mailcraft_i18n::said!("the server doesn't offer STARTTLS") });
    let mut request = request(strict.clone(), local_folders());
    request.outbox = vec![Message { id: 3, to: vec![Address::new("Bob", "bob@example.org")], ..Default::default() }];
    let result = sync(&request);
    assert_eq!(
        result.errors,
        [
            "Couldn't send mail: couldn't make a secure connection to 127.0.0.1: the server doesn't offer STARTTLS",
            "Couldn't check for new mail: couldn't make a secure connection to 127.0.0.1: the server doesn't offer STARTTLS"
        ]
    );

    // Servers that offer it and then don't shake hands.
    imap.world().offer_starttls = true;
    smtp.world().offer_starttls = true;
    assert!(matches!(test_account(&strict, PASSWORD), Err(NetError::Tls { .. })));
    strict.incoming = None;
    assert!(matches!(test_account(&strict, PASSWORD), Err(NetError::Tls { .. })));

    // Not once did a password or a message go out.
    assert!(!imap.world().log.iter().any(|line| line.contains("LOGIN")));
    assert!(!smtp.world().log.iter().any(|line| line.starts_with("AUTH") || line.starts_with("MAIL")));
    assert!(smtp.world().log.iter().any(|line| line == "STARTTLS"));
}

/// #2347: a message the server refuses for good (5xx, RFC 5321 §4.2.1) is said to be refused, with
/// what the server said, to be held; one it refuses for now (4xx) is not, and is tried again by
/// the next run. Neither stops the rest from going.
#[test]
fn a_message_refused_for_good_is_held_and_one_refused_for_now_is_not() {
    let smtp = Fake::smtp(SmtpWorld { after_data: "550 Attached file 'a.eml' has disallowed extension.".into(), ..smtp_world() });
    let mut request = request(account(None, Some(&smtp)), local_folders());
    request.outbox = vec![hello(), Message { id: 10, subject: "Second".into(), ..hello() }];
    let result = sync(&request);
    assert!(result.sent.is_empty());
    let why = "the server said: 550 Attached file 'a.eml' has disallowed extension.";
    assert_eq!(result.refused, [(9, why.to_string()), (10, why.to_string())]);
    assert_eq!(result.errors.len(), 2);
    assert!(
        result.errors[0].starts_with("Couldn't send 'Hello': ") && result.errors[0].ends_with("It is held in the Outbox."),
        "{:?}",
        result.errors
    );
    assert!(result.has_news(), "the mailbox is told, to hold them");
    assert_eq!(result.auth_refused, Some(false), "a refused message is no refused sign-in");
    // For now: said as before, and not held.
    smtp.world().after_data = "451 4.3.0 try again later".into();
    let result = sync(&request);
    assert!(result.refused.is_empty() && result.sent.is_empty());
    assert_eq!(result.errors[0], "Couldn't send \"Hello\": the server said: 451 4.3.0 try again later");
    // Taken: sent.
    smtp.world().after_data.clear();
    assert_eq!(sync(&request).sent, [9, 10]);
}

#[test]
fn one_message_is_sent() {
    let smtp = Fake::smtp(SmtpWorld { auth: false, ..smtp_world() });
    let account = account(None, Some(&smtp));
    let message = Message {
        to: vec![Address::new("Bob", "bob@example.org")],
        bcc: vec![Address::new("Erin", "erin@example.org")],
        subject: "Hello".into(),
        date: SENT_AT,
        ..Default::default()
    };
    assert_eq!(send(&account, PASSWORD, &message), Ok(()));
    {
        let world = smtp.world();
        assert_eq!(world.delivered.len(), 1);
        assert_eq!(world.delivered[0].recipients, ["bob@example.org", "erin@example.org"]);
        // A server that doesn't ask for a sign-in isn't given the password.
        assert!(!world.log.iter().any(|line| line.starts_with("AUTH")));
    }
    // What can't be sent is refused before any connection is made.
    assert!(matches!(send(&account, PASSWORD, &Message::default()), Err(NetError::Config(_))));
    assert_eq!(smtp.world().connections, 1);
    smtp.world().refuse = vec!["bob@example.org".into()];
    assert_eq!(send(&account, PASSWORD, &message).map_err(|e| e.to_string()), Err("the server said: bob@example.org: 550 5.1.1 no such user".into()));
    assert!(matches!(send(&Account::default(), PASSWORD, &message), Err(NetError::Config(_))));
}

#[test]
fn only_the_newest_are_downloaded_when_there_is_a_limit() {
    let imap = Fake::imap(imap_world());
    let mut request = request(account(Some(&imap), None), local_folders());
    request.max_per_folder = 2;
    let result = sync(&request);
    assert_eq!(result.errors, Vec::<String>::new());
    let inbox = &result.folders[0];
    // Read down to the oldest the limit allows.
    assert_eq!((uids(&inbox.new), inbox.uid_seen, inbox.uid_from), (vec![2, 5], 6, 2));
    // Read to its end, with an older one left out (#1884).
    assert!(inbox.complete && inbox.left_out);
    // The older one is passed over for as long as the limit stays, and with nothing newer left
    // out, the reading isn't taken as cut (#1884).
    request.folders = applied(&local_folders(), &result);
    let again = sync(&request);
    assert_eq!(again.new_count(), 0);
    assert!(delta(&again, "INBOX").complete && !delta(&again, "INBOX").left_out);
    // Raised, it lets the older one in, and nothing twice.
    request.max_per_folder = 0;
    let more = sync(&request);
    assert_eq!((more.new_count(), uids(&delta(&more, "INBOX").new), delta(&more, "INBOX").uid_seen), (1, vec![1], 6));
    assert!(!delta(&more, "INBOX").left_out);
}

#[test]
fn one_bad_mailbox_or_message_does_not_stop_the_rest() {
    let imap = Fake::imap(imap_world());
    {
        let mut world = imap.world();
        world.mailboxes.iter_mut().find(|m| m.raw == "Sent Items").unwrap().refuse_open = true;
        world.refuse_uid = Some(2);
    }
    let account = account(Some(&imap), None);
    let result = sync(&request(account.clone(), local_folders()));
    assert_eq!(
        result.errors,
        [
            "Couldn't download a message from \"INBOX\": the server said: [SERVERBUG] that can't be done",
            "Couldn't open \"Sent Items\": the server said: [NONEXISTENT] no such mailbox"
        ]
    );
    assert_eq!(remotes(&result), ["INBOX", "Entwürfe", "Projects"]);
    let inbox = &result.folders[0];
    // What did arrive is kept, and the next run starts again at the one that didn't.
    assert_eq!((uids(&inbox.new), inbox.uid_seen), (vec![1, 5], 1));
    assert_eq!(uids(&result.folders[2].new), [1]);

    imap.world().refuse_uid = None;
    let again = sync(&request(account, applied(&local_folders(), &result)));
    assert_eq!(again.errors.len(), 1);
    let inbox = &again.folders[0];
    assert_eq!((uids(&inbox.new), inbox.uid_seen), (vec![2], 6));
    assert_eq!(inbox.flags.iter().map(|f| f.uid).collect::<Vec<_>>(), [1, 5]);
}

#[test]
fn a_lost_connection_keeps_what_arrived() {
    let imap = Fake::imap(imap_world());
    imap.world().hang_up_at_uid = Some(2);
    let account = account(Some(&imap), None);
    let result = sync(&request(account.clone(), local_folders()));
    assert_eq!(result.errors, ["Couldn't download a message from \"INBOX\": connection problem: the server closed the connection"]);
    // The one that broke the connection is passed over for now (#1581): a fresh connection reads
    // the one below it, and the other folders after it.
    assert_eq!(remotes(&result), ["INBOX", "Sent Items", "Entwürfe", "Projects"]);
    assert_eq!((uids(&result.folders[0].new), result.folders[0].uid_seen, result.folders[0].failed.clone()), (vec![1, 5], 1, vec![2]));

    imap.world().hang_up_at_uid = None;
    let again = sync(&request(account, applied(&local_folders(), &result)));
    assert_eq!(again.errors, Vec::<String>::new());
    assert_eq!((uids(&again.folders[0].new), again.folders[0].uid_seen), (vec![2], 6));
    assert_eq!(again.new_count(), 1);
}

// ---- pushing what was changed here ----

/// The local folder that follows "Projects" once the first run is applied, and the one for deleted mail.
const PROJECTS: Id = 1_007;
const DELETED: Id = 103;

/// The server of [`imap_world`] with a mailbox for deleted mail, and what it can do.
fn two_way(can_move: bool, uidplus: bool) -> FakeImap {
    let mut world = imap_world();
    world.mailboxes.push(mailbox("Trash", "\\HasNoChildren \\Trash", 61, Vec::new()));
    (world.can_move, world.uidplus) = (can_move, uidplus);
    Fake::imap(world)
}

/// The folders as a first run leaves them, when nothing was changed here yet.
fn synced_folders_of(imap: &FakeImap) -> Vec<FolderState> {
    let first = sync(&request(account(Some(imap), None), local_folders()));
    assert_eq!(first.errors, Vec::<String>::new());
    applied(&local_folders(), &first)
}

/// [`synced_folders_of`] a server made by [`two_way`].
fn synced_folders(imap: &FakeImap) -> Vec<FolderState> {
    let folders = synced_folders_of(imap);
    assert_eq!(folders.iter().find(|f| f.remote == "Projects").map(|f| f.id), Some(PROJECTS));
    assert_eq!(folders.iter().find(|f| f.remote == "Trash").map(|f| f.id), Some(DELETED));
    folders
}

/// The folders once messages were moved out of `remote` or deleted there: here they have no UID in it any more.
fn without(mut folders: Vec<FolderState>, remote: &str, uids: &[u32]) -> Vec<FolderState> {
    folders.iter_mut().find(|f| f.remote == remote).unwrap().known_uids.retain(|uid| !uids.contains(uid));
    folders
}

fn pushing(imap: &FakeImap, folders: &[FolderState], ops: Vec<RemoteOp>) -> SyncRequest {
    SyncRequest { ops, ..request(account(Some(imap), None), folders.to_vec()) }
}

fn flags(folder: &str, uid: u32, read: Option<bool>, flagged: Option<bool>, answered: Option<bool>) -> RemoteOp {
    RemoteOp::Flags { folder: folder.into(), uid, read, flagged, answered }
}

fn moving(message: Id, from: &str, uid: u32, to: &str, to_folder: Id) -> RemoteOp {
    RemoteOp::Move { message, from: from.into(), uid, to: to.into(), to_folder, create: Vec::new(), message_id: String::new() }
}

fn deleting(from: &str, uid: u32) -> RemoteOp {
    RemoteOp::Delete { from: from.into(), uid }
}

fn moved(message: Id, from: &str, uid: u32, to_folder: Id, new_uid: u32, uid_validity: u32) -> Moved {
    Moved { message, from: from.into(), uid, to_folder, new_uid, uid_validity, ..Default::default() }
}

fn deleted(from: &str, uid: u32) -> Deleted {
    Deleted { from: from.into(), uid }
}

/// The messages of a server mailbox: UID and flags.
fn on_server(imap: &FakeImap, raw: &str) -> Vec<(u32, String)> {
    imap.world().mailbox(raw).messages.iter().map(|m| (m.uid, m.flags.clone())).collect()
}

fn server_uids(imap: &FakeImap, raw: &str) -> Vec<u32> {
    imap.world().mailbox(raw).uids()
}

/// How many commands the server got with `text` in them.
fn sent(imap: &FakeImap, text: &str) -> usize {
    imap.world().sent(text)
}

fn delta<'a>(result: &'a SyncResult, remote: &str) -> &'a mailcraft_model::sync::FolderDelta {
    result.folders.iter().find(|f| f.remote == remote).unwrap()
}

/// The commands that change something on the server, without their tags.
fn changes(imap: &FakeImap) -> Vec<String> {
    let changing = ["STORE", "MOVE", "COPY", "EXPUNGE", "CREATE", "SUBSCRIBE", "APPEND", "DELETE", "RENAME", "CLOSE"];
    let world = imap.world();
    let commands = world.log.iter().filter_map(|line| line.split_once(' ').map(|(_, command)| command.to_string()));
    commands.filter(|command| changing.iter().any(|word| command.split(' ').take(2).any(|w| w == *word))).collect()
}

/// Nothing was ever sent that takes messages another program marked as deleted.
fn never_swept(imap: &FakeImap) -> bool {
    !imap.world().log.iter().any(|line| line.ends_with(" EXPUNGE") || line.ends_with(" CLOSE"))
}

#[test]
fn flags_changed_here_are_pushed_and_no_others_touched() {
    let imap = two_way(true, true);
    let folders = synced_folders(&imap);
    let downloaded = downloads(&imap);
    let ops = vec![
        flags("INBOX", 1, Some(false), Some(true), None),
        flags("INBOX", 2, Some(true), None, Some(false)),
        flags("INBOX", 5, Some(true), None, None),
        flags("Projects", 1, None, Some(true), Some(true)),
    ];
    let result = sync(&pushing(&imap, &folders, ops));
    assert_eq!(result.errors, Vec::<String>::new());
    let pushed = |folder: &str, uid, read, flagged, answered| FlagsPushed { folder: folder.into(), uid, read, flagged, answered };
    assert_eq!(
        result.flagged,
        [
            pushed("INBOX", 1, Some(false), Some(true), None),
            pushed("INBOX", 2, Some(true), None, Some(false)),
            pushed("INBOX", 5, Some(true), None, None),
            pushed("Projects", 1, None, Some(true), Some(true)),
        ]
    );
    assert!(result.moved.is_empty() && result.deleted.is_empty() && result.created.is_empty());
    // Each flag that was named is as asked; every other one is as it was, also on the message
    // another program marked as deleted.
    assert_eq!(
        on_server(&imap, "INBOX"),
        [(1, "\\Flagged".into()), (2, "\\Flagged \\Seen".into()), (5, "\\Draft $Forwarded \\Seen".into()), (6, "\\Deleted".into())]
    );
    assert_eq!(on_server(&imap, "Projects"), [(1, "\\Flagged \\Answered".into())]);
    // One command per flag and direction, for all the messages that need it.
    assert_eq!(
        changes(&imap),
        [
            "UID STORE 1 -FLAGS.SILENT (\\Seen)",
            "UID STORE 1 +FLAGS.SILENT (\\Flagged)",
            "UID STORE 2,5 +FLAGS.SILENT (\\Seen)",
            "UID STORE 2 -FLAGS.SILENT (\\Answered)",
            "UID STORE 1 +FLAGS.SILENT (\\Flagged)",
            "UID STORE 1 +FLAGS.SILENT (\\Answered)",
        ]
    );
    // What is read afterwards shows it.
    assert_eq!(
        delta(&result, "INBOX").flags,
        [
            RemoteFlags { uid: 1, read: false, flagged: true, answered: false, draft: false },
            RemoteFlags { uid: 2, read: true, flagged: true, answered: false, draft: false },
            RemoteFlags { uid: 5, read: true, flagged: false, answered: false, draft: true },
        ]
    );
    assert_eq!((result.new_count(), downloads(&imap)), (0, downloaded));
    // The next run has nothing to push and finds everything as it left it.
    let again = sync(&pushing(&imap, &applied(&folders, &result), Vec::new()));
    assert_eq!((again.errors.len(), again.pushed_count(), changes(&imap).len()), (0, 0, 6));
    assert_eq!(delta(&again, "INBOX").flags, delta(&result, "INBOX").flags);
}

#[test]
fn without_move_a_message_is_copied_and_the_original_marked() {
    // Neither MOVE nor UIDPLUS: the original can only be marked as deleted.
    let imap = two_way(false, false);
    let folders = without(synced_folders(&imap), "INBOX", &[1]);
    let result = sync(&pushing(&imap, &folders, vec![moving(901, "INBOX", 1, "Projects", PROJECTS)]));
    assert_eq!(result.errors, Vec::<String>::new());
    assert_eq!(result.moved, [Moved { original_left: true, ..moved(901, "INBOX", 1, PROJECTS, 0, 0) }]);
    assert_eq!(result.originals_gone, [deleted("INBOX", 1)]);
    assert_eq!(changes(&imap), ["UID COPY 1 \"Projects\"", "UID STORE 1 +FLAGS.SILENT (\\Deleted)"]);
    assert!(never_swept(&imap));
    let marked = |imap: &FakeImap| on_server(imap, "INBOX").iter().map(|(uid, flags)| (*uid, flags.contains("\\Deleted"))).collect::<Vec<_>>();
    assert_eq!(marked(&imap), [(1, true), (2, false), (5, false), (6, true)]);
    assert_eq!(server_uids(&imap, "Projects"), [1, 2]);
    // The marked original is as good as gone, and the copy comes down to be matched.
    assert!(delta(&result, "INBOX").flags.iter().all(|f| f.uid != 1));
    assert_eq!(delta(&result, "Projects").new.iter().map(|m| (m.uid, m.message_id.as_str())).collect::<Vec<_>>(), [(2, "one@example.org")]);
    let again = sync(&pushing(&imap, &applied(&folders, &result), Vec::new()));
    assert_eq!((again.errors.len(), again.new_count(), again.pushed_count()), (0, 0, 0));
    assert!(again.folders.iter().all(|f| f.removed.is_empty()));

    // UIDPLUS without MOVE: the copy says where it is, and the original alone is removed. The
    // message another program marked as deleted stays for that program to deal with.
    let imap = two_way(false, true);
    let folders = without(synced_folders(&imap), "INBOX", &[1, 2]);
    let downloaded = downloads(&imap);
    let ops = vec![moving(901, "INBOX", 1, "Projects", PROJECTS), moving(902, "INBOX", 2, "Projects", PROJECTS)];
    let result = sync(&pushing(&imap, &folders, ops));
    assert_eq!(result.errors, Vec::<String>::new());
    let copied = |message, uid, new_uid| Moved { original_left: true, ..moved(message, "INBOX", uid, PROJECTS, new_uid, 31) };
    assert_eq!(result.moved, [copied(901, 1, 2), copied(902, 2, 3)]);
    assert_eq!(result.originals_gone, [deleted("INBOX", 1), deleted("INBOX", 2)]);
    assert_eq!(changes(&imap), ["UID COPY 1:2 \"Projects\"", "UID STORE 1:2 +FLAGS.SILENT (\\Deleted)", "UID EXPUNGE 1:2"]);
    assert!(never_swept(&imap));
    assert_eq!(on_server(&imap, "INBOX"), [(5, "\\Draft $Forwarded".into()), (6, "\\Deleted".into())]);
    assert_eq!(server_uids(&imap, "Projects"), [1, 2, 3]);
    assert_eq!((result.new_count(), downloads(&imap)), (0, downloaded));
}

#[test]
fn a_deletion_takes_the_deleted_message_and_no_other() {
    let imap = two_way(true, true);
    let folders = without(synced_folders(&imap), "INBOX", &[2]);
    let result = sync(&pushing(&imap, &folders, vec![deleting("INBOX", 2)]));
    assert_eq!(result.errors, Vec::<String>::new());
    assert_eq!(result.deleted, [deleted("INBOX", 2)]);
    assert_eq!(changes(&imap), ["UID STORE 2 +FLAGS.SILENT (\\Deleted)", "UID EXPUNGE 2"]);
    // The one another program marked stays for that program to remove.
    assert_eq!(on_server(&imap, "INBOX"), [(1, "\\Seen".into()), (5, "\\Draft $Forwarded".into()), (6, "\\Deleted".into())]);
    assert!(never_swept(&imap));
    assert!(delta(&result, "INBOX").removed.is_empty());

    // A server that can't remove one message keeps it marked: no mail program shows it, and
    // the sweep that would take other programs' deletions is not sent.
    let imap = two_way(true, false);
    let folders = without(synced_folders(&imap), "INBOX", &[2]);
    let result = sync(&pushing(&imap, &folders, vec![deleting("INBOX", 2)]));
    assert_eq!((result.errors.len(), result.deleted.as_slice()), (0, &[deleted("INBOX", 2)][..]));
    assert_eq!(changes(&imap), ["UID STORE 2 +FLAGS.SILENT (\\Deleted)"]);
    let marked: Vec<(u32, bool)> = on_server(&imap, "INBOX").iter().map(|(uid, flags)| (*uid, flags.contains("\\Deleted"))).collect();
    assert_eq!(marked, [(1, false), (2, true), (5, false), (6, true)]);
    assert!(delta(&result, "INBOX").flags.iter().all(|f| f.uid != 2));
}

/// The local Archive folder of [`local_folders`].
const ARCHIVE: Id = 104;

/// A Gmail account (as Google describes it for IMAP): labels as mailboxes, and every message that
/// is not in the trash also in all mail, which has one message archived already.
fn gmail() -> FakeImap {
    let inbox = vec![message(1, "\\Seen", "One"), message(2, "", "Two"), message(3, "", "Three")];
    let mut all = inbox.clone();
    all.push(message(4, "\\Seen", "Archived before"));
    Fake::imap(ImapWorld {
        user: "ada".into(),
        password: PASSWORD.into(),
        mailboxes: vec![
            mailbox("INBOX", "\\HasNoChildren", 11, inbox),
            mailbox("[Gmail]", "\\Noselect \\HasChildren", 0, Vec::new()),
            mailbox("[Gmail]/All Mail", "\\HasNoChildren \\All", 51, all),
            mailbox("[Gmail]/Sent Mail", "\\HasNoChildren \\Sent", 21, Vec::new()),
            mailbox("[Gmail]/Trash", "\\HasNoChildren \\Trash", 61, Vec::new()),
        ],
        can_move: true,
        uidplus: true,
        gmail: true,
        ..Default::default()
    })
}

fn archiving(message: Id, uid: u32, create: &str) -> RemoteOp {
    RemoteOp::Move {
        message,
        from: "INBOX".into(),
        uid,
        to: String::new(),
        to_folder: ARCHIVE,
        create: vec![create.into()],
        message_id: String::new(),
    }
}

#[test]
fn archiving_at_gmail_takes_the_inbox_label_away_and_makes_none() {
    let imap = gmail();
    let folders = without(synced_folders_of(&imap), "INBOX", &[1]);
    // All mail is no folder here: nothing follows it, and nothing came down from it.
    assert!(folders.iter().all(|f| !f.remote.contains("All Mail")));
    assert_eq!(folders.iter().find(|f| f.id == ARCHIVE).map(|f| f.remote.as_str()), Some(""));
    let downloaded = downloads(&imap);
    let result = sync(&pushing(&imap, &folders, vec![archiving(901, 1, "Archive")]));
    assert_eq!(result.errors, Vec::<String>::new());
    // Out of the Inbox, and in all mail once, under the UID it has there; no label was made.
    assert_eq!(changes(&imap), ["UID MOVE 1 \"[Gmail]/All Mail\""]);
    assert_eq!(sent(&imap, "CREATE") + sent(&imap, "SUBSCRIBE"), 0);
    assert_eq!(server_uids(&imap, "INBOX"), [2, 3]);
    assert_eq!(server_uids(&imap, "[Gmail]/All Mail"), [1, 2, 3, 4]);
    // The Archive folder follows all mail from now on; the message has its UID there.
    assert_eq!(result.created, [Created { folder: ARCHIVE, remote: "[Gmail]/All Mail".into() }]);
    assert_eq!(result.moved, [moved(901, "INBOX", 1, ARCHIVE, 1, 51)]);
    assert!(remotes(&result).iter().all(|remote| !remote.contains("All Mail")));
    assert_eq!((result.new_count(), downloads(&imap)), (0, downloaded));

    // The next runs read the other mailboxes, never all mail, and archive into it by its name.
    let mut folders = applied(&folders, &result);
    folders.iter_mut().find(|f| f.id == ARCHIVE).unwrap().uid_validity = 51;
    for _ in 0..2 {
        let again = sync(&pushing(&imap, &folders, Vec::new()));
        assert_eq!((again.errors.len(), again.new_count(), again.pushed_count(), downloads(&imap)), (0, 0, 0, downloaded));
        assert!(remotes(&again).iter().all(|remote| !remote.contains("All Mail")));
        assert!(again.folders.iter().all(|f| f.removed.is_empty()));
    }
    let folders = without(folders, "INBOX", &[2]);
    let result = sync(&pushing(&imap, &folders, vec![moving(902, "INBOX", 2, "[Gmail]/All Mail", ARCHIVE)]));
    assert_eq!((result.errors.len(), result.created.len()), (0, 0));
    assert_eq!(result.moved, [moved(902, "INBOX", 2, ARCHIVE, 2, 51)]);
    assert_eq!(server_uids(&imap, "INBOX"), [3]);
    assert_eq!(server_uids(&imap, "[Gmail]/All Mail"), [1, 2, 3, 4]);

    // Back to the Inbox: the label is added again, and the message is still in all mail.
    let result = sync(&pushing(
        &imap,
        &folders,
        vec![RemoteOp::Move {
            message: 901,
            from: "[Gmail]/All Mail".into(),
            uid: 1,
            to: "INBOX".into(),
            to_folder: 100,
            create: Vec::new(),
            message_id: String::new(),
        }],
    ));
    assert_eq!(result.errors, Vec::<String>::new());
    assert_eq!(result.moved, [moved(901, "[Gmail]/All Mail", 1, 100, 4, 11)]);
    assert_eq!(server_uids(&imap, "INBOX"), [3, 4]);
    assert_eq!(server_uids(&imap, "[Gmail]/All Mail"), [1, 2, 3, 4]);
    assert_eq!(sent(&imap, "CREATE"), 0);
}

#[test]
fn deleting_for_good_at_gmail_goes_through_the_trash() {
    let imap = gmail();
    let mut folders = without(synced_folders_of(&imap), "INBOX", &[2]);
    // One archived before, which this folder follows all mail for.
    let archive = folders.iter_mut().find(|f| f.id == ARCHIVE).unwrap();
    (archive.remote, archive.uid_validity, archive.known_uids) = ("[Gmail]/All Mail".into(), 51, vec![4]);
    let folders = without(folders, "[Gmail]/All Mail", &[4]);
    let result = sync(&pushing(&imap, &folders, vec![deleting("INBOX", 2), deleting("[Gmail]/All Mail", 4)]));
    assert_eq!(result.errors, Vec::<String>::new());
    assert_eq!(result.deleted, [deleted("INBOX", 2), deleted("[Gmail]/All Mail", 4)]);
    assert_eq!(
        changes(&imap),
        [
            "UID MOVE 2 \"[Gmail]/Trash\"",
            "UID STORE 1 +FLAGS.SILENT (\\Deleted)",
            "UID EXPUNGE 1",
            "UID MOVE 4 \"[Gmail]/Trash\"",
            "UID STORE 2 +FLAGS.SILENT (\\Deleted)",
            "UID EXPUNGE 2",
        ]
    );
    // Gone from every label, from all mail and from the trash.
    assert_eq!(server_uids(&imap, "INBOX"), [1, 3]);
    assert_eq!(server_uids(&imap, "[Gmail]/All Mail"), [1, 3]);
    assert!(server_uids(&imap, "[Gmail]/Trash").is_empty());
    assert!(never_swept(&imap));
    // Nothing comes down for it.
    let downloaded = downloads(&imap);
    let again = sync(&pushing(&imap, &applied(&folders, &result), Vec::new()));
    assert_eq!((again.errors.len(), again.new_count(), downloads(&imap)), (0, 0, downloaded));

    // What is in the trash already is deleted there, as at any server.
    let imap = gmail();
    imap.world().mailbox("[Gmail]/Trash").messages.push(message(1, "", "Thrown away"));
    let folders = without(synced_folders_of(&imap), "[Gmail]/Trash", &[1]);
    let result = sync(&pushing(&imap, &folders, vec![deleting("[Gmail]/Trash", 1)]));
    assert_eq!((result.errors.len(), result.deleted.as_slice()), (0, &[deleted("[Gmail]/Trash", 1)][..]));
    assert_eq!(changes(&imap), ["UID STORE 1 +FLAGS.SILENT (\\Deleted)", "UID EXPUNGE 1"]);
}

#[test]
fn nothing_is_pushed_into_a_mailbox_that_was_made_anew() {
    let imap = two_way(true, true);
    let folders = without(synced_folders(&imap), "INBOX", &[1]);
    {
        let mut world = imap.world();
        let inbox = inbox(&mut world);
        inbox.uid_validity = 12;
        inbox.messages = vec![message(1, "", "Another one"), message(2, "", "Another two")];
    }
    // The UIDs meant other messages when these were asked for.
    let ops = || vec![flags("INBOX", 2, Some(true), None, None), moving(901, "INBOX", 1, "Projects", PROJECTS), deleting("INBOX", 2)];
    let result = sync(&pushing(&imap, &folders, ops()));
    assert_eq!(result.errors, Vec::<String>::new());
    assert_eq!(result.pushed_count(), 0);
    assert!(changes(&imap).is_empty());
    assert_eq!(on_server(&imap, "INBOX"), [(1, String::new()), (2, String::new())]);
    assert_eq!(server_uids(&imap, "Projects"), [1]);
    // The download says so: everything from the old life goes, what is there now is new.
    let inbox_delta = delta(&result, "INBOX");
    assert_eq!((inbox_delta.uid_validity, inbox_delta.removed.as_slice(), inbox_delta.new.len()), (12, &[2, 5][..], 2));

    // Nor into one whose UIDs were never learned here.
    let imap = two_way(true, true);
    let mut folders = synced_folders(&imap);
    folders.iter_mut().find(|f| f.remote == "INBOX").unwrap().uid_validity = 0;
    let result = sync(&pushing(&imap, &folders, ops()));
    assert_eq!((result.errors.len(), result.pushed_count()), (0, 0));
    assert!(changes(&imap).is_empty());
    // Nor into one no folder here follows at all.
    let ops = vec![deleting("[Gmail]/All Mail", 1), flags("[Gmail]/All Mail", 1, Some(true), None, None)];
    let result = sync(&pushing(&imap, &synced_folders(&imap), ops));
    assert!(result.pushed_count() == 0 && changes(&imap).is_empty(), "{result:?}");
    assert_eq!(server_uids(&imap, "[Gmail]/All Mail"), [1]);
}

// ---- an answer in pieces ----

/// A run's answer piece by piece, as a host that shows mail while it arrives is handed it.
fn pieces(request: &SyncRequest, limits: Limits) -> Vec<SyncResult> {
    let mut all = Vec::new();
    sync_as(request, limits, Host::default(), &AtomicBool::new(false), &mut |piece| all.push(piece));
    all
}

/// A run's answer in one, from a server of which its name tells this much.
fn whole(request: &SyncRequest, limits: Limits, host: Host) -> SyncResult {
    let mut whole = SyncResult::default();
    sync_as(request, limits, host, &AtomicBool::new(false), &mut |piece| whole.absorb(piece));
    whole
}

/// Limits under which a mailbox's new messages come so many to a piece, however long they take.
fn batches_of(messages: usize) -> Limits {
    Limits { batch_messages: messages, batch_bytes: usize::MAX, batch_wait: Duration::MAX, ..Limits::in_pieces() }
}

/// A mailbox worth watching arrive: a few hundred messages over several folders.
fn large_world() -> ImapWorld {
    let many =
        |name: &str, count: u32| (1..=count).map(|uid| message(uid, if uid % 3 == 0 { "\\Seen" } else { "" }, &format!("{name} {uid}"))).collect();
    ImapWorld {
        user: "ada".into(),
        password: PASSWORD.into(),
        mailboxes: vec![
            mailbox("Projects", "\\HasNoChildren", 31, many("Project", 25)),
            mailbox("Archive", "\\HasNoChildren \\Archive", 71, many("Filed", 40)),
            mailbox("INBOX", "\\HasNoChildren", 11, many("Mail", 230)),
            mailbox("Sent Items", "\\HasNoChildren \\Sent", 21, many("Sent", 60)),
            mailbox("Drafts", "\\HasNoChildren \\Drafts", 41, Vec::new()),
        ],
        ..Default::default()
    }
}

/// A mailbox as the engine keeps one, as far as a run can tell: its folders, and its mail by
/// server mailbox and UID.
#[derive(Clone)]
struct Kept {
    folders: Vec<FolderState>,
    mail: BTreeMap<String, BTreeMap<u32, String>>,
}

impl Kept {
    fn new() -> Kept {
        Kept { folders: local_folders(), mail: BTreeMap::new() }
    }

    /// Take a piece in. Nothing comes that is here already.
    fn take(&mut self, piece: &SyncResult) {
        for delta in &piece.folders {
            let here = self.mail.entry(delta.remote.clone()).or_default();
            here.retain(|uid, _| !delta.removed.contains(uid));
            for m in &delta.new {
                assert!(here.insert(m.uid, m.subject.clone()).is_none(), "{} came into {} twice", m.uid, delta.remote);
            }
        }
        self.folders = applied(&self.folders, piece);
    }

    /// The mail, without the mailboxes that have none.
    fn mail(&self) -> BTreeMap<String, BTreeMap<u32, String>> {
        self.mail.iter().filter(|(_, mail)| !mail.is_empty()).map(|(remote, mail)| (remote.clone(), mail.clone())).collect()
    }

    fn count(&self) -> usize {
        self.mail.values().map(BTreeMap::len).sum()
    }
}

/// What the server has for a mail program to show in the mailboxes named (as they are written
/// there, and as they are known here): UID and subject.
fn served(imap: &FakeImap, mailboxes: &[(&str, &str)]) -> BTreeMap<String, BTreeMap<u32, String>> {
    let mut world = imap.world();
    let mut all = BTreeMap::new();
    for (raw, remote) in mailboxes {
        let subject = |m: &FakeMessage| String::from_utf8_lossy(&m.body).lines().find_map(|line| line.strip_prefix("Subject: ").map(str::to_string));
        let mail: BTreeMap<u32, String> =
            world.mailbox(raw).messages.iter().filter(|m| !m.has("\\Deleted")).map(|m| (m.uid, subject(m).unwrap())).collect();
        if !mail.is_empty() {
            all.insert(remote.to_string(), mail);
        }
    }
    all
}

const LARGE: [(&str, &str); 5] =
    [("INBOX", "INBOX"), ("Sent Items", "Sent Items"), ("Drafts", "Drafts"), ("Archive", "Archive"), ("Projects", "Projects")];

#[test]
fn whatever_part_of_a_run_is_taken_in_the_next_run_brings_the_rest() {
    let imap = Fake::imap(large_world());
    let ada = account(Some(&imap), None);
    // With every message wanted, and with the hundred newest of a mailbox.
    for limit in [0, 100] {
        let asking = |folders: Vec<FolderState>| SyncRequest { max_per_folder: limit, ..request(ada.clone(), folders) };
        let all = pieces(&asking(local_folders()), batches_of(40));
        // What a run leaves that is taken in to the end.
        let mut through = Kept::new();
        all.iter().for_each(|piece| through.take(piece));
        let mut expected = served(&imap, &LARGE);
        if limit != 0 {
            expected.get_mut("INBOX").unwrap().retain(|uid, _| *uid > 130);
        }
        assert_eq!(through.mail(), expected);
        for taken in 0..=all.len() {
            // The first pieces are taken in, and then nobody is there for the others.
            let mut here = Kept::new();
            all[..taken].iter().for_each(|piece| here.take(piece));
            let (had, asked_before) = (here.count(), downloads(&imap));
            // The next run asks for what is missing and for nothing else, and nothing comes twice.
            let rest = pieces(&asking(here.folders.clone()), batches_of(40));
            assert!(rest.iter().all(|piece| piece.errors.is_empty()), "after {taken} pieces");
            rest.iter().for_each(|piece| here.take(piece));
            assert_eq!(here.mail(), expected, "after {taken} of {} pieces, limit {limit}", all.len());
            assert_eq!(downloads(&imap) - asked_before, through.count() - had, "after {taken} pieces, limit {limit}");
            // Then all is as a run that went through left it: another one finds nothing to do.
            assert_eq!(
                here.folders.iter().map(|f| (&f.remote, f.uid_seen)).collect::<Vec<_>>(),
                through.folders.iter().map(|f| (&f.remote, f.uid_seen)).collect::<Vec<_>>()
            );
            let quiet = sync(&asking(here.folders.clone()));
            assert_eq!(
                (quiet.errors.len(), quiet.new_count(), quiet.folders.iter().map(|f| f.removed.len()).sum::<usize>()),
                (0, 0, 0),
                "after {taken} pieces"
            );
        }
    }
}

#[test]
fn a_server_that_answers_nonsense_breaks_nothing() {
    let honest: [(&str, &str); 4] = [("INBOX", "INBOX"), ("Sent Items", "Sent Items"), ("Entw&APw-rfe", "Entwürfe"), ("Projects", "Projects")];
    let cases: [(&str, &str, &[&str]); 12] = [
        // A mailbox's listing with no message in it that could be one.
        (
            "UID FETCH 1:* (UID FLAGS)",
            "* 1 FETCH (UID 0 FLAGS ())\r\n* x FETCH (UID)\r\n* 2 FETCH (FLAGS (\\Seen))\r\n* 3 FETCH (UID 99999999999 FLAGS ())\r\n* 4 FETCH\r\n{tag} OK done\r\n",
            &["Couldn't read \"INBOX\": the server listed none of its 4 messages"],
        ),
        // A message announced as larger than any message is.
        (
            "BODY.PEEK[]",
            "* 1 FETCH (UID 5 BODY[] {99999999999}\r\nxxxx",
            &["Couldn't download a message from \"INBOX\": unexpected server response: the server sent 99999999999 bytes"],
        ),
        // Another message than the one asked for, every time.
        ("BODY.PEEK[]", "* 1 FETCH (UID 99 BODY[] {2}\r\nhi)\r\n{tag} OK done\r\n", &["The server didn't hand over 3 messages of \"INBOX\""]),
        // The message, and then more of the same without end.
        (
            "BODY.PEEK[]",
            "* 1 FETCH (UID 5 BODY[] {2}\r\nhi (((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((\r\n{tag} OK done\r\n",
            &["Couldn't download a message from \"INBOX\": unexpected server response: the server's response is nested too deeply"],
        ),
        // A list of folders that are none, with names no folder has.
        (
            "LIST",
            "* LIST (\\HasNoChildren) \"/\" \"\"\r\n* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" \"inbox\"\r\n* LIST (\\Noselect) NIL \"No\\\"where\"\r\n* LIST junk\r\n* LIST (\\HasNoChildren) \"/\" {5}\r\nGhost\r\n* LIST (\\HasNoChildren) \"/\" \"a\u{7}\tb\"\r\n{tag} OK done\r\n",
            &["Couldn't open \"INBOX\": the server said: [NONEXISTENT] no such mailbox", "Couldn't open \"Ghost\"", "Couldn't open \"ab\""],
        ),
        (
            "LIST",
            "* LIST (\\HasNoChildren) \"/\" {99999999999}\r\n",
            &["Couldn't read the list of folders: unexpected server response: the server sent 99999999999 bytes"],
        ),
        // A mailbox that says impossible things about itself.
        (
            "EXAMINE",
            "* 4294967295 EXISTS\r\n* OK [UIDVALIDITY 0] none\r\n* OK [UIDNEXT 99999999999] next\r\n{tag} OK [READ-ONLY] done\r\n",
            &["Couldn't read \"INBOX\": the server listed none of its 4294967295 messages"],
        ),
        // An answer to a command that wasn't sent, a goodbye in the middle, text that is no answer.
        (
            "UID FETCH 1:* (UID FLAGS)",
            "{tag}9 OK done\r\n",
            &["Couldn't read \"INBOX\": unexpected server response: the server answered a command that wasn't sent"],
        ),
        // (The fork: a goodbye over the sizes is a fresh connection, and the mail comes without
        // them, so nothing is left to tell; upstream stopped the folder there.)
        ("RFC822.SIZE", "* BYE going down\r\n", &[]),
        (
            "EXAMINE",
            "220 mail.example.org ESMTP\r\n",
            &["Couldn't open \"INBOX\": unexpected server response: \"220 mail.example.org ESMTP\" is not an IMAP response"],
        ),
        // Sizes that are none: the messages come all the same, a header for the "large" ones.
        (
            "RFC822.SIZE",
            "* 1 FETCH (UID 1 RFC822.SIZE 99999999999)\r\n* 2 FETCH (UID 2 RFC822.SIZE -5)\r\n* 3 FETCH (UID 5 RFC822.SIZE 18446744073709551615)\r\n* 4 FETCH (UID 77 RFC822.SIZE 1)\r\n{tag} OK done\r\n",
            &[],
        ),
        // A password that is thrown back at the client.
        (
            "EXAMINE \"Sent Items\"",
            "{tag} NO no mailbox for the one with hunter2\r\n",
            &["Couldn't open \"Sent Items\": the server said: no mailbox for the one with ***"],
        ),
    ];
    for (at, answer, said) in cases {
        let imap = Fake::imap(imap_world());
        imap.world().answers = vec![(at.to_string(), answer.to_string())];
        let ada = account(Some(&imap), None);
        let started = Instant::now();
        let quick = Limits { patience: Patience { io: Duration::from_secs(5), ..Patience::default() }, ..batches_of(2) };
        let all = pieces(&request(ada.clone(), local_folders()), quick);
        assert!(started.elapsed() < Duration::from_secs(4), "{at}: {:?}", started.elapsed());
        // What there is to tell is told in a line a person can read, without the password.
        let errors: Vec<&String> = all.iter().flat_map(|piece| &piece.errors).collect();
        assert!(errors.iter().all(|line| line.len() < 600 && !line.chars().any(char::is_control) && !line.contains(PASSWORD)), "{at}: {errors:?}");
        for (line, start) in errors.iter().zip(said) {
            assert!(line.starts_with(start), "{at}: {errors:?}");
        }
        assert!(errors.len() >= said.len() && (said.is_empty() == errors.is_empty()), "{at}: {errors:?}");
        // Whatever of it is taken in, an honest answer afterwards puts everything right:
        // nothing is missing, nothing is there twice.
        for taken in [all.len(), all.len() / 2] {
            let mut here = Kept::new();
            all[..taken].iter().for_each(|piece| here.take(piece));
            imap.world().answers.clear();
            let after = sync(&request(ada.clone(), here.folders.clone()));
            assert_eq!(after.errors, Vec::<String>::new(), "{at}");
            here.take(&after);
            assert_eq!(here.mail(), served(&imap, &honest), "{at}");
            imap.world().answers = vec![(at.to_string(), answer.to_string())];
        }
    }
}

#[path = "gmail_sync_tests.rs"]
mod gmail_sync;

#[path = "gmail_labels_sync_tests.rs"]
mod gmail_labels_sync;

#[path = "protected_sync_tests.rs"]
mod protected_sync;

#[path = "imap_folders_tests.rs"]
mod imap_folders;

/// An Encrypted message as the host hands it to a run: its body, and for each Bcc recipient a
/// message of their own (#30 part 7), made here from a different body each.
pub(crate) fn encrypted_for_bcc() -> Message {
    use mailcraft_model::encrypting::{BlindCopy, EncryptTo, Encryption};
    let to = |a: &str| vec![Address::new("", a)];
    let body = |der: &[u8]| mailcraft_model::Original::new(mailcraft_mime::smime_enveloped(der).unwrap()).unwrap();
    Message {
        id: 601,
        message_id: "rota@example.org".into(),
        from: Address::new("Ada", "ada@example.org"),
        to: to("bob@example.org"),
        cc: to("carol@example.org"),
        bcc: to("erin@example.org"),
        subject: "Rota".into(),
        date: SENT_AT,
        encrypt: Some(true),
        encrypt_with: Some(Encryption {
            format: mailcraft_model::digital_signature::SignatureFormat::Smime,
            recipients: vec![EncryptTo {
                address: "bob@example.org".into(),
                fingerprint: "AB".into(),
                key: std::sync::Arc::new(vec![1]),
                own: false,
            }],
            own_address: "ada@example.org".into(),
        }),
        original: Some(body(&[0x30, 0x03, 0x02, 0x01, 0xAA])),
        blind_copies: vec![BlindCopy { address: "erin@example.org".into(), original: body(&[0x30, 0x03, 0x02, 0x01, 0xBB]) }],
        ..Default::default()
    }
}

#[test]
fn an_encrypted_message_goes_to_its_bcc_recipients_in_messages_of_their_own() {
    let smtp = Fake::smtp(smtp_world());
    let mut request = request(account(None, Some(&smtp)), local_folders());
    request.outbox = vec![encrypted_for_bcc()];
    let result = sync(&request);
    assert_eq!(result.sent, [601], "{:?}", result.errors);
    let world = smtp.world();
    assert_eq!(world.delivered.len(), 2);
    // Theirs first, to them alone, and with the body made for them; the others' last, without them.
    assert_eq!(world.delivered[0].recipients, ["erin@example.org"]);
    assert_eq!(world.delivered[1].recipients, ["bob@example.org", "carol@example.org"]);
    let encoded = |der: &[u8]| String::from_utf8(mailcraft_mime::smime_enveloped(der).unwrap()).unwrap();
    let body_of = |data: &str| data.split("\r\n\r\n").nth(1).unwrap_or_default().trim().to_string();
    let (theirs, main) = (body_of(&world.delivered[0].data), body_of(&world.delivered[1].data));
    assert_eq!(theirs, body_of(&encoded(&[0x30, 0x03, 0x02, 0x01, 0xBB])));
    assert_eq!(main, body_of(&encoded(&[0x30, 0x03, 0x02, 0x01, 0xAA])));
    assert_ne!(theirs, main);
    // Nobody's copy says who was Bcc'd.
    for delivered in &world.delivered {
        assert!(!delivered.data.to_lowercase().contains("bcc"), "{}", delivered.data);
    }
}

#[test]
fn a_message_that_stops_after_the_bcc_copies_is_not_sent_and_remembers_them() {
    let mut world = smtp_world();
    world.refuse = vec!["bob@example.org".into(), "carol@example.org".into()];
    let smtp = Fake::smtp(world);
    let mut request = request(account(None, Some(&smtp)), local_folders());
    request.outbox = vec![encrypted_for_bcc()];
    let result = sync(&request);
    assert!(result.sent.is_empty(), "{:?}", result.sent);
    assert_eq!(result.blind_sent, [(601, vec!["erin@example.org".to_string()])], "{:?}", result.errors);
    assert_eq!(smtp.world().delivered.len(), 1, "Erin's went");
    assert!(result.errors.iter().all(|line| !line.contains("delivery receipt")), "{:?}", result.errors);
}

// (Sending from an account's other addresses, #797: its own file, with these helpers.)
#[path = "sender_address_tests.rs"]
mod sender_address_tests;
// (What the client calls itself in EHLO, #1885: its own file, with these helpers.)
#[path = "ehlo_tests.rs"]
mod ehlo_tests;

#[test]
fn a_copied_original_the_server_wont_delete_is_said_to_be_left() {
    let imap = two_way(false, true);
    imap.world().refuse = vec!["UID STORE".into()];
    let folders = without(synced_folders(&imap), "INBOX", &[1]);
    let result = sync(&pushing(&imap, &folders, vec![moving(901, "INBOX", 1, "Projects", PROJECTS)]));
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
    assert_eq!(result.moved, [Moved { original_left: true, ..moved(901, "INBOX", 1, PROJECTS, 2, 31) }]);
    assert_eq!((&result.originals_gone[..], &result.delete_refused[..]), (&[][..], &[deleted("INBOX", 1)][..]));

    // The connection lost there is no refusal, and the next run is asked to delete it. That may be
    // refused then; else it does, and the message was copied once.
    imap.world().refuse.clear();
    let imap = two_way(false, true);
    imap.world().hang_up_on = Some("UID STORE".into());
    let folders = without(synced_folders(&imap), "INBOX", &[1]);
    let result = sync(&pushing(&imap, &folders, vec![moving(901, "INBOX", 1, "Projects", PROJECTS)]));
    assert_eq!((result.moved.len(), result.originals_gone.len(), result.delete_refused.len()), (1, 0, 0));
    imap.world().hang_up_on = None;
    imap.world().refuse = vec!["UID STORE".into()];
    let again = sync(&pushing(&imap, &applied(&folders, &result), vec![deleting("INBOX", 1)]));
    assert_eq!((again.errors.len(), again.deleted, again.delete_refused), (1, vec![], vec![deleted("INBOX", 1)]));
    imap.world().refuse.clear();
    let again = sync(&pushing(&imap, &applied(&folders, &result), vec![deleting("INBOX", 1)]));
    assert_eq!((again.errors.len(), again.deleted), (0, vec![deleted("INBOX", 1)]));
    assert_eq!((sent(&imap, "UID COPY"), server_uids(&imap, "Projects")), (1, vec![1, 2]));
    assert!(!server_uids(&imap, "INBOX").contains(&1));
}

#[path = "big_move_tests.rs"]
mod big_move;
