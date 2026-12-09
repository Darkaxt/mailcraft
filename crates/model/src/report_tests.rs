// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A problem report: the relay's rules, kept here, and the diagnostics fitted to its room.

use proptest::prelude::*;
use serde_json::Value;

use crate::report::*;

fn report() -> ProblemReport {
    ProblemReport::new("Search stops", "I searched and it stopped", "0.9.0", "linux x86_64", "", Some("### MailCraft diagnostics\n"))
}

#[test]
fn the_body_holds_the_parts_and_the_empty_honeypot_and_nothing_else() {
    let mut r = report();
    r.username = Some("octo-cat".into());
    let body: Value = serde_json::from_str(&r.json().unwrap()).unwrap();
    let keys: Vec<&str> = body.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys.len(), 7, "{keys:?}");
    for k in ["title", "text", "version", "platform", "username", "diagnostics", "website"] {
        assert!(keys.contains(&k), "{k}");
    }
    assert_eq!(body["website"], "");
    assert_eq!(body["username"], "octo-cat");
    // Without a username or diagnostics, they are left out rather than sent empty.
    let r = ProblemReport::new("t", "x", "1", "p", "  ", None);
    let body: Value = serde_json::from_str(&r.json().unwrap()).unwrap();
    assert!(body.get("username").is_none() && body.get("diagnostics").is_none());
}

#[test]
fn a_request_over_the_whole_cap_is_refused_and_the_fullest_window_fits() {
    // The most the window lets through, written as long as JSON writes it, still fits.
    let diagnostics = fit_diagnostics(&"\"\\\n".repeat(60_000));
    let r = ProblemReport {
        title: "\"".repeat(MAX_TITLE),
        text: "我".repeat(MAX_TEXT),
        version: "\"".repeat(MAX_LINE),
        platform: "\"".repeat(MAX_LINE),
        username: Some("a".repeat(39)),
        diagnostics: Some(diagnostics),
    };
    let body = r.json().unwrap();
    assert!(body.len() <= MAX_REQUEST, "{}", body.len());
    // Diagnostics that weren't fitted, and are long in JSON, are refused as a whole.
    let r = ProblemReport { diagnostics: Some("\"".repeat(MAX_DIAGNOSTICS)), ..report() };
    assert_eq!(r.json(), Err(Field::Request));
}

proptest! {
    #[test]
    fn whatever_is_typed_the_report_never_panics_and_what_passes_fits(
        title in ".{0,300}", text in ".{0,800}", user in ".{0,50}", diag in proptest::option::of(".{0,2000}")
    ) {
        let r = ProblemReport::new(&title, &text, "0.9.0", "linux", &user, diag.as_deref());
        if let Ok(body) = r.json() {
            prop_assert!(body.len() <= MAX_REQUEST);
            let v: Value = serde_json::from_str(&body).unwrap();
            prop_assert_eq!(v["website"].as_str(), Some(""));
        }
        let fitted = fit_diagnostics(diag.as_deref().unwrap_or_default());
        prop_assert!(fitted.len() <= MAX_DIAGNOSTICS);
    }
}
