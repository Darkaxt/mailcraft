// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Your organisation (File > Options > Mail): an Exchange server account's server is asked once,
//! by itself, what else its mailbox takes mail at, and again when the owner asks; what it says
//! is kept on the account and counts for the External tag. The host is a stand-in that answers as
//! told.
//!
//! The people, domains and addresses are invented.

use std::sync::{Arc, Mutex};

use mailcraft_engine::Session;
use mailcraft_model::sync::{EwsAddressList, EwsResolveResult};
use mailcraft_model::{Id, Mailbox};
use serde_json::json;

use crate::{MailApp, Services};

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;

/// A window with one Exchange server account whose password was typed, and a host that counts
/// the downloads of the whole address list and answers each with `own` as the account's own
/// entry's other addresses (`None`: the list has no entry of the account's).
fn window(own: Option<Vec<&'static str>>) -> (MailApp, Id, Arc<Mutex<usize>>) {
    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("", ""), NOW, 0), Services::default());
    app.autosave = false;
    let added = app
        .execute(
            "account.add",
            json!({"email": "avery@lumen.example", "kind": "exchange", "ews": {"url": "https://exchange.lumen.example/EWS/Exchange.asmx"}}),
        )
        .unwrap();
    let account = added["id"].as_u64().unwrap();
    app.passwords.insert(account, "an invented password".into());
    let downloads = Arc::new(Mutex::new(0usize));
    let count = downloads.clone();
    app.services.ews_resolve = Some(Box::new(move |job| {
        let (tx, rx) = std::sync::mpsc::channel();
        if job.request.address_list {
            *count.lock().unwrap() += 1;
            let own_addresses = own.as_ref().map(|l| l.iter().map(|a| a.to_string()).collect::<Vec<_>>());
            let list = EwsAddressList { name: "Address list".into(), sequence: 3, own_addresses: own_addresses.clone(), ..Default::default() };
            tx.send(EwsResolveResult { account: job.request.account, address_list: Some(list), own_addresses, ..Default::default() }).unwrap();
        }
        rx
    }));
    (app, account, downloads)
}

fn poll(app: &mut MailApp) {
    let ctx = egui::Context::default();
    app.poll_address_book(&ctx);
    app.poll_address_book(&ctx);
}

#[test]
fn nothing_is_asked_while_working_offline() {
    let (mut app, _, downloads) = window(Some(vec!["avery@corvid.example"]));
    app.execute("sync.offline", json!({"value": true})).unwrap();
    poll(&mut app);
    app.run("ui.readOrganisation", json!({})).unwrap();
    poll(&mut app);
    assert_eq!(*downloads.lock().unwrap(), 0);
}

/// What the stand-in host was asked for the whole list: the generation held, and whether the list
/// held has no entry of the account's own; with each job's cancel.
type Asked = Arc<Mutex<Vec<(Option<u32>, bool, Arc<std::sync::atomic::AtomicBool>)>>>;
/// The answers of downloads held back, to be given when the test says.
type Held = Arc<Mutex<Vec<std::sync::mpsc::Sender<EwsResolveResult>>>>;

/// [`window`] with a host that writes down what it was asked and answers each download with what
/// `answer` makes of its number (from 0) and request, or holds it back (`None`).
fn window_answering(
    answer: impl Fn(usize, &mailcraft_model::sync::EwsResolveRequest) -> Option<EwsResolveResult> + Send + Sync + 'static,
) -> (MailApp, Id, Asked, Held) {
    let (mut app, account, _) = window(None);
    let (asked, held): (Asked, Held) = (Arc::default(), Arc::default());
    let (log, keep) = (asked.clone(), held.clone());
    app.services.ews_resolve = Some(Box::new(move |job| {
        let (tx, rx) = std::sync::mpsc::channel();
        if job.request.address_list {
            let n = {
                let mut log = log.lock().unwrap();
                log.push((job.request.address_list_held, job.request.own_not_held, job.cancel.clone()));
                log.len() - 1
            };
            match answer(n, &job.request) {
                Some(result) => tx.send(result).unwrap(),
                None => keep.lock().unwrap().push(tx),
            }
        }
        rx
    }));
    (app, account, asked, held)
}

/// The list of generation 3, whose entry of the account's own says `own`.
fn list(account: Id, own: Option<Vec<&str>>) -> EwsResolveResult {
    let own_addresses = own.map(|l| l.iter().map(|a| a.to_string()).collect::<Vec<_>>());
    let list = EwsAddressList { name: "Address list".into(), sequence: 3, own_addresses: own_addresses.clone(), ..Default::default() };
    EwsResolveResult { account, address_list: Some(list), own_addresses, ..Default::default() }
}

fn said(app: &MailApp, account: Id) -> Option<Vec<String>> {
    app.session.mailbox.account(account).and_then(|a| a.server_addresses.clone())
}

/// What a download the server turned the password down for comes back with.
fn refused(account: Id) -> EwsResolveResult {
    let error = Some("Couldn't download the organisation's address book: the server turned the password down".to_string());
    EwsResolveResult { account, error, auth_refused: true, ..Default::default() }
}

/// A read by itself that the server turns the password down for keeps the password and asks for
/// no sign-in (the account's mail, which signs in the same way, says whether it is wrong); the
/// refusal is said in File > Options > Mail, and the read is not tried again a minute later.
#[test]
fn a_read_by_itself_turned_down_keeps_the_password_and_asks_nothing() {
    let (mut app, account, asked, _) = window_answering(|_, request| Some(refused(request.account)));
    poll(&mut app);
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert_eq!(app.passwords.get(&account).map(mailcraft_model::secret::Secret::as_str), Some("an invented password"));
    assert!(!app.jmap_refused.contains(&account) && !app.ews_refused.contains(&account), "no sign-in asked for");
    assert_eq!(super::organisation_errors(&app), ["Couldn't download the organisation's address book: the server turned the password down"]);
    // (Tried two minutes ago.)
    for held in &mut app.address_lists {
        held.at_ms -= crate::address_book::RETRY_MS * 2.0;
    }
    poll(&mut app);
    assert_eq!(asked.lock().unwrap().len(), 1, "not tried again with the same password a minute later");
}

/// Read from server kept for later (Work Offline was on) is the mailbox's it was pressed in:
/// another mailbox opened meanwhile, whose account has the same id and whose server has said, is
/// not read again for it.
#[test]
fn read_from_server_kept_for_later_is_not_another_mailboxs() {
    let (mut app, account, asked, _) = window_answering(|_, request| Some(list(request.account, Some(vec!["avery@corvid.example"]))));
    poll(&mut app);
    assert_eq!(said(&app, account), Some(vec!["avery@corvid.example".to_string()]));
    app.execute("sync.offline", json!({"value": true})).unwrap();
    app.run("ui.readOrganisation", json!({})).unwrap();
    poll(&mut app);
    // The same file opened again: its account has the same id, and what its server said. Its
    // servers confirmed and its password typed, as the owner's own would be.
    let same = app.session.mailbox.clone();
    app.session.replace_mailbox(same, None);
    app.drop_secrets_if_replaced();
    app.confirm_servers().unwrap();
    app.passwords.insert(account, "an invented password".into());
    app.execute("sync.offline", json!({"value": false})).unwrap();
    poll(&mut app);
    poll(&mut app);
    assert_eq!(asked.lock().unwrap().len(), 1, "nobody asked to read this mailbox's account again");
    assert!(app.organisation_asked.is_empty());
}

/// Read from server in a mailbox whose servers aren't confirmed yet reaches no server, and is kept
/// until they are: it goes then.
#[test]
fn read_from_server_waits_for_the_servers_to_be_confirmed() {
    let (mut app, account, asked, _) = window_answering(|_, request| Some(list(request.account, Some(vec!["avery@corvid.example"]))));
    poll(&mut app);
    assert_eq!(said(&app, account), Some(vec!["avery@corvid.example".to_string()]));
    app.session.path = Some(std::path::PathBuf::from("crafted-organisation.mailcraft"));
    app.judge_mailbox();
    assert!(app.unconfirmed);
    app.run("ui.readOrganisation", json!({})).unwrap();
    poll(&mut app);
    poll(&mut app);
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert_eq!(app.organisation_asked.len(), 1, "kept until the servers are confirmed");
    app.confirm_servers().unwrap();
    poll(&mut app);
    assert_eq!(asked.lock().unwrap().len(), 2);
    poll(&mut app);
    assert_eq!(asked.lock().unwrap().len(), 2, "once a press");
    assert!(app.organisation_asked.is_empty());
}
