// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Messages whose whole text passes what an ordinary answer may weigh (#3129): fetched up to the
//! largest message MailCraft keeps, and one past that named as too large, without stopping the rest.

use std::sync::atomic::AtomicBool;

use mailcraft_model::sync::{EwsFetchRequest, GraphFetchResult};

use crate::standin::{AUTHORIZATION, StandIn, block_on};
use crate::*;

const URL: &str = "https://mail.example.org/EWS/Exchange.asmx";
const MB: usize = 1 << 20;

fn client() -> Client {
    Client::new(URL, Secret::new(AUTHORIZATION)).unwrap()
}

fn fetch<E: HttpExchange>(server: &E, ids: &[&str]) -> GraphFetchResult {
    let request = EwsFetchRequest {
        email: "ada@example.org".into(),
        url: URL.into(),
        ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        ..Default::default()
    };
    block_on(fetch_messages(&client(), server, &request, &AtomicBool::new(false), &mut |_| true)).unwrap()
}

/// A stand-in whose transport holds answers to the request's limit, as the real one does.
fn standin() -> StandIn {
    let standin = StandIn::new();
    standin.state().transport_caps_bodies = true;
    standin
}

/// A message of `octets` in the Inbox.
fn weighing(standin: &StandIn, subject: &str, octets: usize) -> String {
    let mut state = standin.state();
    let id = state.deliver("inbox", subject, false);
    let item = state.items.iter_mut().find(|i| i.id == id).unwrap();
    item.mime.resize(octets, b'x');
    id
}

/// The largest message kept is taken, and one a little larger is not: it is named as too large, with
/// the version it was. One whose answer passes what is read is only one that didn't come, for what
/// it weighs isn't known. The small one after them comes all the same.
#[test]
fn the_largest_message_is_fetched_and_one_past_it_is_named_as_too_large() {
    let standin = standin();
    let most = weighing(&standin, "Just fits", 50 * MB);
    assert_eq!(fetch(&standin, &[&most]).fetched.len(), 1);
    standin.state().items.clear();
    let over = weighing(&standin, "A little over", 50 * MB + 1);
    let far = weighing(&standin, "Far over", 60 * MB);
    let small = weighing(&standin, "Kickoff", 2_000);
    let got = fetch(&standin, &[&over, &far, &small]);
    assert_eq!(got.too_large, std::slice::from_ref(&over));
    assert_eq!(got.past_limit, std::slice::from_ref(&far));
    assert_eq!(got.failed, [over, far], "neither is given");
    assert_eq!(got.fetched.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), [small.as_str()]);
    assert!(!got.offline && got.errors.is_empty(), "{:?}", got.errors);
}

/// What one batch holds is bounded in all, however many large messages it is asked for: it stops
/// at one that might not fit, names none of those it left, and the next batches bring them all.
#[test]
fn a_batch_of_large_messages_holds_no_more_than_its_total() {
    let standin = standin();
    let ids: Vec<String> = (0..6).map(|n| weighing(&standin, &format!("Drawings {n}"), 12 * MB)).collect();
    let mut left: Vec<&str> = ids.iter().map(String::as_str).collect();
    let mut batches = 0;
    while !left.is_empty() {
        let got = fetch(&standin, &left);
        let held: usize = got.fetched.iter().map(|f| f.mime.len()).sum();
        assert!(!got.fetched.is_empty() && held <= 64 * MB, "{} messages, {held} octets", got.fetched.len());
        assert!(got.failed.is_empty() && got.missing.is_empty() && got.errors.is_empty(), "{:?}", got.failed);
        assert!(got.fetched.iter().zip(&left).all(|(f, asked)| f.id == *asked), "in the order asked");
        left.drain(..got.fetched.len());
        batches += 1;
    }
    assert!((2..=3).contains(&batches), "{batches}");
}
