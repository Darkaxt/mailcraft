// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Advanced Search's panel under the search box (#329).

use egui::{Key, PointerButton};
use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::*;
use crate::people_view::testing::{self, Window};

fn window() -> Window {
    let mut w = testing::window("view.mail");
    let _ = w.state_mut().execute("ui.dismissReminder", json!({"all": true}));
    w.run_steps(2);
    w
}

fn open(w: &mut Window) {
    w.state_mut().execute("ui.advancedSearch", json!({"open": true})).unwrap();
    w.run_steps(3);
    assert!(w.state().hit.rect("advancedSearch", 0).is_some(), "the panel is drawn");
}

fn panel(w: &mut Window) -> &mut Panel {
    w.state_mut().advanced_search.as_mut().unwrap()
}

fn is_open(w: &Window) -> bool {
    w.state().advanced_search.is_some()
}

fn search(w: &Window) -> String {
    w.state().session.view.search.clone()
}

fn set_search(w: &mut Window, q: &str) {
    w.state_mut().execute("view.search", json!({"query": q})).unwrap();
    w.run_steps(3);
}

fn click_at(w: &mut Window, kind: &str) {
    let r = w.state().hit.rect(kind, 0).unwrap();
    testing::click(w, r.center(), PointerButton::Primary, 1);
}

#[test]
fn the_button_opens_and_closes_the_panel() {
    let mut w = window();
    click_at(&mut w, "advancedSearchButton");
    assert!(is_open(&w));
    assert!(w.state().hit.rect("advancedSearch", 0).is_some());
    click_at(&mut w, "advancedSearchButton");
    assert!(!is_open(&w));
}

/// Where a search looks is picked in the panel, which shares the one filter button with it: a
/// check is set at once and the button shows it.
#[test]
fn the_panel_picks_the_parts_searched_and_the_button_shows_it() {
    let mut w = window();
    assert!(w.state().hit.rect("searchIn", 0).is_none(), "no second filter button in the box");
    open(&mut w);
    assert!(!crate::search_options::narrowed(&w.state().session));
    w.get_by_role_and_label(egui::accesskit::Role::CheckBox, tl!("Body")).click();
    w.run_steps(3);
    let options = crate::search_options::Options::of(&w.state().session);
    assert_eq!(options.search_in, vec!["subject".to_string(), "people".to_string(), "attachments".to_string()]);
    assert!(crate::search_options::narrowed(&w.state().session));
    assert!(is_open(&w), "a check leaves the panel open");
}

#[test]
fn search_writes_the_box_sets_the_scope_and_closes_the_panel() {
    let mut w = window();
    set_search(&mut w, "lunch FROM: ada");
    open(&mut w);
    assert_eq!(panel(&mut w).fields.from, "ada");
    let p = panel(&mut w);
    p.fields.subject = "budget".into();
    p.fields.attachments = Some(true);
    p.scope = Scope::Everywhere;
    w.state_mut().execute("ui.advancedSearch", json!({"search": true})).unwrap();
    w.run_steps(2);
    // The keyword left alone keeps its spelling; the new ones come after it.
    assert_eq!(search(&w), "lunch FROM: ada subject:budget has:attachment");
    assert_eq!(w.state().session.view.scope, Scope::Everywhere);
    assert!(!is_open(&w));
    assert_eq!(w.state().search_text, search(&w));
    // Opened again, it shows what the box says.
    open(&mut w);
    let p = panel(&mut w);
    assert_eq!((p.fields.subject.as_str(), p.fields.attachments), ("budget", Some(true)));
}

#[test]
fn add_filters_is_kept_and_what_the_box_holds_is_shown() {
    let mut w = window();
    set_search(&mut w, "cc:bob");
    open(&mut w);
    // Shown for the box, not ticked for good.
    assert!(w.query_by_role_and_label(egui::accesskit::Role::TextInput, tl!("Cc")).is_some());
    assert_eq!(w.state().ui.advanced_filters, Filters::default());
    // Unticked, it is emptied, and Search takes it out of the box.
    w.get_by_label(&format!("+ {}", tl!("Add filters"))).click();
    w.run_steps(2);
    w.get_by_role_and_label(egui::accesskit::Role::CheckBox, tl!("Cc")).click();
    w.run_steps(2);
    assert_eq!(panel(&mut w).fields.cc, "");
    if !egui::Popup::is_any_open(&w.ctx) {
        w.get_by_label(&format!("+ {}", tl!("Add filters"))).click();
        w.run_steps(2);
    }
    w.get_by_role_and_label(egui::accesskit::Role::CheckBox, tl!("Importance")).click();
    w.run_steps(2);
    assert_eq!(w.state().ui.advanced_filters, Filters { importance: true, ..Filters::default() });
    if egui::Popup::is_any_open(&w.ctx) {
        testing::key(&mut w, Key::Escape);
    }
    w.state_mut().execute("ui.advancedSearch", json!({"search": true})).unwrap();
    assert_eq!(search(&w), "");
    // The choice stays for the next opening, and in `ui.json`.
    open(&mut w);
    assert!(w.query_by_role_and_label(egui::accesskit::Role::ComboBox, tl!("Importance")).is_some());
    let saved = serde_json::to_value(&w.state().ui).unwrap();
    assert_eq!(saved["advancedFilters"], json!({"cc": false, "read": false, "importance": true}));
    let back: crate::UiState = serde_json::from_value(saved).unwrap();
    assert!(back.advanced_filters.importance);
    // Settings from before it: none ticked.
    let old: crate::UiState = serde_json::from_str("{}").unwrap();
    assert_eq!(old.advanced_filters, Filters::default());
}

#[test]
fn an_agents_question_leaves_the_panel_and_what_was_typed_in_it() {
    let mut w = window();
    open(&mut w);
    let r = w.get_by_role_and_label(egui::accesskit::Role::TextInput, tl!("Subject")).rect();
    testing::click(&mut w, r.center(), PointerButton::Primary, 1);
    testing::text(&mut w, "budget");
    let id = w.state_mut().session.rows().first().map(|r| r.id).unwrap();
    let (request, _answer) = crate::ControlRequest::new("engine.execute", json!({"command": "mail.deletePermanently", "params": {"ids": [id]}}));
    let request = request.from_agent(Vec::new());
    assert!(matches!(crate::agent_gate::screen(w.state_mut(), &request, &[]), Some(crate::control::Outcome::Pending)));
    w.run_steps(3);
    assert!(is_open(&w), "closed under the agent's question");
    crate::agent_gate::answer(w.state_mut(), false);
    w.run_steps(2);
    w.state_mut().execute("ui.advancedSearch", json!({"search": true})).unwrap();
    assert_eq!(search(&w), "subject:budget");
}

#[test]
fn the_command_takes_true_or_false_and_says_what_is_wrong() {
    let mut w = window();
    let run = |w: &mut Window, p: serde_json::Value| w.state_mut().execute("ui.advancedSearch", p);
    for junk in [json!({"open": "yes"}), json!({"search": 1}), json!({"open": true, "search": true}), json!({"open": [true]})] {
        assert!(run(&mut w, junk.clone()).is_err(), "{junk}");
        assert!(!is_open(&w), "{junk}");
    }
    assert!(run(&mut w, json!({"search": true})).is_err(), "nothing to search with");
    assert_eq!(run(&mut w, json!({"search": false})).unwrap()["open"], json!(false));
    assert_eq!(run(&mut w, json!({"open": false})).unwrap()["open"], json!(false));
    assert_eq!(run(&mut w, json!({})).unwrap()["open"], json!(true), "left out: it opens");
    assert_eq!(run(&mut w, json!({})).unwrap()["open"], json!(false), "and closes");
    for junk in [json!([]), json!("x"), json!(1), json!({"open": null}), json!({"search": {}})] {
        assert!(run(&mut w, junk.clone()).is_err(), "{junk}");
        assert!(!is_open(&w), "{junk}");
    }
    // No parameters at all is as `{}`.
    assert_eq!(run(&mut w, json!(null)).unwrap()["open"], json!(true));
    assert!(run(&mut w, json!({"open": false})).is_ok());
    // Not with People in front, nor with a dialog over the window; closing always is.
    w.state_mut().execute("view.people", json!({})).unwrap();
    w.run_steps(2);
    assert!(run(&mut w, json!({"open": true})).is_err());
    assert!(run(&mut w, json!({"open": false})).is_ok());
    w.state_mut().execute("view.mail", json!({})).unwrap();
    w.state_mut().dialog = Some(crate::dialogs::Dialog::Refused { text: "Not now".into() });
    w.run_steps(2);
    assert!(run(&mut w, json!({"open": true})).is_err());
}

#[test]
fn saving_the_search_puts_it_above_the_favorite_folders() {
    let mut w = window();
    set_search(&mut w, "from:ada");
    open(&mut w);
    panel(&mut w).scope = Scope::Everywhere;
    w.run_steps(2);
    let search_at = w.get_by_label(tl!("Search")).rect();
    let save_at = w.state().hit.rect("saveSearchFavorite", 0).expect("the save button");
    let clear_at = w.get_by_label(tl!("Clear filters")).rect();
    assert!(search_at.max.x <= save_at.min.x + 1.0, "Search, then Save as a favorite, then Clear filters");
    assert!(save_at.max.x <= clear_at.min.x + 1.0);
    click_at(&mut w, "saveSearchFavorite");
    assert_eq!(w.state().dialog.as_ref().map(|d| d.name()), Some("searchFavorite"));
    assert!(!is_open(&w));
    match w.state_mut().dialog.as_mut() {
        Some(crate::dialogs::Dialog::SearchFavorite { name, .. }) => *name = "Ada".into(),
        _ => panic!("the name dialog"),
    }
    w.run_steps(2);
    w.get_by_label(tl!("Save")).click();
    w.run_steps(3);
    assert!(w.state().dialog.is_none());
    assert!(!is_open(&w), "a save closes the panel");
    assert!(w.state().advanced_search_held.is_none(), "a save does not keep the panel to bring back");
    assert_eq!(search(&w), "from:ada");
    assert_eq!(w.state().session.view.scope, Scope::Everywhere);
    let id = w.state().session.mailbox.search_favorites[0].id;
    let fav = w.state().hit.rect("searchFavorite", id).expect("the saved search");
    let folder = mailcraft_engine::cmd::folder::favorites(&w.state().session)[0];
    let above = w.state().hit.rect("folder", folder).expect("a favorite folder");
    assert!(fav.max.y <= above.min.y + 1.0, "newest saved search is above the favorite folders");
    let home = w.state().session.mailbox.search_favorites[0].folder;
    click_at(&mut w, "searchBox");
    w.state_mut().execute("view.clearSearch", json!({})).unwrap();
    w.state_mut().execute("folder.select", json!({"kind": "sent"})).unwrap();
    w.run_steps(2);
    assert_ne!(w.state().session.view.folder, home);
    let at = w.state().hit.rect("searchFavorite", id).expect("still listed");
    testing::click(&mut w, at.center(), PointerButton::Primary, 1);
    assert_eq!(search(&w), "from:ada");
    assert_eq!(w.state().session.view.scope, Scope::Everywhere);
    assert_eq!(w.state().session.view.folder, home, "the search opens the folder it was saved in");
    // The saved search is on, the copy under Favorites is not, and the account's list still marks the folder.
    w.run_steps(2);
    let fav = w.state().hit.rect("searchFavorite", id).expect("the saved search");
    let shot = w.render().expect("the frame");
    let pixel = |x: f32, y: f32| *shot.get_pixel(x.round() as u32, y.round() as u32);
    let cool = |p: image::Rgba<u8>| u16::from(p[2]) > u16::from(p[0]) + 12;
    let bar = |p: image::Rgba<u8>| u16::from(p[2]) > u16::from(p[0]) + 80;
    assert!(cool(pixel(fav.min.x + 70.0, fav.center().y)), "the saved search is the row that is on");
    assert!(bar(pixel(fav.min.x + 7.5, fav.center().y)), "the saved search has the mark");
    assert!(!bar(pixel(fav.min.x + 7.5, fav.max.y + 12.0)), "the favorite folder row is not marked as well");
    let lower = ((fav.max.y + 48.0) as u32)..((fav.max.y + 220.0) as u32);
    assert!(lower.into_iter().any(|y| bar(pixel(fav.min.x + 7.5, y as f32))), "the folder in its account's list stays marked");
}

/// (The fork, owner 2026-12-16: the box froze while a search ran on every key.) The box with
/// the keyboard and `text` typed in it, not yet searched for.
fn typed(text: &str) -> Window {
    let mut w = window();
    click_at(&mut w, "searchBox");
    w.run_steps(2);
    w.input_mut().events.push(egui::Event::Text(text.into()));
    w.step();
    assert_eq!(w.state().search_text, text, "the box keeps up with the keys");
    assert_eq!(search(&w), "", "not searched for on the key itself");
    w
}

#[test]
fn typing_searches_once_it_pauses() {
    let mut w = typed("zqx");
    // A second at 60 frames a second: past the pause, with no key since.
    w.run_steps(60);
    assert_eq!(search(&w), "zqx");
    assert_eq!(w.state().search_text, "zqx");
}

#[test]
fn an_enter_typed_with_the_last_key_searches_for_it_and_remembers_it() {
    let mut w = typed("zq");
    // "zq" searched for: nothing is pending when the last key and Enter come together.
    w.run_steps(60);
    assert_eq!(search(&w), "zq");
    w.input_mut().events.push(egui::Event::Text("x".into()));
    for pressed in [true, false] {
        w.input_mut().events.push(egui::Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE });
    }
    w.step();
    assert_eq!(search(&w), "zqx");
    assert_eq!(w.state().session.prefs.recent_searches().next(), Some("zqx"), "the recent search is what was typed");
}

#[test]
fn a_search_made_during_the_pause_wins_over_the_typing() {
    let mut w = typed("zqx");
    w.state_mut().execute("view.search", json!({"query": "from:ada"})).unwrap();
    w.run_steps(60);
    assert_eq!(search(&w), "from:ada", "the typing does not undo the later search");
    assert_eq!(w.state().search_text, "from:ada", "the box shows the search in force");
}

#[test]
fn a_clear_made_during_the_pause_wins_over_the_typing() {
    let mut w = typed("zqx");
    w.state_mut().execute("view.clearSearch", json!({})).unwrap();
    w.run_steps(60);
    assert_eq!(search(&w), "");
    assert_eq!(w.state().search_text, "");
}

#[test]
fn advanced_search_opened_during_the_pause_reads_what_was_typed() {
    let mut w = typed("from:ada");
    w.state_mut().execute("ui.advancedSearch", json!({"open": true})).unwrap();
    assert_eq!(search(&w), "from:ada");
    w.run_steps(3);
    assert!(is_open(&w), "the panel stays open");
}
