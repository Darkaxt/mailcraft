// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The budget a mailbox file is read within: every list element, map entry and compound value at
//! any depth is charged as it is read, and a read past the budget stops with its reason.

use crate::Mailbox;
use crate::load_limit::{Budget, TOO_MUCH, read_json};

/// A one-message mailbox whose `field` is a list of `n` copies of `element`.
fn one_message_with(field: &str, element: &str, n: usize) -> String {
    let list = vec![element; n].join(",");
    format!(r#"{{"version":1,"messages":{{"1":{{"{field}":[{list}]}}}}}}"#)
}

#[test]
fn lists_inside_a_message_are_charged_element_by_element() {
    for (field, element) in
        [("attachments", "{}"), ("to", r#"{"email":""}"#), ("references", r#""""#), ("categories", r#""""#), ("headers", r#"["",""]"#)]
    {
        let json = one_message_with(field, element, 100_000);
        let budget = Budget::new(usize::MAX, 4 << 20);
        let e = read_json::<Mailbox>(json.as_bytes(), &budget).unwrap_err().to_string();
        assert!(e.contains(TOO_MUCH), "{field}: {e}");
        assert_eq!(budget.spent(), Some(TOO_MUCH), "{field}");
        // With room, it reads.
        let budget = Budget::new(usize::MAX, 1 << 30);
        assert!(read_json::<Mailbox>(json.as_bytes(), &budget).is_ok(), "{field}");
    }
}

#[test]
fn deep_nesting_is_refused_by_the_parser_on_a_small_thread() {
    let mut json = String::from(r#"{"accounts":[{"kind":"later","extra":"#);
    json.push_str(&"[".repeat(10_000));
    json.push_str(&"]".repeat(10_000));
    json.push_str("}]}");
    let read = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || read_json::<Mailbox>(json.as_bytes(), &Budget::new(usize::MAX, 1 << 30)).is_err())
        .unwrap()
        .join()
        .unwrap();
    assert!(read);
}

#[test]
fn a_charge_refused_inside_a_lenient_field_refuses_the_read() {
    // `synced` is read leniently: a refusal while it is read must not leave it out of a mailbox
    // that then reads, to be saved without it.
    let message = crate::Message {
        subject: "Kept".into(),
        synced: Some(crate::sync::RemoteFlags { uid: 7, ..Default::default() }),
        server: Some(Default::default()),
        moving_out: Some(Default::default()),
        answers: Some(Default::default()),
        ..Default::default()
    };
    let json = format!(r#"{{"version":1,"messages":{{"1":{}}}}}"#, serde_json::to_string(&message).unwrap());
    let whole = Budget::new(usize::MAX, u64::MAX);
    read_json::<Mailbox>(json.as_bytes(), &whole).unwrap();
    let cost = u64::MAX - whole.bytes_left();
    let mut read = 0;
    for room in 0..=cost {
        let budget = Budget::new(usize::MAX, room);
        if let Ok(mb) = read_json::<Mailbox>(json.as_bytes(), &budget) {
            read += 1;
            let m = mb.messages.values().next().unwrap();
            assert!(
                m.synced.is_some() && m.server.is_some() && m.moving_out.is_some() && m.answers.is_some(),
                "{room} of {cost}: read without a field"
            );
        }
    }
    assert!(read >= 1);
}

#[test]
fn rule_lists_are_charged_as_read() {
    // The lists #566 adds to a rule, a waiting message and its marks.
    let n = 200_000;
    let words = vec![r#""""#; n].join(",");
    let parts = vec![r#"{"type":"hasAttachment"}"#; n].join(",");
    let waiting = vec!["{}"; n].join(",");
    let cases = [
        // Words of a condition, "value" after "type" and before it (buffered by the tagged enum).
        format!(r#"{{"rules":[{{"conditions":[{{"type":"bodyContains","value":[{words}]}}]}}]}}"#),
        format!(r#"{{"rules":[{{"conditions":[{{"value":[{words}],"type":"bodyContains"}}]}}]}}"#),
        format!(r#"{{"rules":[{{"exceptions":[{{"type":"category","value":[{words}]}}]}}]}}"#),
        format!(r#"{{"rules":[{{"exceptions":[{parts}]}}]}}"#),
        format!(r#"{{"messages":{{"1":{{"rulesWaiting":{{"rules":[{waiting}]}}}}}}}}"#),
        format!(r#"{{"messages":{{"1":{{"rulesWaiting":{{"marked":{{"categories":[{words}]}}}}}}}}}}"#),
    ];
    for (i, json) in cases.iter().enumerate() {
        let budget = Budget::new(usize::MAX, 4 << 20);
        let e = read_json::<Mailbox>(json.as_bytes(), &budget).map(|_| ()).unwrap_err().to_string();
        assert!(e.contains(TOO_MUCH), "case {i}: {e}");
        assert!(read_json::<Mailbox>(json.as_bytes(), &Budget::new(usize::MAX, 1 << 30)).is_ok(), "case {i} with room");
    }
}
