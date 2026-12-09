// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::soap::SOAP;

fn reply(body: &str) -> Reply {
    let envelope = format!("<s:Envelope xmlns:s=\"{SOAP}\"><s:Body xmlns:m=\"{MESSAGES}\" xmlns:t=\"{TYPES}\">{body}</s:Body></s:Envelope>");
    Reply::parse(envelope.as_bytes()).unwrap()
}

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Header><h:ServerVersionInfo xmlns:h=\"http://schemas.microsoft.com/exchange/services/2006/types\" MajorVersion=\"14\" MinorVersion=\"3\"/></s:Header><s:Body><m:GetStreamingEventsResponse xmlns:m=\"http://schemas.microsoft.com/exchange/services/2006/messages\" xmlns:t=\"http://schemas.microsoft.com/exchange/services/2006/types\"><m:ResponseMessages>";
const TAIL: &str = "</m:ResponseMessages></m:GetStreamingEventsResponse></s:Body></s:Envelope>";

fn status(text: &str) -> String {
    format!(
        "<m:GetStreamingEventsResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode><m:ConnectionStatus>{text}</m:ConnectionStatus></m:GetStreamingEventsResponseMessage>"
    )
}

fn mail() -> String {
    "<m:GetStreamingEventsResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode><m:Notifications><m:Notification><t:SubscriptionId>SUB</t:SubscriptionId><t:NewMailEvent><t:Watermark>W2</t:Watermark><t:TimeStamp>2026-12-04T08:00:00Z</t:TimeStamp><t:ItemId Id=\"x\" ChangeKey=\"y\"/><t:ParentFolderId Id=\"f\" ChangeKey=\"g\"/></t:NewMailEvent></m:Notification></m:Notifications></m:GetStreamingEventsResponseMessage>".into()
}

#[test]
fn a_subscription_is_read_from_the_answer() {
    let answer = reply(
        "<m:SubscribeResponse><m:ResponseMessages><m:SubscribeResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode><m:SubscriptionId>SUB-1</m:SubscriptionId><m:Watermark>WM-1</m:Watermark></m:SubscribeResponseMessage></m:ResponseMessages></m:SubscribeResponse>",
    );
    assert_eq!(Subscribe::pull().answer(&answer).unwrap(), Subscription { id: "SUB-1".into(), watermark: "WM-1".into() });
    assert_eq!(Subscribe::streaming().answer(&answer).unwrap(), Subscription { id: "SUB-1".into(), watermark: String::new() });
}

#[test]
fn what_get_events_says_is_new_mail_and_where_to_go_on() {
    let sub = Subscription { id: "SUB".into(), watermark: "W1".into() };
    let new = reply(
        "<m:GetEventsResponse><m:ResponseMessages><m:GetEventsResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode><m:Notification><t:SubscriptionId>SUB</t:SubscriptionId><t:PreviousWatermark>W1</t:PreviousWatermark><t:MoreEvents>false</t:MoreEvents><t:NewMailEvent><t:Watermark>W2</t:Watermark></t:NewMailEvent></m:Notification></m:GetEventsResponseMessage></m:ResponseMessages></m:GetEventsResponse>",
    );
    assert_eq!(GetEvents::new(&sub).answer(&new).unwrap(), Events { new_mail: true, watermark: "W2".into() });
    let nothing = reply(
        "<m:GetEventsResponse><m:ResponseMessages><m:GetEventsResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode><m:Notification><t:SubscriptionId>SUB</t:SubscriptionId><t:PreviousWatermark>W1</t:PreviousWatermark><t:MoreEvents>false</t:MoreEvents><t:StatusEvent><t:Watermark>W1</t:Watermark></t:StatusEvent></m:Notification></m:GetEventsResponseMessage></m:ResponseMessages></m:GetEventsResponse>",
    );
    assert_eq!(GetEvents::new(&sub).answer(&nothing).unwrap(), Events { new_mail: false, watermark: "W1".into() });
}

#[test]
fn a_stream_is_read_message_by_message_however_it_is_cut() {
    let whole = format!("{HEAD}{}{}{}{}{TAIL}", status("OK"), mail(), status("OK"), status("Closed"));
    let expected = vec![Heard::Alive, Heard::NewMail, Heard::Alive, Heard::Over];
    // Cut in pieces of every size from one byte up: the same things are heard, in the same order.
    for size in [1usize, 2, 3, 7, 16, 64, 1000, whole.len()] {
        let mut scan = StreamScan::new();
        let mut heard = Vec::new();
        for piece in whole.as_bytes().chunks(size) {
            heard.extend(scan.push(piece));
        }
        assert_eq!(heard, expected, "pieces of {size}");
    }
}

/// A message whose text is `padding` bytes long (a big one: it is long before it ends).
fn padded(padding: usize) -> String {
    format!(
        "<m:GetStreamingEventsResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode><m:MessageText>{}</m:MessageText><m:ConnectionStatus>OK</m:ConnectionStatus></m:GetStreamingEventsResponseMessage>",
        "a".repeat(padding)
    )
}

#[test]
fn big_pushes_and_a_flood_of_names_do_not_cost_more_than_their_bytes_and_the_result_is_the_same() {
    // The same things are heard whether the answer comes whole or in pieces of 64 KB.
    let whole = format!("{HEAD}{}{}{TAIL}", padded(150_000), mail());
    for size in [64 * 1024, 4096, whole.len()] {
        let mut scan = StreamScan::new();
        let mut heard = Vec::new();
        for piece in whole.as_bytes().chunks(size) {
            heard.extend(scan.push(piece));
        }
        assert_eq!(heard, vec![Heard::Alive, Heard::NewMail], "pieces of {size}");
    }
    // A `<` and then the name over and over, with no tag around any of them: each name is looked at
    // once, a short way back, so 64 KB pieces up to the limit are quick and end as a bad answer.
    let flood = format!("<{}", "xGetStreamingEventsResponseMessage ".repeat(2000));
    let started = std::time::Instant::now();
    let mut scan = StreamScan::new();
    let mut garbled = false;
    for _ in 0..=(MAX_MESSAGE / flood.len() + 1) {
        garbled |= scan.push(flood.as_bytes()).contains(&Heard::Garbled);
    }
    assert!(garbled);
    assert!(started.elapsed() < std::time::Duration::from_secs(10), "took {:?}", started.elapsed());
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(256))]

    #[test]
    fn arbitrary_bytes_in_any_pieces_are_never_a_panic(bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..4096), cuts in proptest::collection::vec(0usize..4096, 0..8)) {
        let mut scan = StreamScan::new();
        let mut at = 0;
        let mut cuts = cuts;
        cuts.sort_unstable();
        for cut in cuts.into_iter().chain([bytes.len()]) {
            let cut = cut.min(bytes.len()).max(at);
            let _ = scan.push(&bytes[at..cut]);
            at = cut;
        }
    }
}
