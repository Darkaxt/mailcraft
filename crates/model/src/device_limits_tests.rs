// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use crate::Mailbox;
use crate::device_limits::*;

#[test]
fn limits_from_a_file_are_clamped_and_junk_reads_as_none() {
    let l = DeviceLimits { storage: 1, messages: u64::MAX, defaults: 7 }.clamped();
    assert_eq!((l.storage, l.messages, l.defaults), (MIN_STORAGE, MAX_MESSAGES, 7));
    let mut mb = Mailbox::with_local_account("avery@mail.example", "Avery");
    mb.device_limits = Some(DeviceLimits::phone(Some(64 << 20)));
    let json = serde_json::to_value(&mb).unwrap();
    let back: Mailbox = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(back.device_limits, mb.device_limits);
    let mut junk = json;
    junk["deviceLimits"] = serde_json::json!("lots");
    let back: Mailbox = serde_json::from_value(junk).unwrap();
    assert_eq!(back.device_limits, None, "what isn't limits is none");
    // A computer's mailbox writes nothing of them.
    let plain = serde_json::to_value(Mailbox::with_local_account("a@example.org", "A")).unwrap();
    assert!(plain.get("deviceLimits").is_none());
}
