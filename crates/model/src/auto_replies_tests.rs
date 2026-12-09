// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The automatic replies as data: Graph's names, and what is too long or not one line cut.

use serde_json::json;

use crate::auto_replies::{AutoReplies, AutoReplyStatus, ExternalAudience};

#[test]
fn graph_names_come_and_go_as_they_are() {
    let graph = json!({
        "status": "scheduled",
        "externalAudience": "contactsOnly",
        "scheduledStartDateTime": {"dateTime": "2026-11-02T08:00:00.0000000", "timeZone": "UTC"},
        "scheduledEndDateTime": {"dateTime": "2026-11-09T08:00:00.0000000", "timeZone": "Pacific Standard Time"},
        "internalReplyMessage": "<p>Away</p>",
        "externalReplyMessage": "<p>Out</p>",
    });
    let read: AutoReplies = serde_json::from_value(graph.clone()).unwrap();
    assert_eq!(read.status, Some(AutoReplyStatus::Scheduled));
    assert_eq!(read.external_audience, Some(ExternalAudience::ContactsOnly));
    assert_eq!(read.scheduled_end_date_time.as_ref().map(|t| t.time_zone.as_str()), Some("Pacific Standard Time"));
    assert_eq!(serde_json::to_value(&read).unwrap(), graph);
    // A change says only what changes.
    let change = AutoReplies { status: Some(AutoReplyStatus::Disabled), ..Default::default() };
    assert_eq!(serde_json::to_value(&change).unwrap(), json!({"status": "disabled"}));
    assert!(AutoReplies::default().is_empty() && !change.is_empty());
    for (name, status) in [("ALWAYSENABLED", AutoReplyStatus::AlwaysEnabled), (" disabled ", AutoReplyStatus::Disabled)] {
        assert_eq!(AutoReplyStatus::parse(name), Some(status));
    }
    assert_eq!(AutoReplyStatus::parse("sometimes"), None);
    assert_eq!(ExternalAudience::parse("ALL"), Some(ExternalAudience::All));
    assert_eq!(ExternalAudience::parse(""), None);
}
