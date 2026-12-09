// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Opening a mailbox for a window that shows it at once (#519): content files looked for
//! afterwards, and bodies brought in only for the rows the window opens on.

use super::*;

/// The mailbox at `path` opened as `launch` says, with a budget for every body.
fn open_launched(path: &Path, launch: Launch) -> Opened {
    *lock(&shared(path).state) = State::default();
    with_budget(1 << 30, || open_as(path, &OpenProgress::default(), launch).unwrap())
}

#[test]
fn content_files_looked_for_later_are_counted_as_the_opening_would_have() {
    let tmp = Temp::new("checks-later");
    let path = tmp.file();
    let mb = mailbox(24);
    save(&path, &mb).unwrap();
    clear_cache();
    // Two attachments and the text of an old message go missing.
    let gone_files: Vec<Id> =
        mb.messages.values().filter(|m| m.attachments.iter().any(|a| a.name.starts_with("file-"))).map(|m| m.id).take(2).collect();
    for id in &gone_files {
        fs::remove_file(blob_file(&path, &mb.message(*id).unwrap().attachments[0].data)).unwrap();
    }
    let old_text = *newest_first(&mb).iter().rev().find(|id| mb.message(**id).unwrap().body.text.len() > INLINE_MAX).unwrap();
    fs::remove_file(blob_file(&path, mb.message(old_text).unwrap().body.text.as_bytes())).unwrap();
    let rows = Some(3);
    // Looked for while opening, as always: three are missing.
    let now = open_launched(&path, Launch { checks_later: false, rows, park: false });
    assert_eq!((now.unavailable, now.unchecked), (3, false));
    assert_eq!(check_parts(&path).count, 0);
    // Looked for later: none yet, and the same three once they are.
    let later = open_launched(&path, Launch { checks_later: true, rows, park: false });
    assert_eq!((later.unavailable, later.unchecked), (0, true));
    assert_eq!(later.loaded + later.deferred, parts_outside(&mb));
    assert!(later.notice().is_none());
    assert_eq!(check_parts(&path).count, 3);
    // Once only.
    assert_eq!(check_parts(&path).count, 0);
    // Meanwhile the missing text is a body on disk like any other, and says so once it is wanted.
    let mut s = Session::new(later.mailbox);
    s.path = Some(path.clone());
    assert!(s.needs_load_for_display(old_text));
    let err = s.load_for_display(old_text).unwrap_err().to_string();
    assert!(err.contains("missing"), "{err}");
    let m = s.mailbox.message(old_text).unwrap();
    assert!(m.body.text == UNAVAILABLE && m.kept.as_ref().is_some_and(|k| k.failed) && !s.needs_load_for_display(old_text));
    // Saved, the file names what it named, missing or not.
    save(&path, &s.mailbox).unwrap();
    *lock(&shared(&path).state) = State::default();
    assert_eq!(with_budget(1 << 30, || open(&path).unwrap()).unavailable, 3);
}

#[test]
fn a_save_while_content_is_still_to_be_looked_for_is_not_held_up_and_loses_nothing() {
    let tmp = Temp::new("checks-later-save");
    let path = tmp.file();
    let mut mb = mailbox(12);
    save(&path, &mb).unwrap();
    let opened = open_launched(&path, Launch { checks_later: true, rows: Some(2), park: false });
    assert!(opened.unchecked);
    let first = *mb.messages.keys().next().unwrap();
    mb.message_mut(first).unwrap().read = true;
    let mut theirs = opened.mailbox;
    Arc::make_mut(theirs.messages.get_mut(&first).unwrap()).read = true;
    assert!(!save(&path, &theirs).unwrap().compacted);
    assert_eq!(check_parts(&path).count, 0);
    assert!(whole(&path) == mb);
}

#[test]
fn headless_open_validates_without_warming_bodies_and_reads_them_on_demand() {
    let tmp = Temp::new("headless-lazy");
    let path = tmp.file();
    let original = mailbox(24);
    save(&path, &original).unwrap();
    let disk = fs::read(&path).unwrap();
    clear_cache();
    *lock(&shared(&path).state) = State::default();
    let opened = open_for_headless(&path, &OpenProgress::default()).unwrap();
    assert!(opened.unchecked);
    let mut session = Session::new(opened.mailbox);
    session.path = Some(path.clone());
    let outside: Vec<_> = original.messages.iter().filter(|(_, m)| body_outside(m) > 0).map(|(id, _)| *id).collect();
    assert!(!outside.is_empty());
    assert!(outside.iter().all(|id| session.mailbox.message(*id).unwrap().body_is_kept()));
    assert_eq!(check_content_later(&path).count, 0);
    assert!(bodies_later(&path).is_empty(), "validation consumed the warm-up plan without retaining its payload");
    assert_eq!(cached_bytes(), 0, "validation must not populate the fetched-content cache");
    assert!(outside.iter().all(|id| session.mailbox.message(*id).unwrap().body_is_kept()));
    for id in outside {
        let loaded = session.loaded_message(id).unwrap();
        let expected = original.message(id).unwrap();
        assert_eq!(loaded.body, expected.body);
        assert_eq!(loaded.attachments, expected.attachments);
        assert!(session.mailbox.message(id).unwrap().body_is_kept(), "read-only requests must not retain every fetched body in the mailbox");
    }
    save(&path, &session.mailbox).unwrap();
    assert_eq!(fs::read(&path).unwrap(), disk, "inspection and validation must not rewrite the mailbox");
    assert!(whole(&path) == original, "all offline content survives save/reopen");
}

#[test]
fn headless_validation_preserves_missing_and_damaged_body_diagnostics() {
    let tmp = Temp::new("headless-damage");
    let path = tmp.file();
    let original = mailbox(24);
    save(&path, &original).unwrap();
    clear_cache();
    let ids: Vec<_> = original.messages.iter().filter(|(_, m)| m.body.text.len() > INLINE_MAX).map(|(id, _)| *id).take(2).collect();
    let damaged = blob_file(&path, original.message(ids[0]).unwrap().body.text.as_bytes());
    let mut bytes = fs::read(&damaged).unwrap();
    bytes[0] ^= 1;
    fs::write(damaged, bytes).unwrap();
    fs::remove_file(blob_file(&path, original.message(ids[1]).unwrap().body.text.as_bytes())).unwrap();
    let normal = open_launched(&path, Launch::default());
    assert_eq!(normal.unavailable, 2);
    *lock(&shared(&path).state) = State::default();
    let opened = open_for_headless(&path, &OpenProgress::default()).unwrap();
    let missing = check_content_later(&path);
    assert_eq!(missing.count, normal.unavailable);
    assert_eq!(check_content_later(&path).count, 0, "diagnostics are consumed once");
    let mut session = Session::new(opened.mailbox);
    session.path = Some(path);
    session.mark_unavailable(&missing.refs);
    for id in ids {
        assert_eq!(session.mailbox.message(id).unwrap().body.text, UNAVAILABLE);
    }
}

#[test]
fn headless_lists_load_snippets_only_for_returned_rows_without_loading_attachments() {
    let tmp = Temp::new("headless-list-snippet");
    let path = tmp.file();
    let original = mailbox(24);
    save(&path, &original).unwrap();
    clear_cache();
    *lock(&shared(&path).state) = State::default();
    let opened = open_for_headless(&path, &OpenProgress::default()).unwrap();
    let mut session = Session::new(opened.mailbox);
    session.path = Some(path.clone());
    assert_eq!(check_content_later(&path).count, 0);
    let before = fs::read(&path).unwrap();
    let listed = session.run("mail.list", &json!({"folder": original.inbox().unwrap(), "limit": 1})).unwrap();
    let row = &listed["messages"][0];
    let id = row["id"].as_u64().unwrap();
    let expected = crate::list::preview(original.message(id).unwrap(), 140);
    assert!(!expected.is_empty());
    assert_eq!(row["snippet"], expected);
    for (other, message) in &session.mailbox.messages {
        if *other != id && body_outside(original.message(*other).unwrap()) > 0 {
            assert!(message.body_is_kept(), "unrequested row {other} remains lazy");
        }
        for attachment in &message.attachments {
            if attachment.size() > INLINE_MAX {
                assert!(!attachment.is_loaded(), "list previews do not fetch attachments");
            }
        }
    }
    assert!(!session.dirty);
    assert_eq!(fs::read(&path).unwrap(), before);
    // The same body-only query must find the same rows as a fully loaded opening.
    let mut loaded = Session::new(original);
    let query = json!({"folder": loaded.mailbox.inbox().unwrap(), "query": "body:quarter", "limit": 100});
    let expected = loaded.run("mail.list", &query).unwrap();
    let actual = session.run("mail.list", &query).unwrap();
    assert_eq!(actual["total"], expected["total"]);
    let ids = |result: &serde_json::Value| result["messages"].as_array().unwrap().iter().map(|row| row["id"].clone()).collect::<Vec<_>>();
    assert_eq!(ids(&actual), ids(&expected));
}
