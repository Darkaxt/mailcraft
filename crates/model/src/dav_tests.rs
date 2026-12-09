// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

#[test]
fn unknown_permissions_never_imply_write_access() {
    let c: Collection = serde_json::from_str(r#"{"account":7,"href":"/calendar/"}"#).unwrap();
    assert!(c.read_only);
    assert_eq!(c.account, 7);
}
