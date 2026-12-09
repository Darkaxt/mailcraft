// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The list's ready-made views, tighter spacing, the zoom of the message being read and the
//! searches run lately.

use serde_json::{Value, json};

use super::ListView;
use crate::{Pane, Prefs, Session};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

#[test]
fn change_view_sets_the_list_and_the_reading_pane() {
    let mut s = Session::empty();
    assert_eq!(run(&mut s, "view.changeView", json!({}))["value"], "compact", "as it comes");
    let r = run(&mut s, "view.changeView", json!({"value": "preview"}));
    assert_eq!(r["value"], "preview");
    assert_eq!((s.prefs.one_line, s.prefs.preview_lines, s.view.reading_pane), (false, 3, Pane::Off));
    run(&mut s, "view.changeView", json!({"value": "single"}));
    assert_eq!((s.prefs.one_line, s.view.reading_pane), (true, Pane::Right));
    assert_eq!(ListView::of(&s), Some(ListView::Single));
    run(&mut s, "view.changeView", json!({"value": "compact"}));
    assert_eq!((s.prefs.one_line, s.prefs.preview_lines, s.view.reading_pane), (false, 1, Pane::Right));
    // Changed by hand, it is none of them.
    run(&mut s, "view.readingPane", json!({"value": "bottom"}));
    assert_eq!(run(&mut s, "view.changeView", json!({}))["value"], "custom");
    assert!(s.run("view.changeView", &json!({"value": "tiles"})).is_err());
    assert!(s.run("view.changeView", &json!({"value": 3})).is_err());
}

#[test]
fn tighter_spacing_toggles_and_is_kept_in_the_settings() {
    let mut s = Session::empty();
    assert!(!s.prefs.tight_spacing);
    assert_eq!(run(&mut s, "view.density", json!({}))["value"], true);
    assert_eq!(run(&mut s, "view.density", json!({"value": true}))["value"], true);
    let saved = serde_json::to_value(&s.prefs).unwrap();
    assert_eq!(saved["tightSpacing"], true);
    assert!(serde_json::from_value::<Prefs>(saved).unwrap().tight_spacing);
    assert_eq!(run(&mut s, "view.density", json!({}))["value"], false);
    assert!(serde_json::to_value(&s.prefs).unwrap().get("tightSpacing").is_none(), "off is not written");
}
