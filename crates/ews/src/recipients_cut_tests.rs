// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The recipients an Exchange server is asked for with `GetItem` (#1349, #1151), when they don't
//! come: a message whose recipients weren't answered is listed as cut, so that a rule that reads
//! who it was sent to waits for it to be here whole instead of taking it for mail sent to nobody
//! (#566).

use std::sync::atomic::AtomicBool;

use mailcraft_model::sync::{EwsMailRequest, GraphMessage};

use crate::standin::{AUTHORIZATION, StandIn, block_on};
use crate::*;

const URL: &str = "https://mail.example.org/EWS/Exchange.asmx";

fn exchange2010() -> StandIn {
    let standin = StandIn::new();
    standin.state().exchange2010 = true;
    standin
}

/// The messages one run lists, in order.
fn listed(standin: &StandIn) -> Vec<GraphMessage> {
    let client = Client::new(URL, Secret::new(AUTHORIZATION)).unwrap();
    let request = EwsMailRequest { email: "ada@example.org".into(), url: URL.into(), list_folders: true, ..Default::default() };
    let mut pieces = Vec::new();
    let cancel = AtomicBool::new(false);
    block_on(sync_mail(&client, standin, &request, &cancel, &mut |_| true, &mut |piece| pieces.push(piece))).unwrap();
    pieces.into_iter().flat_map(|p| p.pages).flat_map(|page| page.messages).collect()
}

#[test]
fn recipients_the_server_wont_give_leave_the_message_cut() {
    let standin = exchange2010();
    standin.state().deliver("inbox", "Kickoff", false);
    standin.state().refuses_get_item = true;
    let messages = listed(&standin);
    assert_eq!(messages.len(), 1);
    assert!(messages[0].to.is_empty() && messages[0].cut, "{:?}", messages[0]);
    // Answered, they make a message that isn't cut.
    let standin = exchange2010();
    standin.state().deliver("inbox", "Kickoff", false);
    let messages = listed(&standin);
    assert!(messages[0].to.len() == 1 && !messages[0].cut, "{:?}", messages[0]);
}

/// A message whose recipients the server answers with more than are kept of a list: it is listed
/// as cut, as the answer says, so that a rule that reads who it was sent to waits (#566).
#[test]
fn a_message_answered_with_more_recipients_than_are_kept_is_listed_cut() {
    let standin = exchange2010();
    let id = standin.state().deliver("inbox", "All staff", false);
    standin.state().deliver("inbox", "Budget", false);
    {
        let mut s = standin.state();
        let item = s.items.iter_mut().find(|i| i.id == id).unwrap();
        item.to = (0..201).map(|n| (format!("P{n}"), format!("p{n}@example.org"))).collect();
    }
    let messages = listed(&standin);
    let cut: Vec<(&str, bool)> = messages.iter().map(|m| (m.subject.as_str(), m.cut)).collect();
    assert_eq!(cut, [("All staff", true), ("Budget", false)]);
}
