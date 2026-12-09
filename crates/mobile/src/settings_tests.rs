// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use serde_json::{Value, json};

use crate::fake_tests::{block_on, sample_core};
use crate::settings::*;
use crate::{Core, CoreError};

fn exec(core: &Core, id: &str, params: Value) -> Value {
    serde_json::from_str(&block_on(core.execute(id.to_string(), params.to_string())).unwrap()).unwrap()
}

/// A Microsoft account of the invented kind, made as a sign-in makes it.
fn microsoft(core: &Core, email: &str) -> u64 {
    let made = exec(
        core,
        "account.add",
        json!({"email": email, "name": "Ada", "displayName": "Ada", "kind": "microsoft", "auth": "oauth2", "provider": "microsoft", "keepOffline": MOBILE_KEEP_OFFLINE}),
    );
    made["id"].as_u64().unwrap()
}

#[test]
fn device_settings_start_off_and_round_trip() {
    let off = default_device_settings();
    assert!(!off.new_mail_only && !off.primary_only);
    assert!(off.reminders);
    let on = DeviceSettings { new_mail_only: true, primary_only: true, reminders: false };
    assert_eq!(parse_device_settings(device_settings_json(on)), on);
    assert_eq!(parse_device_settings(device_settings_json(off)), off);
}

#[test]
fn device_settings_that_have_gone_wrong_turn_nothing_on() {
    let off = default_device_settings();
    for junk in ["", "{", "[]", "null", "\"yes\"", "{\"newMailOnly\":\"true\"}", "{\"primaryOnly\":1}", "{\"newMailOnly\":null}"] {
        assert_eq!(parse_device_settings(junk.to_string()), off, "{junk}");
    }
    // Too long to be what the app wrote.
    let long = format!("{{\"newMailOnly\":true,\"x\":\"{}\"}}", "a".repeat(20_000));
    assert_eq!(parse_device_settings(long), off);
    // One field right and one wrong: the right one stands.
    let some = parse_device_settings("{\"primaryOnly\":true,\"newMailOnly\":5,\"extra\":[1]}".to_string());
    assert!(some.primary_only && !some.new_mail_only);
}

#[test]
fn keep_offline_refuses_what_is_not_a_window_or_an_account() {
    let core = sample_core();
    let account = microsoft(&core, "ada@example.org");
    for code in ["", "forever", "1M ", "../../x", "1m; drop"] {
        let r = block_on(core.set_keep_offline(account, code.to_string()));
        // (The engine reads a code in any case and trimmed: that is a window, the rest are not.)
        if code.trim().eq_ignore_ascii_case("1m") {
            assert!(r.is_ok());
        } else {
            assert!(matches!(r, Err(CoreError::BadRequest { .. })), "{code}");
        }
    }
    assert!(matches!(block_on(core.set_keep_offline(u64::MAX, "1m".into())), Err(CoreError::BadRequest { .. })));
    assert!(matches!(block_on(core.keep_offline(u64::MAX)), Err(CoreError::BadRequest { .. })));
    assert!(matches!(block_on(core.offline_freed(u64::MAX, "1m".into())), Err(CoreError::BadRequest { .. })));
    assert!(matches!(block_on(core.offline_freed(account, "x".into())), Err(CoreError::BadRequest { .. })));
}

#[test]
fn a_signature_is_the_accounts_own_and_goes_through_the_engines_commands() {
    let core = sample_core();
    let ada = microsoft(&core, "ada@example.org");
    let bo = microsoft(&core, "bo@example.org");
    assert_eq!(block_on(core.account_signature(ada)).unwrap(), AccountSignature { text: String::new(), editable: true });
    block_on(core.set_account_signature(ada, "Ada\nExample Org".into())).unwrap();
    block_on(core.set_account_signature(bo, "Bo".into())).unwrap();
    assert_eq!(block_on(core.account_signature(ada)).unwrap().text, "Ada\nExample Org");
    assert_eq!(block_on(core.account_signature(bo)).unwrap().text, "Bo");
    // The engine has them under the addresses, for new messages and for replies.
    let listed = exec(&core, "account.list", json!({})).to_string();
    assert!(listed.contains("\"signature\":\"ada@example.org\"") && listed.contains("\"replySignature\":\"ada@example.org\""), "{listed}");
    // Changing one leaves the other.
    block_on(core.set_account_signature(ada, "Ada B.".into())).unwrap();
    assert_eq!(block_on(core.account_signature(ada)).unwrap().text, "Ada B.");
    assert_eq!(block_on(core.account_signature(bo)).unwrap().text, "Bo");
    // White space only takes it away, for that account alone.
    block_on(core.set_account_signature(ada, " \n ".into())).unwrap();
    assert_eq!(block_on(core.account_signature(ada)).unwrap().text, "");
    assert_eq!(block_on(core.account_signature(bo)).unwrap().text, "Bo");
    // And taking away what is not there is no error.
    block_on(core.set_account_signature(ada, String::new())).unwrap();
}
