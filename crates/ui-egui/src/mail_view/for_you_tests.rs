// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! fork: For you as a list of its own above the list, with its heading, divider and tags, Folder &
//! subject rows, and the reading pane hidden while nothing is selected.

use mailcraft_engine::Session;
use mailcraft_model::Address;
use serde_json::json;

use super::*;
use crate::Services;

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;

type Window = egui_kittest::Harness<'static, MailApp>;

fn app() -> MailApp {
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    app.overlay_scroll_bars = false;
    app
}

fn window(app: MailApp) -> Window {
    let mut harness = egui_kittest::Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size(vec2(1280.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, app: &mut MailApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
    harness.run_steps(4);
    let _ = harness.state_mut().execute("ui.dismissReminder", json!({"all": true}));
    harness.run_steps(3);
    harness
}

fn click_at(harness: &mut Window, pos: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        harness.step();
    }
    harness.run_steps(3);
}

fn drawn(harness: &mut Window) -> Vec<(Row, Rect)> {
    let rows = harness.state_mut().session.rows();
    rows.iter().filter_map(|row| harness.state().hit.rect("message", row.id).map(|rect| (row.clone(), rect))).collect()
}

fn folder_named(app: &MailApp, name: &str) -> Id {
    app.session.mailbox.folders.iter().find(|f| f.name == name).map(|f| f.id).unwrap()
}

/// An unread message of today in `folder`, from someone never heard from before.
fn new_mail(app: &mut MailApp, folder: Id, from: &str) -> Id {
    let at = NOW - 3_600;
    let m = Message {
        folder,
        from: Address { name: String::new(), email: from.into() },
        subject: format!("Hello from {from}"),
        date: at,
        received: at,
        read: true,
        ..Default::default()
    };
    let id = app.session.mailbox.add_message(m).unwrap();
    // (A read mark alone carries the list through as it was: the mailbox changed first.)
    app.session.mailbox_changed();
    app.execute("mail.markUnread", json!({"ids": [id]})).unwrap();
    id
}

fn for_you_on(app: &mut MailApp) {
    app.execute("forYou.settings", json!({"allMail": true, "inbox": true})).unwrap();
    app.execute("view.allMail", json!({})).unwrap();
}

#[test]
fn the_header_shows_for_you_and_opens_the_settings() {
    let mut a = app();
    // The sample's own unread mail read, so that the section holds only the message added (it
    // would otherwise be among many newer ones, past the cap or the window's bottom).
    let ids: Vec<Id> = a.session.mailbox.messages.values().map(|m| m.id).collect();
    for id in ids {
        a.session.mailbox.message_mut(id).unwrap().read = true;
    }
    a.session.mailbox_changed();
    for_you_on(&mut a);
    let inbox = a.session.mailbox.inbox().unwrap();
    let new = new_mail(&mut a, inbox, "ana@people.example");
    let mut harness = window(a);
    let rows = drawn(&mut harness);
    assert!(rows.iter().any(|(r, _)| r.id == new && r.for_you.is_some()));
    assert_eq!(rows.first().and_then(|(r, _)| r.group.as_deref()), Some(mailcraft_engine::for_you::HEADING));
    let gear = harness.state().hit.rect("forYouGear", 0).expect("the section's gear");
    assert!(!harness.state().ui.backstage);
    click_at(&mut harness, gear.center());
    harness.run_steps(3);
    // v0.12.47: File › For you, a page as Options is.
    assert!(harness.state().ui.backstage);
    assert_eq!(harness.state().ui.backstage_page, crate::for_you_view::PAGE);
    assert!(harness.state().hit.rect("forYouCap", 0).is_some());
}

/// The sample with all of its mail read and `n` new senders' unread mail of today, For you on.
fn with_new_senders(n: usize) -> (MailApp, Vec<Id>) {
    let mut a = app();
    let ids: Vec<Id> = a.session.mailbox.messages.values().map(|m| m.id).collect();
    for id in ids {
        a.session.mailbox.message_mut(id).unwrap().read = true;
    }
    a.session.mailbox_changed();
    for_you_on(&mut a);
    a.execute("forYou.settings", json!({"cap": 0})).unwrap();
    let inbox = a.session.mailbox.inbox().unwrap();
    let new = (0..n).map(|i| new_mail(&mut a, inbox, &format!("person{i}@people.example"))).collect();
    (a, new)
}

fn drag(harness: &mut Window, from: egui::Pos2, by: f32) {
    harness.event(egui::Event::PointerMoved(from));
    harness.step();
    harness.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    harness.step();
    for k in 1..=6 {
        harness.event(egui::Event::PointerMoved(from + vec2(0.0, by * k as f32 / 6.0)));
        harness.step();
    }
    let to = from + vec2(0.0, by);
    harness.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    harness.run_steps(3);
}

#[test]
fn for_you_is_a_list_of_its_own_above_the_list() {
    // v0.12.45: both lists in view at once; the list below still lists For you's mail.
    let (a, new) = with_new_senders(3);
    let harness = window(a);
    let divider = harness.state().hit.rect("forYouDivider", 0).expect("For you's divider");
    for id in &new {
        let up = harness.state().hit.rect("forYouMessage", *id).expect("a row in For you");
        assert!(up.max.y <= divider.min.y + 0.5, "{up:?} above {divider:?}");
        let below = harness.state().hit.rect("message", *id).expect("its row in the list below");
        assert!(below.min.y >= divider.max.y - 0.5, "{below:?} below {divider:?}");
        let tag = harness.state().hit.rect("forYouTag", *id).expect("the row's tag");
        assert!(up.contains_rect(tag));
    }
}

#[test]
fn for_you_is_the_headers_title_and_mails_heads_the_list_below() {
    // v0.12.46: For you's title where the tabs were; All and Unread on the Mails heading.
    let (a, new) = with_new_senders(2);
    let mut harness = window(a);
    let gear = harness.state().hit.rect("forYouGear", 0).expect("For you's title and gear");
    let up = harness.state().hit.rect("forYouMessage", new[0]).unwrap();
    assert!(gear.max.y <= up.min.y, "{gear:?} over {up:?}");
    let divider = harness.state().hit.rect("forYouDivider", 0).unwrap();
    let mails = harness.state().hit.rect("mailsHeading", 0).expect("the Mails heading");
    assert!(mails.min.y >= divider.max.y - 0.5, "{mails:?} under {divider:?}");
    let below = harness.state().hit.rect("message", new[0]).unwrap();
    assert!(below.min.y >= mails.max.y - 0.5, "{below:?} under {mails:?}");
    for n in [0, 1] {
        let tab = harness.state().hit.rect("listTab", n).expect("All and Unread on the Mails heading");
        assert!(tab.min.y >= mails.min.y && tab.max.y <= mails.max.y + 0.5, "{tab:?} in {mails:?}");
    }
    let unread = harness.state().hit.rect("listTab", 1).unwrap();
    click_at(&mut harness, unread.center());
    assert_eq!(harness.state().session.view.filter, Filter::Unread);
}

#[test]
fn a_short_for_you_is_as_tall_as_its_rows() {
    let (h, least, most) = for_you_panel::height(800.0, 2, 50.0, 0.0, 0.0);
    assert_eq!(h, 100.0);
    assert!(least <= h && h <= most);
    // A long one takes its share until dragged, and never the list's last rows.
    assert_eq!(for_you_panel::height(800.0, 40, 50.0, 0.0, 0.0).0, 320.0);
    assert_eq!(for_you_panel::height(800.0, 40, 50.0, 0.0, 5_000.0).0, 800.0 - for_you_panel::DIVIDER_H - 150.0);
    assert_eq!(for_you_panel::height(800.0, 40, 50.0, 0.0, 1.0).0, 50.0);
}

#[test]
fn dragging_the_divider_sets_for_yous_height() {
    let (a, _) = with_new_senders(20);
    let mut harness = window(a);
    let before = harness.state().hit.rect("forYouDivider", 0).unwrap();
    assert_eq!(harness.state().ui.for_you_height, 0.0);
    drag(&mut harness, before.center(), -80.0);
    let after = harness.state().hit.rect("forYouDivider", 0).unwrap();
    // (egui may keep the first few points of a drag as a click's.)
    let moved = before.center().y - after.center().y;
    assert!((60.0..=82.0).contains(&moved), "{before:?} {after:?}");
    let kept = harness.state().ui.for_you_height;
    assert!(kept > 0.0);
    // Kept with the window's settings.
    let mut again = app();
    again.apply_prefs(harness.state().ui.clone());
    assert_eq!(again.ui.for_you_height, kept);
}

#[test]
fn a_row_of_for_you_selects_its_message() {
    let (a, new) = with_new_senders(2);
    let mut harness = window(a);
    let row = harness.state().hit.rect("forYouMessage", new[1]).unwrap();
    click_at(&mut harness, row.center());
    assert_eq!(harness.state().session.sel.focus(), Some(new[1]));
    assert_eq!(harness.state().session.sel.focus_copy(), mailcraft_engine::for_you::COPY);
}

#[test]
fn show_all_is_beside_for_you_or_under_its_rows() {
    // v0.12.46: in For you's title row while there is room (the count gives way first), else the
    // last line of For you's list. 0.12.51: the row is For you's own, under the controls, and
    // Show all keeps its right end beside the gear; at the narrowest list, 240, it may be either.
    for (width, beside) in [(900.0, Some(true)), (240.0, None)] {
        let mut a = app();
        a.ui.list_width = width;
        for_you_on(&mut a);
        let inbox = a.session.mailbox.inbox().unwrap();
        new_mail(&mut a, inbox, "ana@people.example");
        new_mail(&mut a, inbox, "bo@people.example");
        a.execute("forYou.settings", json!({"cap": 1})).unwrap();
        let mut harness = window(a);
        let show_all = harness.state().hit.rect("forYouShowAll", 0).expect("Show all, wherever it fits");
        let gear = harness.state().hit.rect("forYouGear", 0).unwrap();
        let divider = harness.state().hit.rect("forYouDivider", 0).unwrap();
        assert!(show_all.max.y <= divider.min.y, "{width}: {show_all:?} above {divider:?}");
        let kept = harness.state_mut().session.rows().iter().find(|r| r.for_you.is_some()).map(|r| r.id).expect("a row in For you");
        let up = harness.state().hit.rect("forYouMessage", kept).expect("For you's row");
        let sort = harness.state().hit.rect("listSort", 0).expect("the arrangement");
        assert!(sort.max.y <= gear.min.y + 0.5, "{width}: the controls {sort:?} over For you's row {gear:?}");
        if beside == Some(true) {
            assert!((show_all.center().y - gear.center().y).abs() < 4.0, "{width}: {show_all:?} beside {gear:?}");
            assert!(gear.min.x - show_all.max.x < 20.0, "{width}: {show_all:?} at the right, by {gear:?}");
        } else if (show_all.center().y - gear.center().y).abs() >= 4.0 {
            assert!(show_all.min.y >= up.max.y - 0.5, "{width}: {show_all:?} under {up:?}");
        }
    }
}

#[test]
fn show_all_appears_only_when_rows_are_capped() {
    let mut a = app();
    for_you_on(&mut a);
    let inbox = a.session.mailbox.inbox().unwrap();
    for who in ["ana@people.example", "bo@people.example", "cy@people.example"] {
        new_mail(&mut a, inbox, who);
    }
    a.execute("forYou.settings", json!({"cap": 1})).unwrap();
    let mut harness = window(a);
    let show_all = harness.state().hit.rect("forYouShowAll", 0).expect("Show all while rows are held back");
    click_at(&mut harness, show_all.center());
    assert!(harness.state().session.view.for_you_all);
    // Show fewer, then no cap: nothing to show or hide.
    harness.state_mut().execute("forYou.showAll", json!({"value": false})).unwrap();
    harness.state_mut().execute("forYou.settings", json!({"cap": 0})).unwrap();
    harness.run_steps(3);
    assert!(harness.state().hit.rect("forYouShowAll", 0).is_none());
    assert!(harness.state().hit.rect("forYouGear", 0).is_some());
}

#[test]
fn folder_rows_lead_with_the_folder_and_hide_the_sender() {
    let mut a = app();
    let receipts = folder_named(&a, "Receipts");
    new_mail(&mut a, receipts, "shop@store.example");
    a.execute("view.previewLines", json!({"value": 3})).unwrap();
    a.execute("view.rowStyle", json!({"value": "folder"})).unwrap();
    a.execute("folder.select", json!({"id": receipts})).unwrap();
    let mut harness = window(a);
    let rows = drawn(&mut harness);
    assert!(!rows.is_empty());
    for (row, rect) in &rows {
        // Two lines and no preview, whatever the preview lines say.
        assert!(rect.height() <= NORMAL_H && rect.height() == rows[0].1.height(), "{}", row.id);
        let folder = harness.state().hit.rect("messageFolder", row.id).expect("the folder on top");
        let subject = harness.state().hit.rect("messageSubject", row.id).expect("the subject");
        assert!(folder.center().y < subject.center().y);
        assert!(harness.state().hit.rect("messageSender", row.id).is_none());
    }
}

#[test]
fn an_inbox_message_shows_its_sender_on_top() {
    let mut a = app();
    a.execute("view.rowStyle", json!({"value": "folder"})).unwrap();
    let inbox = a.session.mailbox.inbox().unwrap();
    a.execute("folder.select", json!({"id": inbox})).unwrap();
    let mut harness = window(a);
    let rows = drawn(&mut harness);
    assert!(!rows.is_empty());
    for (row, _) in &rows {
        let sender = harness.state().hit.rect("messageSender", row.id).expect("the sender on top");
        let subject = harness.state().hit.rect("messageSubject", row.id).expect("the subject");
        assert!(sender.center().y < subject.center().y);
        assert!(harness.state().hit.rect("messageFolder", row.id).is_none());
    }
}

fn settings_open(a: MailApp) -> Window {
    let mut harness = window(a);
    harness.state_mut().execute("ui.backstage", json!({"value": true, "page": crate::for_you_view::PAGE})).unwrap();
    harness.run_steps(4);
    harness
}

#[test]
fn dragging_a_number_settles_it_once_the_drag_ends() {
    let mut harness = settings_open(app());
    let cap = harness.state().session.prefs.for_you.cap;
    let at = harness.state().hit.rect("forYouCap", 0).expect("the cap's number").center();
    harness.event(egui::Event::PointerMoved(at));
    harness.step();
    harness.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    harness.step();
    let mut to = at;
    for _ in 0..10 {
        to.x += 6.0;
        harness.event(egui::Event::PointerMoved(to));
        harness.step();
    }
    // Mid-drag the list is not recounted: the setting waits.
    assert_eq!(harness.state().session.prefs.for_you.cap, cap);
    harness.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    harness.run_steps(4);
    assert!(harness.state().session.prefs.for_you.cap > cap);
}

#[test]
fn a_number_being_typed_is_kept_when_the_page_is_left() {
    let mut harness = settings_open(app());
    let days = harness.state().session.prefs.for_you.max_days;
    assert_eq!(days, 30);
    let at = harness.state().hit.rect("forYouMaxDays", 0).expect("Only mail from the last").center();
    harness.event(egui::Event::PointerMoved(at));
    harness.step();
    harness.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    harness.step();
    let mut to = at;
    for _ in 0..10 {
        to.x += 6.0;
        harness.event(egui::Event::PointerMoved(to));
        harness.step();
    }
    // Leaving the page mid-drag: the change is made, not lost.
    harness.state_mut().execute("ui.backstage", json!({"value": false})).unwrap();
    harness.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    harness.run_steps(4);
    assert!(harness.state().session.prefs.for_you.max_days > days);
}

#[test]
fn clearing_the_link_history_asks_first() {
    let mut a = app();
    let first = a.session.mailbox.messages.values().map(|m| m.id).next().unwrap();
    a.session.note_link_opened(first);
    let mut harness = settings_open(a);
    let clear = harness.state().hit.rect("forYouClearLinks", 0).expect("Clear link history");
    click_at(&mut harness, clear.center());
    assert!(harness.state().session.mailbox.message(first).unwrap().link_opened.is_some());
    // Cancel keeps it...
    let cancel = harness.state().hit.rect("forYouClearCancel", 0).expect("Cancel");
    click_at(&mut harness, cancel.center());
    assert!(harness.state().hit.rect("forYouClearConfirm", 0).is_none());
    assert!(harness.state().session.mailbox.message(first).unwrap().link_opened.is_some());
    // ...Clear forgets it.
    let clear = harness.state().hit.rect("forYouClearLinks", 0).unwrap();
    click_at(&mut harness, clear.center());
    let confirm = harness.state().hit.rect("forYouClearConfirm", 0).expect("Clear");
    click_at(&mut harness, confirm.center());
    assert!(harness.state().session.mailbox.message(first).unwrap().link_opened.is_none());
}

fn list_width(harness: &mut Window) -> f32 {
    drawn(harness).first().map(|(_, r)| r.width()).expect("a row")
}

#[test]
fn with_nothing_selected_the_list_takes_the_whole_width() {
    let mut a = app();
    a.execute("view.readingPane", json!({"value": "right"})).unwrap();
    a.execute("view.paneAutoHide", json!({"value": true})).unwrap();
    a.execute("mail.select", json!({"ids": []})).unwrap();
    let mut harness = window(a);
    let wide = list_width(&mut harness);
    assert!(wide > 800.0, "{wide}");
    // A click selects at once; the pane comes up after a double click would have ended, with the
    // row where it was, under the pointer.
    let (row, rect) = drawn(&mut harness).first().cloned().unwrap();
    let at = pos2(rect.min.x + 120.0, rect.center().y);
    click_at(&mut harness, at);
    assert_eq!(harness.state().session.sel.messages, vec![row.id]);
    assert_eq!(list_width(&mut harness), wide);
    harness.run_steps(40);
    let narrow = harness.state().hit.rect("message", row.id).unwrap();
    assert!(narrow.width() < 600.0, "{}", narrow.width());
    assert!(narrow.contains(at));
    // Nothing selected again: hidden again.
    harness.state_mut().execute("mail.select", json!({"ids": []})).unwrap();
    harness.run_steps(3);
    assert_eq!(list_width(&mut harness), wide);
}

#[test]
fn close_in_the_reading_pane_lets_the_message_go() {
    // Owner, 2026-12-03: Close in the pane's header; with the pane hidden while nothing is
    // selected, the list takes the whole width again.
    let mut a = app();
    a.execute("view.readingPane", json!({"value": "right"})).unwrap();
    a.execute("view.paneAutoHide", json!({"value": true})).unwrap();
    a.execute("mail.select", json!({"ids": []})).unwrap();
    let mut harness = window(a);
    let wide = list_width(&mut harness);
    let first = drawn(&mut harness).first().map(|(r, _)| r.id).unwrap();
    harness.state_mut().execute("mail.select", json!({"id": first})).unwrap();
    harness.run_steps(40);
    assert!(list_width(&mut harness) < 600.0);
    let close = harness.state().hit.rect("closeMessage", first).expect("Close in the pane");
    click_at(&mut harness, close.center());
    assert!(harness.state().session.sel.messages.is_empty());
    harness.run_steps(3);
    assert_eq!(list_width(&mut harness), wide);
}

#[test]
fn the_auto_hide_never_shows_an_off_pane() {
    let mut a = app();
    a.execute("view.readingPane", json!({"value": "off"})).unwrap();
    a.execute("view.paneAutoHide", json!({"value": true})).unwrap();
    let mut harness = window(a);
    let first = drawn(&mut harness).first().map(|(r, _)| r.id).unwrap();
    harness.state_mut().execute("mail.select", json!({"id": first})).unwrap();
    harness.run_steps(40);
    assert!(list_width(&mut harness) > 800.0);
    assert_eq!(harness.state().session.view.reading_pane, Pane::Off);
}

#[test]
fn turned_off_the_pane_stays_with_nothing_selected() {
    let mut a = app();
    a.execute("view.readingPane", json!({"value": "right"})).unwrap();
    a.execute("mail.select", json!({"ids": []})).unwrap();
    let mut harness = window(a);
    assert!(list_width(&mut harness) < 600.0);
}

#[test]
fn a_wide_list_has_for_you_and_mails_side_by_side() {
    // 0.12.53: the reading pane off in a wide window, the two lists side by side, each the whole
    // height; narrower, one above the other as before.
    let (mut a, new) = with_new_senders(3);
    a.execute("view.readingPane", json!({"value": "off"})).unwrap();
    let mut harness = egui_kittest::Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size(vec2(1900.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, app: &mut MailApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
    harness.run_steps(4);
    let _ = harness.state_mut().execute("ui.dismissReminder", json!({"all": true}));
    harness.run_steps(3);
    assert!(harness.state().hit.rect("forYouDivider", 0).is_none());
    let mails = harness.state().hit.rect("mailsHeading", 0).expect("the Mails heading");
    let gear = harness.state().hit.rect("forYouGear", 0).expect("For you's title");
    // The two titles in one row, For you's at the left.
    assert!(gear.max.x <= mails.min.x, "{gear:?} left of {mails:?}");
    assert!(mails.center().y - gear.center().y < 6.0 && gear.center().y - mails.center().y < 6.0, "{gear:?} beside {mails:?}");
    for id in &new {
        let left = harness.state().hit.rect("forYouMessage", *id).expect("a row in For you");
        let right = harness.state().hit.rect("message", *id).expect("its row in the list beside");
        assert!(left.max.x <= right.min.x, "{left:?} left of {right:?}");
        assert!(right.min.y >= mails.max.y - 0.5, "{right:?} under {mails:?}");
    }
}

#[test]
fn only_a_wide_list_splits() {
    // Half each until the owner drags the line; neither narrower than SIDE_LEAST.
    assert_eq!(for_you_panel::split(900.0, 0.0), None);
    assert_eq!(for_you_panel::split(for_you_panel::SIDE_BY_SIDE_W, 0.0), Some((for_you_panel::SIDE_BY_SIDE_W * 0.5).round()));
    assert_eq!(for_you_panel::split(2000.0, 0.3), Some(600.0));
    assert_eq!(for_you_panel::split(1200.0, 0.1), Some(for_you_panel::SIDE_LEAST));
    assert_eq!(for_you_panel::split(1200.0, 0.9), Some(1200.0 - for_you_panel::SIDE_LEAST));
}

fn right_click_at(harness: &mut Window, pos: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        harness.step();
    }
    harness.run_steps(3);
}

fn menu_open(harness: &Window) -> bool {
    use egui_kittest::kittest::Queryable as _;
    harness.query_all_by_label("Leave Out of For You").next().is_some()
}

/// The menu's Mark as Read item (its label carries its shortcut too).
fn mark_as_read(harness: &Window) -> egui_kittest::Node<'_> {
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    harness
        .query_all_by_label_contains("Mark as Read")
        .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
        .next_back()
        .expect("the menu's Mark as Read")
}

fn auto_hiding(a: &mut MailApp) {
    a.execute("view.readingPane", json!({"value": "right"})).unwrap();
    a.execute("view.paneAutoHide", json!({"value": true})).unwrap();
    a.execute("mail.select", json!({"ids": []})).unwrap();
}

#[test]
fn a_right_click_opens_the_menu_and_changes_nothing_else() {
    // Owner, 2026-12-16: "I expected to right click and have the menu pop up without loading the
    // email"; the pane coming up took the first right click.
    let (mut a, new) = with_new_senders(2);
    auto_hiding(&mut a);
    let mut harness = window(a);
    let wide = list_width(&mut harness);
    let row = harness.state().hit.rect("forYouMessage", new[1]).unwrap();
    right_click_at(&mut harness, row.center());
    // Well past the time the pane comes up in after a click.
    harness.run_steps(40);
    assert!(menu_open(&harness), "the menu opens at the first right click");
    assert_eq!(list_width(&mut harness), wide);
    assert!(harness.state().session.sel.messages.is_empty());
    assert!(!harness.state().session.mailbox.message(new[1]).unwrap().read);
    // What it offers is the row's, with nothing selected.
    {
        use egui_kittest::kittest::NodeT as _;
        assert!(!mark_as_read(&harness).accesskit_node().is_disabled());
    }
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!menu_open(&harness));
    assert!(harness.state().session.sel.messages.is_empty());
    harness.run_steps(40);
    assert_eq!(list_width(&mut harness), wide);
}

#[test]
fn a_pane_about_to_come_up_waits_for_the_menu() {
    // Audit #20: a row clicked, and another right-clicked before the pane comes up. Audit #26:
    // the clicked one, not in sight while the menu holds the pane back, isn't marked read then.
    let (mut a, new) = with_new_senders(2);
    auto_hiding(&mut a);
    a.execute("file.options", json!({"readDelay": 2})).unwrap();
    let mut harness = window(a);
    let wide = list_width(&mut harness);
    let first = harness.state().hit.rect("forYouMessage", new[0]).unwrap();
    click_at(&mut harness, first.center());
    let second = harness.state().hit.rect("forYouMessage", new[1]).unwrap();
    right_click_at(&mut harness, second.center());
    // Three seconds with the menu open.
    harness.run_steps(180);
    assert!(menu_open(&harness));
    assert_eq!(list_width(&mut harness), wide);
    assert!(!harness.state().session.mailbox.message(new[0]).unwrap().read);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(40);
    assert!(list_width(&mut harness) < wide, "the pane comes up once the menu is closed");
    harness.run_steps(180);
    assert!(harness.state().session.mailbox.message(new[0]).unwrap().read, "read once in sight its seconds");
}

#[test]
fn nothing_is_marked_read_under_a_menu() {
    // Audit #27: the message waiting to be read, read under a menu, can leave For you and take
    // the menu's row (a conversation's of it) with it.
    let (mut a, new) = with_new_senders(2);
    a.execute("view.readingPane", json!({"value": "right"})).unwrap();
    a.execute("file.options", json!({"readDelay": 2})).unwrap();
    let mut harness = window(a);
    harness.run_steps(3);
    let first = harness.state().hit.rect("forYouMessage", new[0]).unwrap();
    click_at(&mut harness, first.center());
    harness.run_steps(3);
    let second = harness.state().hit.rect("forYouMessage", new[1]).unwrap();
    right_click_at(&mut harness, second.center());
    // Three seconds with the menu open.
    harness.run_steps(180);
    assert!(menu_open(&harness));
    assert!(!harness.state().session.mailbox.message(new[0]).unwrap().read);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(180);
    assert_eq!(harness.state().session.sel.messages, vec![new[0]]);
    assert!(harness.state().session.mailbox.message(new[0]).unwrap().read, "read its seconds after the menu");
}

#[test]
fn the_item_chosen_selects_the_row_and_acts_on_it() {
    let (mut a, new) = with_new_senders(2);
    a.execute("view.readingPane", json!({"value": "right"})).unwrap();
    a.execute("mail.select", json!({"id": new[0]})).unwrap();
    let mut harness = window(a);
    harness.run_steps(3);
    let row = harness.state().hit.rect("forYouMessage", new[1]).unwrap();
    right_click_at(&mut harness, row.center());
    harness.run_steps(5);
    assert!(menu_open(&harness));
    assert_eq!(harness.state().session.sel.messages, vec![new[0]]);
    assert!(harness.state().hit.rect("closeMessage", new[0]).is_some(), "the pane shows what it showed");
    mark_as_read(&harness).click();
    harness.run_steps(3);
    assert!(harness.state().session.mailbox.message(new[1]).unwrap().read);
    assert_eq!(harness.state().session.sel.messages, vec![new[1]]);
}
