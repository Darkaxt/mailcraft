// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! File › Info › Automatic Replies: what is read, what is to change, and what a server's answer
//! comes to. The server's side is written out by hand, as `mailcraft-net` brings it.

use mailcraft_model::Id;
use serde_json::{Value, json};

use crate::Session;

/// 2026-09-21T13:46:40Z.
const NOW: i64 = 1_790_000_000;

fn session() -> (Session, Id) {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let added = s.run("account.add", &json!({"email": "ada@example.org", "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"})).unwrap();
    (s, added["id"].as_u64().unwrap())
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn server_setting() -> Value {
    json!({
        "status": "scheduled",
        "externalAudience": "contactsOnly",
        "scheduledStartDateTime": {"dateTime": "2026-09-21T08:00:00.0000000", "timeZone": "UTC"},
        "scheduledEndDateTime": {"dateTime": "2026-09-28T09:00:00.0000000", "timeZone": "W. Europe Standard Time"},
        "internalReplyMessage": "<html><head><style>p{color:red}</style></head><body><p>Away until <b>Monday</b>.</p><script>steal()</script><img src=\"https://tracker.example/p.gif\"></body></html>",
        "externalReplyMessage": "<div>Out of the office.</div><div>Ask bo@example.org.</div>",
    })
}

#[test]
fn what_the_server_has_is_kept_as_plain_text() {
    let (mut s, account) = session();
    // Nothing read yet: the window is told to read them.
    let asked = run(&mut s, "account.automaticReplies", json!({"account": account}));
    assert_eq!((asked["known"].clone(), asked["ask"]["account"].as_u64()), (Value::Null, Some(account)));
    // The first account that can have them is the default.
    assert_eq!(run(&mut s, "account.automaticReplies", json!({}))["account"].as_u64(), Some(account));

    let known = run(&mut s, "sync.applyAutomaticReplies", json!({"account": account, "setting": server_setting()}));
    assert_eq!(known["status"], "scheduled");
    assert_eq!(known["audience"], "contactsOnly");
    // Times in the calendar's zone (UTC here); a zone by its Windows name is known.
    assert_eq!((known["start"].as_str(), known["end"].as_str()), (Some("2026-09-21T08:00"), Some("2026-09-28T07:00")));
    // Nothing of the HTML runs, is fetched or is kept: its text alone.
    let internal = known["internal"].as_str().unwrap();
    assert!(internal.contains("Away until Monday."), "{internal}");
    for gone in ["<", "steal", "color:red", "tracker"] {
        assert!(!internal.contains(gone), "{gone} in {internal}");
    }
    assert!(known["external"].as_str().unwrap().contains("Ask bo@example.org."));
    assert_eq!(known["on"].as_bool(), Some(true));
    // What is known is what `account.automaticReplies` says.
    assert_eq!(run(&mut s, "account.automaticReplies", json!({"account": account}))["known"], known);

    // Turned off on the server: off here, and the status bar says nothing.
    let known = run(&mut s, "sync.applyAutomaticReplies", json!({"account": account, "setting": {"status": "disabled"}}));
    assert_eq!(known["on"].as_bool(), Some(false));
    // Never kept in the mailbox: another mailbox knows nothing of them.
    let known = run(&mut s, "sync.applyAutomaticReplies", json!({"account": account, "setting": {"status": "alwaysEnabled"}}));
    assert_eq!(known["on"].as_bool(), Some(true));
    s.replace_mailbox(s.mailbox.clone(), s.path.clone());
    assert!(s.auto_replies.is_empty());
}

#[test]
fn a_change_says_what_changes_in_graphs_names() {
    let (mut s, account) = session();
    run(&mut s, "sync.applyAutomaticReplies", json!({"account": account, "setting": server_setting()}));
    // Always on, with a new reply inside the organisation: the one outside, unchanged, isn't sent.
    let said = run(
        &mut s,
        "account.setAutomaticReplies",
        json!({"account": account, "status": "alwaysEnabled", "internal": "Back on the 28th.\n\n<b>Not</b> before & not after.", "external": "Out of the office.\n\nAsk bo@example.org.", "audience": "contactsOnly"}),
    );
    assert_eq!(said["pending"], "automaticReplies");
    let change = &said["change"];
    assert_eq!(change["status"], "alwaysEnabled");
    let html = change["internalReplyMessage"].as_str().unwrap();
    assert!(html.starts_with("<p>Back on the 28th.</p>") && html.contains("&lt;b&gt;Not&lt;/b&gt; before &amp; not after."), "{html}");
    assert!(change.get("externalReplyMessage").is_none() && change.get("externalAudience").is_none(), "{change}");
    assert!(change.get("scheduledStartDateTime").is_none());
    // Nothing changed here before the server has said so.
    assert_eq!(s.auto_replies.get(&account).map(|k| k.status.code()), Some("scheduled"));

    // During a time range, in the calendar's zone (two hours east here), sent in UTC.
    let mut east = Session::at(crate::sample::mailbox(NOW, 0), NOW, 120);
    let added = run(&mut east, "account.add", json!({"email": "ada@example.org", "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"}));
    let account = added["id"].as_u64().unwrap();
    run(&mut east, "sync.applyAutomaticReplies", json!({"account": account, "setting": {"status": "disabled"}}));
    let said = run(
        &mut east,
        "account.setAutomaticReplies",
        json!({"account": account, "status": "scheduled", "start": "2026-10-01T09:00", "end": "2026-10-08T17:30", "audience": "none"}),
    );
    assert_eq!(said["change"]["scheduledStartDateTime"], json!({"dateTime": "2026-10-01T07:00:00", "timeZone": "UTC"}));
    assert_eq!(said["change"]["scheduledEndDateTime"], json!({"dateTime": "2026-10-08T15:30:00", "timeZone": "UTC"}));
    assert_eq!(said["change"]["externalAudience"], "none");
    // Off: the status alone.
    assert_eq!(
        run(&mut east, "account.setAutomaticReplies", json!({"account": account, "status": "disabled"}))["change"],
        json!({"status": "disabled"})
    );
}
