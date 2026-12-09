// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::sync::FolderChange;

const ME: &str = "ada@example.org";
const URL: &str = "https://secret-host.example.org";

fn round_trip<T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(value: &T) -> String {
    let json = serde_json::to_string(value).unwrap();
    assert_eq!(&serde_json::from_str::<T>(&json).unwrap(), value, "{json}");
    json
}

fn request() -> ZimbraMailRequest {
    ZimbraMailRequest {
        account: 3,
        email: ME.into(),
        url: URL.into(),
        username: "ada".into(),
        trusted: "ab".repeat(32),
        token: "4711".into(),
        changes: vec![FolderChange::Delete { id: "257".into(), shown: Default::default() }],
        background: true,
        ..Default::default()
    }
}

#[test]
fn a_request_round_trips_and_an_empty_one_is_small() {
    round_trip(&request());
    round_trip(&ZimbraFetchRequest { account: 3, email: ME.into(), url: URL.into(), ids: vec!["260".into()], ..Default::default() });
    let json = round_trip(&ZimbraMailRequest::default());
    assert!(!json.contains("trusted") && !json.contains("token") && !json.contains("sends"), "{json}");
}
