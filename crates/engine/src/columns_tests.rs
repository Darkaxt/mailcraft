// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #344: column commands, saved settings and metadata-only sort keys.
use super::*;
use crate::{Prefs, sample};

const NOW: i64 = 1_791_993_600;
fn session() -> Session {
    Session::at(sample::mailbox(NOW, 0), NOW, 0)
}

#[test]
fn configuring_columns_is_atomic_and_preserves_mail_and_selection() {
    let mut s = session();
    let mailbox = s.mailbox.clone();
    let selection = s.sel.clone();
    let want = json!({"enabled": true, "items": [{"column":"subject","width":300},{"column":"from","width":180}]});
    assert_eq!(s.run("view.columns", &want).unwrap(), want);
    let before = s.prefs.columns.clone();
    for bad in [
        json!({"enabled":"yes"}),
        json!({"items":[]}),
        json!({"items":[{"column":"from","width":100}]}),
        json!({"items":[{"column":"subject","width":0}]}),
        json!({"items":[{"column":"future","width":100}]}),
        json!({"items":[{"width":100}]}),
        json!({"items":[{"column":"subject"}]}),
        json!({"items":[{"column":"subject","width":100},{"column":"subject","width":200}]}),
    ] {
        assert!(s.run("view.columns", &bad).is_err(), "{bad}");
        assert_eq!(s.prefs.columns, before);
    }
    assert_eq!(s.mailbox, mailbox);
    assert_eq!(s.sel, selection);
    assert!(!s.can_undo());
    assert_eq!(s.run("view.columns", &json!({})).unwrap(), want);
}

#[test]
fn old_and_future_preferences_keep_a_usable_column_layout() {
    let old: Prefs = serde_json::from_value(json!({"oneLine":true})).unwrap();
    assert!(!old.columns.enabled);
    assert_eq!(old.columns, Columns::default());
    let mut future: Columns = serde_json::from_value(
        json!({"enabled":true,"items":[{"column":"future","width":50},{"column":"from","width":0},{"column":"from","width":65535},{"column":"size"}]}),
    )
    .unwrap();
    future.sanitize();
    // A column written without a width has its own.
    assert_eq!(future.items, vec![ColumnSpec { column: Column::From, width: 36 }, ColumnSpec::new(Column::Size), ColumnSpec::new(Column::Subject)]);
    let back: Columns = serde_json::from_value(json!(future)).unwrap();
    assert_eq!(back, future);
    // An arrangement a later build saved reads as By Date; the rest of the view stays.
    let view: crate::ViewState = serde_json::from_value(json!({"sort": "future", "sortDescending": true, "conversations": true})).unwrap();
    assert_eq!((view.sort, view.sort_descending, view.conversations), (SortBy::Date, true, true));
    let view: crate::ViewState = serde_json::from_value(json!({"sort": "flag"})).unwrap();
    assert_eq!(view.sort, SortBy::Flag);
    for saved in [json!({"sort": null}), json!({"sort": 3}), json!({})] {
        assert_eq!(serde_json::from_value::<crate::ViewState>(saved).unwrap().sort, SortBy::Date);
    }
}
