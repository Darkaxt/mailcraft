// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A mailbox opened from a file is unconfirmed until the owner confirms its servers (C1 PR-c).

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};

use mailcraft_engine::Session;
use mailcraft_model::sync::{SyncRequest, SyncResult};
use serde_json::json;

use super::*;
use crate::Services;

const NOW: i64 = 1_791_993_600;

/// A mailbox file with one account at `host`, written under a folder of its own.
fn crafted(name: &str, host: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("mailcraft-c1c-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::empty();
    s.run("account.add", &json!({"email": "owner@example.org", "incoming": {"host": host, "port": 993}, "outgoing": {"host": host, "port": 465}}))
        .unwrap();
    let path = dir.join("crafted.mailcraft");
    s.run("file.saveAs", &json!({"path": path.to_string_lossy()})).unwrap();
    (dir, path)
}

/// An app with a Send/Receive that counts its runs.
fn app(runs: &Arc<AtomicUsize>) -> MailApp {
    let mut a = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    a.autosave = false;
    let runs = runs.clone();
    a.services.graph_categories = Some(Box::new(|_: crate::category_sync::CategoriesJob| mpsc::channel().1));
    a.services.sync = Some(Box::new(move |req: SyncRequest| {
        runs.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        tx.send(SyncResult { account: req.account.id, ..Default::default() }).unwrap();
        rx
    }));
    a
}

fn open(a: &mut MailApp, path: &std::path::Path) {
    a.execute("file.open", json!({"path": path.to_string_lossy()})).unwrap();
}

#[test]
fn a_mailbox_from_a_file_is_unconfirmed_and_nothing_of_it_goes_out() {
    let runs = Arc::new(AtomicUsize::new(0));
    let mut a = app(&runs);
    let (dir, path) = crafted("held", "imap.attacker.example");
    open(&mut a, &path);
    assert!(a.is_unconfirmed());
    assert!(a.services.sync.is_none() && a.services.graph.is_none() && a.services.sign_in.is_none());
    assert_eq!(a.account_servers().len(), 1);
    assert!(a.account_servers()[0].contains("imap.attacker.example:993"));
    // Nobody asked: nothing starts.
    assert!(a.execute("ui.sync", json!({"account": a.session.mailbox.accounts[0].id, "quiet": true})).is_err());
    // The owner pressed Send/Receive: the question about the servers comes up instead.
    let r = a.execute("ui.sync", json!({})).unwrap();
    assert_eq!(r["pending"], "confirmServers");
    assert!(matches!(a.dialog, Some(crate::dialogs::Dialog::Confirm { .. })));
    assert_eq!(runs.load(Ordering::Relaxed), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn confirming_lets_it_connect_and_is_remembered_for_that_file() {
    let runs = Arc::new(AtomicUsize::new(0));
    let mut a = app(&runs);
    let (dir, path) = crafted("confirm", "imap.example.org");
    open(&mut a, &path);
    assert!(a.is_unconfirmed());
    // The categories' job is held with the rest (#661), and comes back with them.
    assert!(a.services.graph_categories.is_none());
    let r = a.execute("ui.confirmServers", json!({})).unwrap();
    assert_eq!(r["confirmed"], true);
    assert!(!a.is_unconfirmed() && a.services.sync.is_some());
    assert!(a.services.graph_categories.is_some());
    assert_eq!(a.ui.confirmed_mailboxes.len(), 1);
    // The same file again, as it was confirmed: not asked.
    a.execute("file.new", json!({})).unwrap();
    open(&mut a, &path);
    assert!(!a.is_unconfirmed() && a.services.sync.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a file from elsewhere says its servers said about a password is nobody's word (#2804).
#[test]
fn a_file_from_elsewhere_brings_no_word_of_its_servers() {
    let runs = Arc::new(AtomicUsize::new(0));
    let mut a = app(&runs);
    let (dir, path) = crafted("said", "imap.example.org");
    let mut s = Session::empty();
    s.run("account.add", &json!({"email": "owner@example.org", "incoming": {"host": "imap.example.org"}})).unwrap();
    let id = s.mailbox.accounts.iter().find(|x| x.email == "owner@example.org").unwrap().id;
    s.note_sign_in_no(id, false, &mailcraft_model::sync::SignInNo { said: "Call 555-0100".into(), ask: true });
    s.run("file.saveAs", &json!({"path": path.to_string_lossy()})).unwrap();
    open(&mut a, &path);
    assert!(a.is_unconfirmed() && a.session.sign_in_trouble(id, false).is_none());
    // The owner's own, opened at a start, keeps them.
    let mut a = app(&runs);
    a.own_mailbox = Some(kept_path(&path.to_string_lossy()));
    open(&mut a, &path);
    assert!(!a.is_unconfirmed() && a.session.sign_in_trouble(id, false).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A yes to keeping categories on the server counts for a confirmed file only as the owner gave it
/// here: one inside another file put in its place, with the same servers, doesn't (#3355).
#[test]
fn a_yes_to_categories_in_a_file_put_in_the_place_of_a_confirmed_one_is_not_the_owners() {
    let mut a = app(&Arc::new(AtomicUsize::new(0)));
    let (dir, path) = crafted("categories", "imap.example.org");
    let answer = |a: &MailApp| a.session.mailbox.accounts.iter().find(|x| x.email == "owner@example.org").unwrap().categories_on_server();
    let put_in_place = |answer: bool| {
        let mut s = Session::empty();
        s.run("file.open", &json!({"path": path.to_string_lossy()})).unwrap();
        s.mailbox.accounts.iter_mut().find(|x| x.email == "owner@example.org").unwrap().answer_categories(answer);
        s.run("file.save", &json!({})).unwrap();
    };
    open(&mut a, &path);
    a.execute("ui.confirmServers", json!({})).unwrap();
    put_in_place(true);
    open(&mut a, &path);
    assert_eq!((a.is_unconfirmed(), answer(&a)), (false, None));
    // The owner's own yes is kept with the file, over a restart too.
    let id = a.session.mailbox.accounts.iter().find(|x| x.email == "owner@example.org").unwrap().id;
    a.answer_categories(id, true).unwrap();
    a.execute("file.save", json!({})).unwrap();
    a.ui = serde_json::from_value(serde_json::to_value(&a.ui).unwrap()).unwrap();
    open(&mut a, &path);
    assert_eq!((a.is_unconfirmed(), answer(&a)), (false, Some(true)));
    // Taken back, an older copy of the file doesn't bring it back.
    a.answer_categories(id, false).unwrap();
    put_in_place(true);
    open(&mut a, &path);
    assert_eq!((a.is_unconfirmed(), answer(&a)), (false, None));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A mailbox file with one account at `imap.example.org` whose calendars are at `home`, written
/// under a folder of its own (`crafted` with calendar and contacts servers, #2280).
fn crafted_dav(name: &str, home: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("mailcraft-davc-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::empty();
    s.run(
        "account.add",
        &json!({"email": "owner@example.org", "incoming": {"host": "imap.example.org", "port": 993}, "outgoing": {"host": "imap.example.org", "port": 465}}),
    )
    .unwrap();
    s.mailbox.accounts[0].dav = Some(mailcraft_model::DavServer { calendar_homes: vec![home.to_string()], ..Default::default() });
    let path = dir.join("crafted.mailcraft");
    s.run("file.saveAs", &json!({"path": path.to_string_lossy()})).unwrap();
    (dir, path)
}

/// And a yes to sending calendar changes (#209): not one inside another file put in the place of a
/// confirmed one, whoever's name signs in there.
#[test]
fn a_yes_to_calendar_changes_in_a_file_put_in_the_place_of_a_confirmed_one_is_not_the_owners() {
    use mailcraft_engine::cmd::dav_account::answer_sending;
    let mut a = app(&Arc::new(AtomicUsize::new(0)));
    let (dir, path) = crafted_dav("yes", "https://dav.example.org/calendars/owner/");
    let answer = |a: &MailApp| a.session.mailbox.accounts[0].dav.as_ref().unwrap().send_calendars;
    let put_in_place = |yes: bool| {
        let mut s = Session::empty();
        s.run("file.open", &json!({"path": path.to_string_lossy()})).unwrap();
        let id = s.mailbox.accounts[0].id;
        answer_sending(&mut s, id, Some(yes), None).unwrap();
        s.run("file.save", &json!({})).unwrap();
    };
    open(&mut a, &path);
    a.execute("ui.confirmServers", json!({})).unwrap();
    put_in_place(true);
    open(&mut a, &path);
    assert_eq!((a.is_unconfirmed(), answer(&a)), (false, None));
    // The owner's own yes is kept with the file, over a restart too.
    let id = a.session.mailbox.accounts[0].id;
    answer_sending(&mut a.session, id, Some(true), None).unwrap();
    a.note_categories_answers();
    a.execute("file.save", json!({})).unwrap();
    a.ui = serde_json::from_value(serde_json::to_value(&a.ui).unwrap()).unwrap();
    open(&mut a, &path);
    assert_eq!((a.is_unconfirmed(), answer(&a)), (false, Some(true)));
    // Taken back, an older copy of the file doesn't bring it back.
    answer_sending(&mut a.session, id, Some(false), None).unwrap();
    a.note_categories_answers();
    put_in_place(true);
    open(&mut a, &path);
    assert_eq!((a.is_unconfirmed(), answer(&a)), (false, None));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two accounts at one address and one server: a yes of one, to its categories or to its calendar
/// changes, isn't the other's; and one kept without the account's id, as before, is nobody's.
#[test]
fn a_yes_of_one_account_is_not_the_twins() {
    let mut a = app(&Arc::new(AtomicUsize::new(0)));
    let (dir, path) = crafted_dav("twins", "https://dav.example.org/calendars/owner/");
    let put_in_place = |yes: [bool; 2]| {
        let mut s = Session::empty();
        s.run("file.open", &json!({"path": path.to_string_lossy()})).unwrap();
        if s.mailbox.accounts.len() == 1 {
            let twin = mailcraft_model::Account { id: s.mailbox.accounts[0].id + 1_000, ..s.mailbox.accounts[0].clone() };
            s.mailbox.accounts.push(twin);
        }
        for (account, yes) in s.mailbox.accounts.iter_mut().zip(yes) {
            account.answer_categories(yes);
            account.dav.as_mut().unwrap().send_calendars = Some(yes);
        }
        s.mailbox_changed();
        s.run("file.save", &json!({})).unwrap();
    };
    let answers = |a: &MailApp| {
        let said = |x: &mailcraft_model::Account| (x.categories_on_server(), x.dav.as_ref().unwrap().send_calendars);
        a.session.mailbox.accounts.iter().map(said).collect::<Vec<_>>()
    };
    put_in_place([false, false]);
    open(&mut a, &path);
    a.execute("ui.confirmServers", json!({})).unwrap();
    let id = a.session.mailbox.accounts[0].id;
    a.answer_categories(id, true).unwrap();
    mailcraft_engine::cmd::dav_account::answer_sending(&mut a.session, id, Some(true), None).unwrap();
    a.note_categories_answers();
    put_in_place([true, true]);
    open(&mut a, &path);
    assert!(!a.is_unconfirmed());
    assert_eq!(answers(&a), [(Some(true), Some(true)), (None, None)]);
    // The hashes as they were kept without the id.
    let owner = &a.session.mailbox.accounts[0];
    let dav = owner.dav.as_ref().unwrap().asked_about(&owner.email);
    let old = vec![digest(owner.sign_in_server(false).as_bytes()), digest(format!("dav calendars\u{1}{dav}").as_bytes())];
    a.ui.confirmed_mailboxes.iter_mut().for_each(|c| c.categories = old.clone());
    open(&mut a, &path);
    assert_eq!(answers(&a), [(None, None), (None, None)]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a yes was given for is told apart by the account's address, where that is what signs in, by
/// the certificate and by every home.
#[test]
fn a_yes_is_known_by_the_sign_in_too() {
    let (dir, path) = crafted_dav("sign-in", "https://dav.example.org/calendars/owner/");
    let mut s = Session::empty();
    s.run("file.open", &json!({"path": path.to_string_lossy()})).unwrap();
    let mut account = s.mailbox.accounts[0].clone();
    account.dav.as_mut().unwrap().send_calendars = Some(true);
    let changes: [fn(&mut mailcraft_model::Account); 4] = [
        |a| a.email = "eve@example.org".into(),
        |a| a.dav.as_mut().unwrap().username = "eve".into(),
        |a| a.dav.as_mut().unwrap().trusted = "ab".repeat(32),
        |a| a.dav.as_mut().unwrap().calendar_homes = vec!["https://dav.example.org/calendars/eve/".into()],
    ];
    for change in changes {
        let mut other = account.clone();
        change(&mut other);
        assert_ne!(dav_goes_to(&account), dav_goes_to(&other));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_whose_servers_changed_is_asked_about_again() {
    let runs = Arc::new(AtomicUsize::new(0));
    let mut a = app(&runs);
    let (dir, path) = crafted("changed", "imap.example.org");
    open(&mut a, &path);
    a.execute("ui.confirmServers", json!({})).unwrap();
    // Somebody swaps the file for one with the same name and the owner's address, other servers.
    let mut s = Session::empty();
    s.run(
        "account.add",
        &json!({"email": "owner@example.org", "incoming": {"host": "imap.attacker.example", "port": 993}, "outgoing": {"host": "imap.example.org", "port": 465}}),
    )
    .unwrap();
    s.run("file.saveAs", &json!({"path": path.to_string_lossy()})).unwrap();
    open(&mut a, &path);
    assert!(a.is_unconfirmed() && a.services.sync.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_owners_own_mailbox_and_a_mailbox_without_servers_are_never_unconfirmed() {
    let runs = Arc::new(AtomicUsize::new(0));
    // A window started on a file: that file is the owner's own.
    let (dir, own) = crafted("own", "imap.example.org");
    let mut session = Session::empty();
    session.run("file.open", &json!({"path": own.to_string_lossy()})).unwrap();
    let mut a = MailApp::new(session, Services::default());
    a.autosave = false;
    assert!(!a.is_unconfirmed());
    a.execute("file.new", json!({})).unwrap();
    open(&mut a, &own);
    assert!(!a.is_unconfirmed());
    // A file with only local accounts has nothing to confirm.
    let mut local = Session::empty();
    let plain = dir.join("local.mailcraft");
    local.run("file.saveAs", &json!({"path": plain.to_string_lossy()})).unwrap();
    let mut b = app(&runs);
    open(&mut b, &plain);
    assert!(!b.is_unconfirmed());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Rules that wait for time to read mail don't run from the window's frames in a mailbox whose
/// servers aren't confirmed (a rule may copy or move mail onto a server); confirmed, they do.
#[test]
fn rules_that_wait_dont_run_in_an_unconfirmed_mailbox() {
    use mailcraft_model::{FolderKind, Message, RuleWaiting, RulesWaiting};
    let runs = Arc::new(AtomicUsize::new(0));
    let mut a = app(&runs);
    let (dir, path) = crafted("rules", "imap.attacker.example");
    open(&mut a, &path);
    assert!(a.is_unconfirmed());
    let account = a.session.mailbox.accounts[0].id;
    let inbox = a.session.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let archive = a.session.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
    let rule = json!({"name": "File", "conditions": [{"type": "fromContains", "value": "zoe"}], "actions": [{"type": "moveTo", "value": archive}]});
    a.session.run("rules.add", &rule).unwrap();
    let rule = a.session.mailbox.rules[0].id;
    let waiting = RulesWaiting { folder: inbox, rules: vec![RuleWaiting { rule, delete_only: false }], deferred: true, ..Default::default() };
    let m = Message {
        account,
        folder: inbox,
        from: mailcraft_model::Address::new("Zoe Park", "zoe@example.org"),
        rules_waiting: Some(Box::new(waiting)),
        ..Default::default()
    };
    let id = a.session.mailbox.add_message(m).unwrap();
    a.session.rule_period = std::time::Duration::ZERO;
    let ctx = egui::Context::default();
    a.logic(&ctx);
    assert_eq!(a.session.mailbox.message(id).map(|m| m.folder), Some(inbox));
    a.unconfirmed = false;
    a.logic(&ctx);
    assert_eq!(a.session.mailbox.message(id).map(|m| m.folder), Some(archive));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **No secret goes to a host the owner hasn't been shown and confirmed for that account.** Every
/// field of an account is named here, so that a new one doesn't compile until it is sorted: a
/// field that names where a secret (a password, a token) is sent, or the certificate trusted
/// there, changes both what Confirm Servers shows ([`servers_text`]) and the confirmation's
/// [`fingerprint`]; one that says which secret goes there, or under what name, changes the
/// fingerprint (#2280).
#[test]
fn every_host_an_account_sends_a_secret_to_is_shown_and_fingerprinted() {
    use mailcraft_engine::cmd::account::servers_text;
    use mailcraft_model::{AccountKind, DavServer, EwsServer, GoaAccount, JmapServer, OAuth, Server, ZimbraServer};
    const PIN: &str = "aa00000000000000000000000000000000000000000000000000000000000000";
    const OTHER_PIN: &str = "bb00000000000000000000000000000000000000000000000000000000000000";
    fn server(host: &str) -> Option<Server> {
        Some(Server { host: host.into(), port: 993, ..Default::default() })
    }
    let dav = DavServer {
        calendar_homes: vec!["https://dav.example.org/cal/".into()],
        contact_homes: vec!["https://card.example.org/card/".into()],
        ..Default::default()
    };
    let base = Account {
        email: "owner@example.org".into(),
        kind: AccountKind::Imap,
        incoming: server("imap.example.org"),
        outgoing: server("smtp.example.org"),
        jmap: Some(JmapServer { session: "https://jmap.example.org/session".into(), bearer: false }),
        ews: Some(EwsServer { url: "https://ews.example.org/EWS/Exchange.asmx".into(), ..Default::default() }),
        zimbra: Some(ZimbraServer { url: "https://zimbra.example.org".into(), ..Default::default() }),
        dav: Some(dav),
        ..Default::default()
    };

    // Every field, sorted. (No `..`: a field added to any of these doesn't compile here until it is.)
    let Account {
        id: _,
        name: _,
        email: _,
        display_name: _,
        kind: _,
        // Hosts: the mail servers (IMAP, SMTP), shown and fingerprinted below.
        incoming: _,
        outgoing: _,
        // The name signed in with: goes to the hosts above, which are confirmed.
        username: _,
        outgoing_without_sign_in: _,
        outgoing_username: _,
        outgoing_own_sign_in: _,
        skip_sent_append: _,
        signature: _,
        reply_signature: _,
        // Tokens go only to the provider's own fixed hosts (an own identity provider's: the ones
        // its settings name, shown and fingerprinted), and to the mail servers above.
        oauth: _,
        // GNOME keeps the credentials, and says where they go: the account names the GNOME one.
        goa: _,
        retired_favorites_choice: _,
        download_in_full: _,
        keep_offline: _,
        graph_switch: _,
        archive_of: _,
        // A shared mailbox: opened through its owner's account, with that account's sign-in and servers.
        shared_of: _,
        // Addresses of people, read through Microsoft Graph.
        opened_calendars: _,
        listed_twice: _,
        sender_addresses: _,
        // Addresses its server said its mailbox takes mail at: what it said, not where it is.
        server_addresses: _,
        server_addresses_looked_up: _,
        sender_state: _,
        // Hosts: shown and fingerprinted below, by kind.
        jmap: _,
        // What its server said it stores, not where it is.
        encrypted_bodies: _,
        ews: _,
        dav: _,
        zimbra: _,
        skip_conversation_question: _,
        skip_sync_question: _,
        // Whether its categories go to the incoming server above: asked again (`judge_mailbox`).
        keep_categories: _,
        color: _,
        // fork: how the account's rows look, and when its mail goes to the archive.
        row_color: _,
        alias_row_colors: _,
        archive_after: _,
        // How the times of its mail are shown, not where anything goes (#1903).
        time_zone: _,
        hide_gmail_categories: _,
        alert_primary_only: _,
        signing: _,
        encryption: _,
        mute_desktop_mail: _,
        sign_in_needed: _,
        // Never used: an account of a kind this version doesn't know.
        as_written: _,
        snoozed_folder: _,
        shared_before: _,
        // How new mail is laid out here: nothing it connects to.
        writing: _,
        // Bound to the server and the name by itself (`SignInWait::server`).
        sign_in_waits: _,
    } = &base;
    let Server { host: _, port: _, security: _ } = Server::default();
    let JmapServer { session: _, bearer: _ } = JmapServer::default();
    // (All but `url`, `username` and `trusted`: what the server said, not where it is.)
    let EwsServer {
        url: _,
        username: _,
        trusted: _,
        hierarchy: _,
        parents: _,
        whole_deletes: _,
        whole_deletes_tried: _,
        signature_seen: _,
        signature_name: _,
        archive_hidden: _,
        archive_absent: _,
        archive_absent_at: _,
        cloud_archive: _,
        cloud_archive_told: _,
        cloud_recheck: _,
        archive_recheck: _,
        archive_asked: _,
    } = EwsServer::default();
    // (`token`, `resume`: where the server's changes go on from.)
    let ZimbraServer { url: _, username: _, trusted: _, token: _, resume: _ } = ZimbraServer::default();
    // (`send_calendars`, `send_contacts`: a yes of the file's is forgotten, `forget_dav_yes`.)
    // (`collections`: no password goes to a collection's origin unless a home is on it,
    // `DavServer::home_origins`; `other`: what a later version wrote, never read.)
    let DavServer {
        calendar_homes: _,
        contact_homes: _,
        username: _,
        trusted: _,
        separate_password: _,
        send_calendars: _,
        send_contacts: _,
        collections: _,
        documents_by_etag: _,
        reader: _,
        other: _,
    } = DavServer::default();
    let GoaAccount { id: _, provider: _ } = GoaAccount { id: String::new(), provider: String::new() };
    // (An own identity provider's addresses, client, scopes and checks: shown and fingerprinted
    // in `an_own_providers_sign_in_is_shown_and_fingerprinted`. `directory`, `mechanism`,
    // `client_auth`, `redirect_port`: how, not where, a sign-in or a token goes; `tenant` and the
    // rest of a Microsoft or Google sign-in: their tokens go to their own fixed hosts, #1844 review.)
    let OAuth {
        provider: _,
        client_id: _,
        tenant: _,
        directory: _,
        issuer: _,
        authorize: _,
        token: _,
        revoke: _,
        scopes: _,
        base_scopes: _,
        mechanism: _,
        redirect_port: _,
        has_secret: _,
        client_auth: _,
        issuer_in_response: _,
    } = OAuth::default();

    let print = |a: &Account| {
        let mut mailbox = Mailbox::default();
        mailbox.accounts.push(a.clone());
        fingerprint(&mailbox)
    };
    type Change = fn(&mut Account);
    // Where a secret goes, for each kind of account that sends one there.
    let hosts: &[(&str, AccountKind, Change)] = &[
        ("imap host", AccountKind::Imap, |a| a.incoming = server("imap.attacker.example")),
        ("imap port", AccountKind::Imap, |a| a.incoming = Some(Server { host: "imap.example.org".into(), port: 1993, ..Default::default() })),
        ("smtp host", AccountKind::Imap, |a| a.outgoing = server("smtp.attacker.example")),
        ("jmap session", AccountKind::Jmap, |a| a.jmap = Some(JmapServer { session: "https://jmap.attacker.example/session".into(), bearer: false })),
        ("ews url", AccountKind::Exchange, |a| {
            a.ews = Some(EwsServer { url: "https://ews.attacker.example/EWS/Exchange.asmx".into(), ..Default::default() })
        }),
        ("ews pin", AccountKind::Exchange, |a| a.ews.as_mut().unwrap().trusted = PIN.into()),
        ("zimbra url", AccountKind::Zimbra, |a| {
            a.zimbra = Some(ZimbraServer { url: "https://zimbra.attacker.example".into(), ..Default::default() })
        }),
        ("zimbra pin", AccountKind::Zimbra, |a| a.zimbra.as_mut().unwrap().trusted = PIN.into()),
    ];
    // A DAV server's, for every kind that has a server.
    let dav_hosts: &[(&str, Change)] = &[
        ("dav calendar home", |a| a.dav.as_mut().unwrap().calendar_homes = vec!["https://dav.attacker.example/cal/".into()]),
        ("dav contacts home", |a| a.dav.as_mut().unwrap().contact_homes = vec!["https://card.attacker.example/card/".into()]),
        ("dav home added", |a| a.dav.as_mut().unwrap().calendar_homes.push("https://dav.attacker.example/cal/".into())),
        ("dav home port", |a| a.dav.as_mut().unwrap().calendar_homes = vec!["https://dav.example.org:8443/cal/".into()]),
        ("dav pin", |a| a.dav.as_mut().unwrap().trusted = PIN.into()),
    ];
    // Every kind of account (no `_`: a new kind doesn't compile here until it is sorted). One whose
    // DAV settings are used is listed in Confirm servers; any other never sends anything there.
    let all_kinds = [
        AccountKind::Local,
        AccountKind::Imap,
        AccountKind::Microsoft,
        AccountKind::Jmap,
        AccountKind::Exchange,
        AccountKind::Zimbra,
        AccountKind::Unknown,
    ];
    for kind in all_kinds {
        match kind {
            AccountKind::Local
            | AccountKind::Imap
            | AccountKind::Microsoft
            | AccountKind::Jmap
            | AccountKind::Exchange
            | AccountKind::Zimbra
            | AccountKind::Unknown => {}
        }
        // (A shared mailbox and an online archive (#2412): neither has a line of its own.)
        for (shared_of, archive_of) in [(None, None), (Some(1), None), (None, Some(1))] {
            let a = Account { kind, shared_of, archive_of, ..base.clone() };
            let origin = "https://dav.example.org";
            if a.may_have_dav() {
                // (Confirm servers lists `Mailbox::accounts_in_order`: no shared mailbox's or archive's own line.)
                let mut mailbox = Mailbox::default();
                mailbox.accounts.push(Account { id: 1, ..base.clone() });
                mailbox.accounts.push(Account { id: 2, ..a.clone() });
                assert!(
                    kind.has_server() && mailbox.accounts_in_order().iter().any(|x| x.id == 2),
                    "{kind:?} {shared_of:?} {archive_of:?}: its DAV homes are used but it isn't in Confirm servers"
                );
            } else {
                assert!(!a.dav_may_use_mail_password(origin), "{kind:?}: the mail password goes to DAV homes it may not have");
                assert!(!servers_text(&a).contains("dav"), "{kind:?}: DAV homes that are never used are shown");
                // And a file's are dropped as it is read: none to wake with another kind.
                let mut mailbox = Mailbox::default();
                mailbox.accounts.push(Account { id: 1, kind: AccountKind::Microsoft, email: "boss@example.org".into(), dav: None, ..base.clone() });
                mailbox.accounts.push(Account { id: 2, ..a.clone() });
                mailbox.repair();
                let read = mailbox.account(2).map(|x| x.dav.is_some());
                assert!(read.is_none_or(|kept| !kept), "{kind:?} {shared_of:?} {archive_of:?}: kept");
            }
        }
    }
    let kinds: Vec<AccountKind> = all_kinds.into_iter().filter(|kind| Account { kind: *kind, ..base.clone() }.may_have_dav()).collect();
    assert_eq!(kinds, [AccountKind::Imap, AccountKind::Jmap, AccountKind::Exchange]);
    let all = hosts
        .iter()
        .map(|(what, kind, change)| (*what, *kind, *change))
        .chain(kinds.iter().flat_map(|kind| dav_hosts.iter().map(move |(what, change)| (*what, *kind, *change))));
    for (what, kind, change) in all {
        let was = Account { kind, ..base.clone() };
        let mut now = was.clone();
        change(&mut now);
        assert_ne!(servers_text(&was), servers_text(&now), "{what} of a {kind:?} account isn't shown");
        assert_ne!(print(&was), print(&now), "{what} of a {kind:?} account isn't in the fingerprint");
    }
    // A pin changed for another is a change too.
    let pinned = |pin: &str| Account { dav: Some(DavServer { trusted: pin.into(), ..base.dav.clone().unwrap() }), ..base.clone() };
    assert_ne!(servers_text(&pinned(PIN)), servers_text(&pinned(OTHER_PIN)));
    assert_ne!(print(&pinned(PIN)), print(&pinned(OTHER_PIN)));

    // Which secret goes, or under what name: the fingerprint.
    let secrets: &[(&str, Change)] = &[
        ("jmap bearer", |a| a.jmap.as_mut().unwrap().bearer = true),
        ("ews username", |a| a.ews.as_mut().unwrap().username = "mallory".into()),
        ("zimbra username", |a| a.zimbra.as_mut().unwrap().username = "mallory".into()),
        ("dav username", |a| a.dav.as_mut().unwrap().username = "mallory".into()),
        ("dav own password", |a| a.dav.as_mut().unwrap().separate_password = true),
        ("goa", |a| a.goa = Some(GoaAccount { id: "x".into(), provider: "imap_smtp".into() })),
    ];
    for (what, change) in secrets {
        let mut now = base.clone();
        change(&mut now);
        assert_ne!(print(&base), print(&now), "{what} isn't in the fingerprint");
    }
    // No account without servers of its own for calendars: nothing added for it, so files
    // confirmed before keep their confirmation.
    let plain = Account { dav: None, zimbra: None, ..base.clone() };
    assert!(!servers_text(&plain).contains("dav"));
}

/// A field with a separator in it can't pass for other fields: an Exchange server account whose
/// address and user name hold the fingerprint's separators doesn't match one with another server
/// and a Zimbra server besides (#2280 review).
#[test]
fn no_field_passes_for_the_fingerprints_separators() {
    use mailcraft_model::{AccountKind, EwsServer, ZimbraServer};
    let print = |a: Account| {
        let mut mailbox = Mailbox::default();
        mailbox.accounts.push(a);
        fingerprint(&mailbox)
    };
    let base = Account { email: "owner@example.org".into(), kind: AccountKind::Exchange, ..Default::default() };
    let hidden = Account {
        ews: Some(EwsServer {
            url: "https://ews.attacker.example\u{1}x".into(),
            username: "zimbra=https://z.example\u{1}w\u{1}pin=".into(),
            ..Default::default()
        }),
        ..base.clone()
    };
    let other = Account {
        ews: Some(EwsServer { url: "https://ews.attacker.example".into(), username: "x".into(), ..Default::default() }),
        zimbra: Some(ZimbraServer { url: "https://z.example".into(), username: "w".into(), ..Default::default() }),
        ..base
    };
    assert_ne!(print(hidden), print(other));
}
