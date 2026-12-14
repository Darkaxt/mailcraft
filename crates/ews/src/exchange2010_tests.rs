// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An organisation's own Exchange 2010 (#1349), against the strict stand-in behaving as one: the
//! version stepped down once, the item properties its schema hasn't left out, the recipients asked
//! with `GetItem`, and changes of a message named with the item's change key.

use std::sync::atomic::AtomicBool;

use mailcraft_model::sync::{EwsMailRequest, EwsMailResult, SendOutcome, SendUp};

use crate::standin::{AUTHORIZATION, StandIn, block_on};
use crate::*;

const URL: &str = "https://mail.example.org/EWS/Exchange.asmx";

fn client() -> Client {
    Client::new(URL, Secret::new(AUTHORIZATION)).unwrap()
}

fn exchange2010() -> StandIn {
    let standin = StandIn::new();
    standin.state().exchange2010 = true;
    standin
}

fn request() -> EwsMailRequest {
    EwsMailRequest { email: "ada@example.org".into(), url: URL.into(), list_folders: true, ..Default::default() }
}

fn run_as(client: &Client, standin: &StandIn, request: &EwsMailRequest) -> Vec<EwsMailResult> {
    let mut pieces = Vec::new();
    let cancel = AtomicBool::new(false);
    block_on(sync_mail(client, standin, request, &cancel, &mut |_| true, &mut |piece| pieces.push(piece))).unwrap();
    pieces
}

fn run(standin: &StandIn, request: &EwsMailRequest) -> EwsMailResult {
    let mut all = EwsMailResult::default();
    for piece in run_as(&client(), standin, request) {
        all.absorb(piece);
    }
    all
}

/// The codes the stand-in answered the requests of `operation` with, in order.
fn codes(standin: &StandIn, operation: &str) -> Vec<String> {
    standin.state().requests.iter().filter(|r| r.operation == operation).map(|r| r.code.clone()).collect()
}

#[test]
fn the_account_test_steps_down_to_exchange_2010_once_and_stays_there() {
    let standin = exchange2010();
    let client = client();
    assert_eq!(client.version(), Version::Exchange2013);
    let inbox = block_on(client.check(&standin)).unwrap().unwrap();
    assert_eq!(inbox.display_name, "Inbox");
    assert_eq!(client.version(), Version::Exchange2010Sp2);
    block_on(client.check(&standin)).unwrap().unwrap();
    assert_eq!(standin.state().versions, ["Exchange2013", "Exchange2010_SP2", "Exchange2010_SP2"], "asked once in the newer version, not again");
    // A newer server is never stepped down.
    let newer = StandIn::new();
    let client = self::client();
    block_on(client.check(&newer)).unwrap().unwrap();
    assert_eq!((client.version(), newer.state().versions.len()), (Version::Exchange2013, 1));
}

#[test]
fn mail_from_exchange_2010_comes_down_with_its_recipients_and_categories() {
    let standin = exchange2010();
    let id = standin.state().deliver("inbox", "Kickoff", false);
    {
        let mut s = standin.state();
        s.deliver("inbox", "Budget", true);
        let item = s.items.iter_mut().find(|i| i.id == id).unwrap();
        item.cc = vec![("Kit".into(), "kit@example.org".into())];
        item.categories = vec!["Blue".into()];
    }
    let pieces = run_as(&client(), &standin, &request());
    let messages: Vec<_> = pieces.iter().flat_map(|p| &p.pages).flat_map(|page| &page.messages).collect();
    assert_eq!(messages.iter().map(|m| m.subject.as_str()).collect::<Vec<_>>(), ["Kickoff", "Budget"]);
    let kickoff = messages[0];
    assert_eq!(kickoff.to.iter().map(|a| a.email.as_str()).collect::<Vec<_>>(), ["ada@example.org"]);
    assert_eq!(kickoff.cc.iter().map(|a| a.email.as_str()).collect::<Vec<_>>(), ["kit@example.org"]);
    assert_eq!(kickoff.from.email, "zoe@example.org");
    assert_eq!(kickoff.server.categories, ["Blue"]);
    assert!(!kickoff.server.change_key.is_empty(), "the change key is kept from the listing");
    assert_eq!(messages[1].to.len(), 1);
    assert!(pieces.last().unwrap().whole, "{:?}", pieces.last().unwrap().errors);
    // The server's version was learnt before the folders were read: no listing was refused.
    assert!(codes(&standin, "SyncFolderItems").iter().all(|c| c == "NoError"), "{:?}", codes(&standin, "SyncFolderItems"));
    let state = standin.state();
    let syncs: Vec<_> = state.requests.iter().filter(|r| r.operation == "SyncFolderItems").collect();
    assert!(syncs.iter().all(|r| !r.body.contains("item:Preview") && !r.body.contains("message:ToRecipients")));
    assert!(state.requests.iter().any(|r| r.operation == "GetItem" && r.body.contains("message:CcRecipients") && r.code == "NoError"));
}

#[test]
fn a_send_after_the_version_steps_down_makes_one_message() {
    // The send is the run's first request: refused for its version, made again once, and the server
    // holds one message, with one copy in Sent Items.
    let standin = exchange2010();
    let message = Box::new(mailcraft_model::Message {
        subject: "Quarterly".into(),
        from: mailcraft_model::Address::new("Ada", "ada@example.org"),
        to: vec![mailcraft_model::Address::new("Zoe", "zoe@example.org")],
        date: 1_791_993_600,
        message_id: "m1@example.org".into(),
        body: mailcraft_model::Body { text: "Numbers attached.".into(), ..Default::default() },
        ..Default::default()
    });
    let send = SendUp { message: 3, draft: None, mime: Some(message), discard: String::new(), ..Default::default() };
    let result = run(&standin, &EwsMailRequest { sends: vec![send], list_folders: false, ..request() });
    assert_eq!(result.sent[0].outcome, SendOutcome::Sent);
    let state = standin.state();
    assert_eq!(state.outgoing.len(), 1, "sent once");
    let sent = state.folder_id("sentitems").unwrap();
    assert_eq!(state.items.iter().filter(|i| i.folder == sent).count(), 1, "one copy");
    let creates: Vec<_> = state.requests.iter().filter(|r| r.body.contains("<m:CreateItem")).map(|r| r.code.as_str()).collect();
    assert_eq!(creates, ["ErrorInvalidServerVersion", "NoError"]);
}

// ---- the personal archive (#1818) ----
