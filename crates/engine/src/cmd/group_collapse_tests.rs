// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Collapsing the message list's groups (#929): a collapsed group is one row, its heading with how
//! many messages it has. That row is the switch that expands the group again and stands for no
//! message, so no command acts on it; the groups are kept for each folder, Left and Right
//! collapse and expand them, and a search shows every group whole.

use std::collections::BTreeSet;

use mailcraft_model::Id;
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::list::Row;
use crate::{Prefs, Session, sample};

fn now() -> i64 {
    DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0)
}

/// How a date group headed `group` is kept when it is collapsed (#2289).
fn date(group: &str) -> String {
    Prefs::group_key("date", group)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// The sample's Inbox with nothing selected, and a group of it with two messages or more.
fn inbox() -> (Session, String) {
    let mut s = Session::at(sample::mailbox(now(), 0), now(), 0);
    run(&mut s, "folder.select", json!({"kind": "inbox"}));
    s.sel.clear_messages();
    let group = groups(&s.rows()).into_iter().find(|(_, n)| *n >= 2).map(|(g, _)| g).expect("a group of two messages or more");
    (s, group)
}

/// Each group of `rows` with how many messages its rows stand for.
fn groups(rows: &[Row]) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for r in rows.iter().filter(|r| r.under.is_none()) {
        if let Some(g) = &r.group {
            out.push((g.clone(), 0));
        }
        if let Some(last) = out.last_mut() {
            last.1 += r.members.len();
        }
    }
    out
}

fn members(rows: &[Row]) -> BTreeSet<Id> {
    rows.iter().filter(|r| r.under.is_none()).flat_map(|r| r.members.iter().copied()).collect()
}

/// A collapsed group is one row: its heading, the number of its messages, and all of them as its
/// members; the other groups and every message of the list are as they were, and expanding gives
/// the same rows back.
#[test]
fn a_collapsed_group_is_one_row_for_all_its_messages() {
    let (mut s, group) = inbox();
    let before = s.rows().to_vec();
    let count = groups(&before).into_iter().find(|(g, _)| *g == group).unwrap().1;
    let answer = run(&mut s, "view.collapseGroup", json!({"group": group}));
    assert_eq!(answer["collapsed"], json!([group]));
    let rows = s.rows().to_vec();
    let folded: Vec<&Row> = rows.iter().filter(|r| r.folded.is_some()).collect();
    assert_eq!(folded.len(), 1);
    assert_eq!((folded[0].group.as_deref(), folded[0].folded, folded[0].members.len()), (Some(group.as_str()), Some(count), count));
    assert_eq!(members(&rows), members(&before), "every message is still listed, in the group's row");
    assert_eq!(groups(&rows), groups(&before), "the groups and their counts stay");
    assert_eq!(crate::list::listed(&rows), crate::list::listed(&before), "the list's count stays");

    run(&mut s, "view.expandGroup", json!({"group": group}));
    assert_eq!(s.rows().to_vec(), before);
    assert!(s.prefs.collapsed_groups.is_empty(), "nothing is kept for a folder with no collapsed group");
}

/// The groups are kept for each folder: another folder shows its own whole, and coming back finds
/// the group collapsed; the choice is in the settings that are saved.
#[test]
fn collapsed_groups_are_kept_for_each_folder() {
    let (mut s, group) = inbox();
    let inbox_id = s.view.folder;
    run(&mut s, "view.collapseGroup", json!({"group": group}));
    run(&mut s, "folder.select", json!({"kind": "sent"}));
    assert!(s.rows().iter().all(|r| r.folded.is_none()));
    run(&mut s, "folder.select", json!({"id": inbox_id}));
    assert!(s.rows().iter().any(|r| r.folded.is_some()));

    let saved = serde_json::to_value(&s.prefs).unwrap();
    let key = date(&group);
    assert_eq!(saved["collapsedGroupKeys"][inbox_id.to_string()], json!([key]), "kept with its kind (#2289)");
    assert!(saved.get("collapsedGroups").is_none(), "where a MailCraft from before kinds reads headings, nothing is written");
    let back: Prefs = serde_json::from_value(saved).unwrap();
    assert!(back.is_collapsed(inbox_id, &key));
    // Settings from before there was any: nothing is collapsed.
    assert!(serde_json::from_value::<Prefs>(json!({})).unwrap().collapsed_groups.is_empty());
}
