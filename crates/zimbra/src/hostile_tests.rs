// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Whatever a server answers, the readers never panic, and what they take is held to its sizes.

use proptest::prelude::*;
use serde_json::{Value, json};

use crate::error::Error;
use crate::http::HttpResponse;
use crate::{auth, delta, fetch, folders, items};

fn answer(status: u16, body: &Value) -> HttpResponse {
    HttpResponse::new(status, body.to_string().into_bytes())
}

fn junk() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| json!(n)),
        ".{0,12}".prop_map(Value::String),
        prop_oneof![Just("1"), Just("2"), Just("257"), Just("message"), Just("appointment"), Just("u,f")].prop_map(|s| json!(s)),
    ];
    leaf.prop_recursive(6, 300, 8, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
            prop::collection::btree_map(
                prop_oneof![
                    Just("Body"),
                    Just("Fault"),
                    Just("folder"),
                    Just("id"),
                    Just("name"),
                    Just("view"),
                    Just("m"),
                    Just("e"),
                    Just("f"),
                    Just("deleted"),
                    Just("ids"),
                    Just("token"),
                    Just("authToken"),
                    Just("_content"),
                    Just("more"),
                    Just("GetFolderResponse"),
                    Just("SearchResponse"),
                    Just("SyncResponse"),
                    Just("AuthResponse")
                ]
                .prop_map(String::from),
                inner,
                0..6
            )
            .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

proptest! {
    #[test]
    fn hostile_answers_never_panic(body in junk(), status in prop_oneof![Just(200u16), Just(500u16), Just(503u16), any::<u16>()]) {
        let response = answer(status, &body);
        let _ = auth::answer(&response);
        let _ = folders::answer(&response);
        let _ = items::answer(&response);
        let _ = items::probe_answer(&response, "257");
        let _ = delta::answer(&response, false);
        let _ = delta::answer(&response, true);
        let _ = fetch::answer(&response);
        let wrapped = answer(status, &json!({"Body": {"GetFolderResponse": body.clone(), "SearchResponse": body.clone(), "SyncResponse": body}}));
        let _ = folders::answer(&wrapped);
        let _ = items::answer(&wrapped);
        let _ = delta::answer(&wrapped, false);
    }
}

#[test]
fn an_item_with_no_folder_is_unreadable_not_removed() {
    // A summary that names the item but not the folder that holds it can't tell the run moved
    // or removed: answered as an empty folder, the run would count it deleted and move its
    // token on past the change, so the whole answer is refused.
    let found = answer(200, &json!({"Body": {"SearchResponse": {"m": [{"id": "257", "su": "where am I"}]}}}));
    assert_eq!(items::answer(&found), Err(Error::Unreadable));
    // A folder the item says is another mailbox's passes it over, like a foreign id does.
    let foreign = answer(200, &json!({"Body": {"SearchResponse": {"m": [{"id": "257", "l": "998:2", "su": "not ours"}]}}}));
    assert_eq!(items::answer(&foreign).unwrap().messages.len(), 0);
    // A `more` that is no flag can't tell the page ends the read either: read off, the run
    // would count what it never listed as gone.
    let tail = answer(200, &json!({"Body": {"SearchResponse": {"more": {}, "m": [{"id": "257", "l": "2"}]}}}));
    assert_eq!(items::answer(&tail), Err(Error::Unreadable));
    let tail = answer(200, &json!({"Body": {"SyncResponse": {"more": {}, "token": "5"}}}));
    assert_eq!(delta::answer(&tail, false), Err(Error::Unreadable));
}

#[test]
fn a_deleted_note_is_a_typed_deletion_that_removes_no_mail() {
    // `note` (Zimbra's `MailConstants.E_NOTE`) is one of the types `SyncResponse`'s `deleted`
    // breaks down by: unread, a delta that deletes a note would never be gone on from.
    let only = answer(200, &json!({"Body": {"SyncResponse": {"token": "6", "deleted": [{"ids": "500", "note": [{"ids": "500"}]}]}}}));
    let delta = delta::answer(&only, false).unwrap();
    assert!(delta.deleted.is_empty() && delta.token == "6");
    let odd = answer(200, &json!({"Body": {"SyncResponse": {"token": "6", "deleted": [{"ids": "500", "note": [{"ids": "5 00"}]}]}}}));
    assert_eq!(delta::answer(&odd, false), Err(Error::Unreadable));
}
