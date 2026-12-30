// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The folder pane: what it lists, its counts and its chevrons.

use egui_kittest::kittest::Queryable;
use mailcraft_engine::Session;

use super::*;
use crate::Services;

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;

fn names(folders: &[&Folder]) -> Vec<String> {
    folders.iter().map(|f| f.name.clone()).collect()
}

/// The unified tree leaves out the special folders and what is under them: the buttons over the
/// pane open those (v0.12.12). The server's own folders stay in their account's tab (v0.12.13).
#[test]
fn the_unified_tree_leaves_out_special_folders_and_what_is_under_them() {
    let folder = |name: &str, kind: FolderKind| Folder { name: name.into(), kind, ..Default::default() };
    // One of the server's own folders (Sync Issues and the like): out of the tree too.
    let own = |name: &str| Folder {
        server: Some(mailcraft_model::ServerFolder { well_known: true, ..Default::default() }),
        ..folder(name, FolderKind::Custom)
    };
    // Outlook's Inbox is one of its own folders too, and the filing tree is under it: it stays.
    let inbox =
        Folder { server: Some(mailcraft_model::ServerFolder { well_known: true, ..Default::default() }), ..folder("Inbox", FolderKind::Inbox) };
    let rows = vec![
        (inbox, 0, false),
        (folder("Projects", FolderKind::Custom), 1, false),
        (folder("Sent Items", FolderKind::Sent), 0, false),
        (folder("Under sent", FolderKind::Custom), 1, false),
        (folder("Deeper", FolderKind::Custom), 2, false),
        (folder("Archivo", FolderKind::Custom), 0, false),
        (folder("Junk Email", FolderKind::Junk), 0, false),
        (own("Problemas de sincronización"), 0, false),
        (own("Conflictos"), 1, false),
        (Folder { remote: "[Gmail]/Account Events".into(), ..folder("Account Events", FolderKind::Custom) }, 0, false),
        (folder("Legacy", FolderKind::Custom), 0, false),
    ];
    let names: Vec<String> = without_special(rows).into_iter().map(|(f, _, _)| f.name).collect();
    assert_eq!(names, ["Inbox", "Projects", "Archivo", "Legacy"]);
}

/// The folders Outlook keeps beside its Inbox (Legacy) are under Folders in the unified tree, and
/// folding Folders folds them too (v0.12.17).
#[test]
fn the_unified_tree_puts_every_folder_under_folders() {
    let folder = |id: Id, name: &str, kind: FolderKind| Folder { id, name: name.into(), kind, ..Default::default() };
    let rows = vec![
        (folder(1, "Inbox", FolderKind::Inbox), 0, true),
        (folder(2, "Projects", FolderKind::Custom), 1, false),
        (folder(3, "Legacy", FolderKind::Custom), 0, true),
        (folder(4, "Old", FolderKind::Custom), 1, false),
    ];
    let open: Vec<(String, usize, bool)> = under_folders(rows.clone(), &[]).into_iter().map(|(f, d, k)| (f.name, d, k)).collect();
    assert_eq!(open, [("Inbox".into(), 0, true), ("Projects".into(), 1, false), ("Legacy".into(), 1, true), ("Old".into(), 2, false)]);
    let shut: Vec<String> = under_folders(rows, &[1]).into_iter().map(|(f, _, _)| f.name).collect();
    assert_eq!(shut, ["Inbox", "Projects"]);
    // Without anything beside it, Folders keeps what it had.
    let alone = under_folders(vec![(folder(1, "Inbox", FolderKind::Inbox), 0, false)], &[]);
    assert!(!alone[0].2);
}

/// The account of the mail kept on this computer, still called what the program named it, is the
/// Local archive; a name the owner gave stays (v0.12.12).
#[test]
fn the_local_account_is_the_local_archive() {
    let local = Account { name: "On this computer".into(), kind: mailcraft_model::AccountKind::Local, ..Default::default() };
    assert_eq!(shown_name(&local), "Local archive");
    let named = Account { name: "Old firm".into(), ..local.clone() };
    assert_eq!(shown_name(&named), "Old firm");
    let mail = Account { email: "avery@lumen.example".into(), ..local };
    assert_eq!(shown_name(&mail), "On this computer");
}

/// The folders of `account` under `parent` (`None`: its top level), in the pane's order.
fn ordered(mailbox: &Mailbox, account: Id, parent: Option<Id>) -> Vec<&Folder> {
    let mut list: Vec<&Folder> = mailbox.folders.iter().filter(|f| f.account == account && f.parent == parent).collect();
    sort_as_listed(&mut list, parent.is_none());
    list
}

/// Inbox, Drafts, Sent Items and Deleted Items lead; everything else, the other standard
/// folders among it, follows by name whatever its case; subfolders are by name alone.
#[test]
fn folders_are_listed_leading_four_then_by_name() {
    let mut mb = Mailbox::with_local_account("Avery Quinn", "avery@lumen.example");
    let account = mb.accounts.first().unwrap().id;
    let inbox = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
    for name in ["Zebra", "apple", "Banana", "outings", "Projects", "receipts"] {
        mb.add_folder(account, None, name).unwrap();
    }
    for name in ["beta", "Alpha", "delta", "Charlie"] {
        mb.add_folder(account, Some(inbox), name).unwrap();
    }
    assert_eq!(
        names(&ordered(&mb, account, None)),
        [
            "Inbox",
            "Drafts",
            "Sent Items",
            "Deleted Items",
            "apple",
            "Archive",
            "Banana",
            "Junk Email",
            "Outbox",
            "outings",
            "Projects",
            "receipts",
            "Zebra"
        ]
    );
    assert_eq!(names(&ordered(&mb, account, Some(inbox))), ["Alpha", "beta", "Charlie", "delta"]);

    // Depth first, each level in that order, and nothing from under a folded folder.
    let charlie = mb.folders.iter().find(|f| f.name == "Charlie").unwrap().id;
    mb.add_folder(account, Some(charlie), "two").unwrap();
    mb.add_folder(account, Some(charlie), "One").unwrap();
    let listed = |folded: &[Id]| {
        visible(&mb, folded, account).iter().map(|(f, depth, has_children)| (f.name.clone(), *depth, *has_children)).collect::<Vec<_>>()
    };
    let open = listed(&[]);
    let head: Vec<(&str, usize, bool)> = open.iter().take(8).map(|(n, d, c)| (n.as_str(), *d, *c)).collect();
    assert_eq!(
        head,
        [
            ("Inbox", 0, true),
            ("Alpha", 1, false),
            ("beta", 1, false),
            ("Charlie", 1, true),
            ("One", 2, false),
            ("two", 2, false),
            ("delta", 1, false),
            ("Drafts", 0, false)
        ]
    );
    assert_eq!(listed(&[charlie]).len(), open.len() - 2);
    assert_eq!(listed(&[inbox]).iter().filter(|(_, depth, _)| *depth > 0).count(), 0);

    // Another account's folders are its own, in the same order.
    let other = mb.add_account(mailcraft_model::Account { name: "studio".into(), ..Default::default() });
    mb.add_folder(other, None, "aardvark").unwrap();
    assert_eq!(names(&ordered(&mb, other, None)).iter().take(5).collect::<Vec<_>>(), ["Inbox", "Drafts", "Sent Items", "Deleted Items", "aardvark"]);
    assert_eq!(ordered(&mb, account, None).len(), 13);
}

/// A mailbox may come from anywhere: folders nested without end, in a ring, or by the thousand
/// are listed up to a point and no further.
#[test]
fn a_hostile_folder_tree_is_listed_up_to_a_point() {
    let mut mb = Mailbox::with_local_account("Avery Quinn", "avery@lumen.example");
    let account = mb.accounts.first().unwrap().id;
    let mut parent = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
    for i in 0..3 * MAX_DEPTH {
        let id = mb.add_folder(account, None, &format!("level {i}")).unwrap();
        mb.folder_mut(id).unwrap().parent = Some(parent);
        parent = id;
    }
    let rows = visible(&mb, &[], account);
    assert_eq!(rows.iter().map(|(_, depth, _)| *depth).max(), Some(MAX_DEPTH));

    // Two folders that are each other's parent hang from nothing: neither is listed.
    let a = mb.add_folder(account, None, "ring a").unwrap();
    let b = mb.add_folder(account, None, "ring b").unwrap();
    mb.folder_mut(a).unwrap().parent = Some(b);
    mb.folder_mut(b).unwrap().parent = Some(a);
    let me = mb.add_folder(account, None, "ring of one").unwrap();
    mb.folder_mut(me).unwrap().parent = Some(me);
    assert!(!visible(&mb, &[], account).iter().any(|(f, _, _)| f.name.starts_with("ring")));

    for i in 0..MAX_ROWS + 50 {
        mb.folders.push(Folder { id: 1_000_000 + i as Id, account, name: format!("f{i}"), ..Default::default() });
    }
    assert_eq!(visible(&mb, &[], account).len(), MAX_ROWS);
}

/// Unread mail is a bold number; Drafts, Outbox and Junk Email show all they hold, in square
/// brackets; sent and deleted mail shows nothing.
#[test]
fn counts_are_unread_or_a_total_in_brackets() {
    assert_eq!(Count::of(FolderKind::Inbox, 9, 4), Count::Unread(4));
    assert_eq!(Count::of(FolderKind::Custom, 9, 4).text(), "4");
    assert_eq!(Count::of(FolderKind::Archive, 9, 0), Count::Nothing);
    assert_eq!(Count::of(FolderKind::Drafts, 3, 0), Count::Total(3));
    assert_eq!(Count::of(FolderKind::Junk, 28, 5).text(), "[28]");
    assert_eq!(Count::of(FolderKind::Outbox, 1, 1).text(), "[1]");
    assert_eq!(Count::of(FolderKind::Drafts, 0, 0).text(), "");
    assert_eq!(Count::of(FolderKind::Sent, 5, 5), Count::Nothing);
    assert_eq!(Count::of(FolderKind::Deleted, 5, 5), Count::Nothing);

    // The counts behind them, against the mailbox's own counting.
    let mut s = Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0);
    let counts = s.folder_counts();
    let mb = &s.mailbox;
    assert!(mb.folders.iter().any(|f| mb.unread_count(f.id) > 0));
    for f in &mb.folders {
        let held = counts.folder(f.id);
        assert_eq!((held.total, held.unread), (mb.count(f.id), mb.unread_count(f.id)), "{}", f.name);
    }
}

pub(crate) fn window() -> egui_kittest::Harness<'static, MailApp> {
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    app.autosave = false;
    let mut harness =
        egui_kittest::Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(1280.0, 800.0)).build_ui_state(
            |ui, app: &mut MailApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
    harness.run_steps(4);
    // The sample has reminders due, and their window would lie over the top of the pane.
    let _ = harness.state_mut().execute("ui.dismissReminder", serde_json::json!({"all": true}));
    harness.run_steps(3);
    harness
}

fn click(harness: &mut egui_kittest::Harness<'static, MailApp>, pos: Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        harness.step();
    }
    harness.run_steps(2);
}

/// The pointer pressed at `from` and moved to `to` a step a frame, still held.
fn press_and_move(harness: &mut egui_kittest::Harness<'static, MailApp>, from: Pos2, to: Pos2) {
    harness.run_steps(45);
    harness.event(egui::Event::PointerMoved(from));
    harness.step();
    harness.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    harness.step();
    for k in 1..=6 {
        harness.event(egui::Event::PointerMoved(from + (to - from) * (k as f32 / 6.0)));
        harness.step();
    }
}

fn let_go(harness: &mut egui_kittest::Harness<'static, MailApp>, at: Pos2) {
    harness.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    harness.run_steps(3);
}

/// A favourite dragged onto another under Favorites goes before it from its upper half and after
/// it from its lower half, and stays there (it was let go and lost before v0.12.19).
#[test]
fn a_favourite_is_dragged_up_and_down_the_favorites() {
    let mut harness = window();
    let listed = |h: &egui_kittest::Harness<'static, MailApp>| mailcraft_engine::cmd::folder::favorites(&h.state().session);
    let mb = &harness.state().session.mailbox;
    let account = mb.accounts[0].id;
    let more: Vec<Id> = [FolderKind::Inbox, FolderKind::Sent].into_iter().filter_map(|k| mb.folder_of_kind(account, k)).collect();
    for id in more {
        harness.state_mut().execute("folder.favorite", serde_json::json!({"id": id, "value": true})).unwrap();
    }
    harness.run_steps(3);
    let before = listed(&harness);
    assert!(before.len() >= 3, "three favourites: {before:?}");
    let row = |h: &egui_kittest::Harness<'static, MailApp>, id: Id| h.state().hit.rect("folder", id).unwrap();
    // The last onto the upper half of the first: it leads.
    let (first, last) = (before[0], *before.last().unwrap());
    let from = row(&harness, last).center();
    let to = pos2(from.x, row(&harness, first).min.y + 3.0);
    press_and_move(&mut harness, from, to);
    let_go(&mut harness, to);
    let mut want = before.clone();
    want.retain(|f| *f != last);
    want.insert(0, last);
    assert_eq!(listed(&harness), want);
    // The one now leading onto the lower half of the last: it goes last again.
    let end = *want.last().unwrap();
    let from = row(&harness, last).center();
    let to = pos2(from.x, row(&harness, end).max.y - 3.0);
    press_and_move(&mut harness, from, to);
    let_go(&mut harness, to);
    assert_eq!(listed(&harness), before);
}

/// #702: an agent's question comes up over the window while an account is held: letting go over
/// it moves nothing, and no line is drawn under it.
#[test]
fn an_account_let_go_over_an_agents_question_stays() {
    let mut harness = window();
    let first = harness.state().session.mailbox.accounts[0].id;
    let mut add = |email: &str| harness.state_mut().session.run("account.add", &serde_json::json!({"email": email})).unwrap()["id"].as_u64().unwrap();
    let (work, family) = (add("work@example.org"), add("family@example.org"));
    for id in [first, work, family] {
        harness.state_mut().execute("ui.toggleFolder", serde_json::json!({"id": id})).unwrap();
    }
    harness.run_steps(3);
    let heading = |h: &egui_kittest::Harness<'static, MailApp>, id: Id| h.state().hit.rect("folderHeading", id).unwrap();
    let from = heading(&harness, family).center();
    let to = pos2(from.x, heading(&harness, work).min.y + 6.0);
    press_and_move(&mut harness, from, to);
    assert!(harness.state().hit.rect("accountGap", 1).is_some());
    // An agent allowed nothing in advance asks to remove an account.
    let (req, _rx) = crate::control::ControlRequest::new("engine.execute", serde_json::json!({"command": "account.remove", "params": {"id": work}}));
    let ctx = harness.ctx.clone();
    let _ = crate::control::handle(harness.state_mut(), &ctx, &req.from_agent(Vec::new()));
    assert!(!harness.state().asking.is_empty(), "the agent is asking");
    harness.run_steps(3);
    assert!(harness.state().hit.rect("accountGap", 1).is_none(), "no line under the question");
    let_go(&mut harness, to);
    assert_eq!(owners(&harness.state().session.mailbox), [first, work, family]);
    crate::agent_gate::answer(harness.state_mut(), false);
    harness.run_steps(2);
    assert_eq!(owners(&harness.state().session.mailbox), [first, work, family]);
}

fn right_click(harness: &mut egui_kittest::Harness<'static, MailApp>, pos: Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        harness.step();
    }
    harness.run_steps(2);
}

/// Gmail's categories under a Gmail account's Inbox (#911) are rows the keyboard reaches: each
/// read out with its unread count, the arrow keys go from one to the next, and Enter shows it.
#[test]
fn gmail_categories_are_reached_and_chosen_with_the_keyboard() {
    use mailcraft_model::sync::{FolderDelta, SyncResult};
    use mailcraft_model::{GmailCategory, Message};
    let mut harness = window();
    let app = harness.state_mut();
    let servers = serde_json::json!({"email": "ada@mail.example", "incoming": {"host": "imap.gmail.com"}, "outgoing": {"host": "smtp.gmail.com"}});
    let account = app.execute("account.add", servers).unwrap()["id"].as_u64().unwrap();
    let inbox = app.session.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let new: Vec<Message> = [GmailCategory::Primary, GmailCategory::Social, GmailCategory::Promotions]
        .into_iter()
        .zip(1..)
        .map(|(category, uid)| Message { uid, subject: format!("Message {uid}"), gmail_category: Some(category), ..Default::default() })
        .collect();
    let delta =
        FolderDelta { id: Some(inbox), remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 7, uid_seen: 3, new, ..Default::default() };
    app.execute("sync.apply", serde_json::json!({"result": SyncResult { account, folders: vec![delta], ..Default::default() }})).unwrap();
    harness.run_steps(4);
    harness.get_by_role_and_label(egui::accesskit::Role::TreeItem, "Social, 1 unread").focus();
    harness.run_steps(2);
    harness.key_press(egui::Key::ArrowDown);
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    assert_eq!(harness.state().session.view.gmail, Some((inbox, GmailCategory::Promotions)));
    assert_eq!(mailcraft_engine::gmail::in_view(&harness.state().session), Some(GmailCategory::Promotions));
}

/// With tabs the pane shows one part at a time, the unified mailbox first; a click on an
/// account's tab shows that account's folders, under the name the owner gives its tab.
#[test]
fn the_folder_tabs_show_one_part_of_the_pane_at_a_time() {
    let mut harness = window();
    harness.state_mut().ui.folder_tabs = true;
    harness.run_steps(3);
    let account = harness.state().session.mailbox.accounts.first().unwrap().id;
    let inbox = harness.state().session.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    assert!(harness.state().hit.rect("allMail", 0).is_some());
    assert!(harness.state().hit.rect("folder", inbox).is_none(), "an account's folders wait behind its tab");
    assert!(harness.state().hit.rect("folderHeading", account).is_none(), "tabs take the headings' place");
    let tab = harness.state().hit.rect("folderTab", account).unwrap();
    let unified = harness.state().hit.rect("folderTab", crate::unified_inbox::UNIFIED_ROOT).unwrap();
    assert!(tab.min.y > unified.max.y && tab.width() < TAB_W, "{tab:?} {unified:?}");
    click(&mut harness, tab.center());
    assert_eq!(harness.state().ui.nav_tab, NavTab::Account(account));
    assert!(harness.state().hit.rect("folder", inbox).is_some());
    assert!(harness.state().hit.rect("allMail", 0).is_none());
    harness.state_mut().execute("ui.tabName", serde_json::json!({"account": account, "name": "Home "})).unwrap();
    let a = harness.state().session.mailbox.account(account).unwrap().clone();
    assert_eq!(tab_name(harness.state(), &a), "Home");
    harness.state_mut().execute("ui.tabName", serde_json::json!({"account": account, "name": ""})).unwrap();
    assert!(harness.state().ui.tab_names.is_empty());
    assert!(harness.state_mut().execute("ui.folderTab", serde_json::json!({"tab": 999_999})).is_err());
    harness.state_mut().execute("ui.folderTab", serde_json::json!({"tab": "favorites"})).unwrap();
    assert_eq!(harness.state().ui.nav_tab, NavTab::Favorites);
}

/// An account's tab is named after its address's domain; two of one domain are numbered.
#[test]
fn accounts_tabs_are_named_after_their_domains() {
    let mut mb = Mailbox::default();
    let mut add = |email: &str| mb.add_account(mailcraft_model::Account { email: email.into(), ..Default::default() });
    let (outlook, one, two) = (add("me@outlook.es"), add("a@gmail.com"), add("b@gmail.com"));
    let name = |id| default_tab_name(&mb, mb.account(id).unwrap());
    assert_eq!([name(outlook), name(one), name(two)], ["Outlook.es", "Gmail 1", "Gmail 2"]);
}

/// A folder's tag is drawn before its name, and the settings saved before tabs were kept turn
/// them on.
#[test]
fn a_folders_tag_shows_before_its_name_and_old_settings_get_tabs() {
    let mut harness = window();
    let account = harness.state().session.mailbox.accounts.first().unwrap().id;
    // (One that isn't among the Favorites too, which would draw it twice.)
    let mb = &harness.state().session.mailbox;
    let inbox = [FolderKind::Drafts, FolderKind::Sent, FolderKind::Deleted]
        .into_iter()
        .filter_map(|kind| mb.folder_of_kind(account, kind))
        .find(|id| mb.folder(*id).is_some_and(|f| !f.favorite))
        .unwrap();
    harness.state_mut().execute("folder.tag", serde_json::json!({"id": inbox, "tag": "📌"})).unwrap();
    harness.run_steps(3);
    let tag = harness.state().hit.rect("folderTag", inbox).unwrap();
    let row = harness.state().hit.rect("folder", inbox).unwrap();
    assert!(row.contains(tag.center()), "{tag:?} {row:?}");
    let restored: crate::UiState = serde_json::from_str("{}").unwrap();
    assert!(restored.folder_tabs && !crate::UiState::default().folder_tabs);
}

/// A folder opened is listed under Recent, at the top of the pane (v0.12.14).
#[test]
fn a_folder_opened_is_listed_under_recent() {
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    app.autosave = false;
    let custom = app.session.mailbox.folders.iter().find(|f| f.kind == FolderKind::Custom && !f.server_owned()).map(|f| f.id).unwrap();
    app.execute("folder.select", serde_json::json!({"id": custom})).unwrap();
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| folder_pane(&mut app, ui));
    out.textures_delta.clear();
    let texts: Vec<String> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "Recent"), "{texts:?}");
}

/// A folder's Tag menu is a browser of every emoji: the suggested ones first, then each group;
/// a group's tab scrolls to it and is marked while it is in view, and a choice tags the folder
/// (v0.12.22, v0.12.23).
#[test]
fn the_tag_menu_browses_every_group_of_emoji() {
    let app = window().into_state();
    let account = app.session.mailbox.accounts.first().unwrap().id;
    let folder = app.session.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let mut harness =
        egui_kittest::Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(500.0, 700.0)).build_ui_state(
            move |ui, app: &mut MailApp| {
                app.hit.clear();
                let now = app.session.mailbox.folder(folder).map(|f| f.tag.clone()).unwrap_or_default();
                tag_menu(app, ui, folder, &now);
            },
            app,
        );
    harness.run_steps(2);
    let tabs = crate::emoji_index::TABS.len() as Id;
    assert!((0..tabs).all(|n| harness.state().hit.rect("tagTab", n).is_some()));
    let suggested = crate::emoji_index::SUGGESTED.len() as Id;
    assert!(harness.state().hit.rect("tagChoice", 0).is_some(), "the suggested ones first");
    assert!(harness.state().hit.rect("tagChoice", suggested).is_some(), "the smileys follow them in the same list");
    let smileys = harness.state().hit.rect("tagTab", 1).unwrap();
    click(&mut harness, smileys.center());
    harness.run_steps(2);
    assert!(harness.state().hit.rect("tagChoice", 0).is_none(), "scrolled past the suggested ones");
    let in_view = |h: &egui_kittest::Harness<'static, MailApp>| h.ctx.data(|d| d.get_temp::<usize>(egui::Id::unique(("tag_in_view", folder))));
    assert_eq!(in_view(&harness), Some(1));
    // The last group can't reach the top; scrolled to the end, it is the one marked.
    let flags = harness.state().hit.rect("tagTab", tabs - 1).unwrap();
    click(&mut harness, flags.center());
    harness.run_steps(2);
    assert_eq!(in_view(&harness), Some(tabs as usize - 1));
    let smileys = harness.state().hit.rect("tagTab", 1).unwrap();
    click(&mut harness, smileys.center());
    harness.run_steps(2);
    let first = harness.state().hit.rect("tagChoice", suggested).unwrap();
    click(&mut harness, first.center());
    harness.run_steps(2);
    let tag = harness.state().session.mailbox.folder(folder).unwrap().tag.clone();
    assert_eq!(emojis::get(&tag).map(emojis::Emoji::group), Some(emojis::Group::SmileysAndEmotion), "{tag}");
}

/// In a folder's right-click menu, a click on a tab of the Tag menu keeps it open; a choice of
/// emoji tags the folder and closes it (v0.12.23: every click used to close it).
#[test]
fn a_tab_click_keeps_the_tag_menu_open() {
    let mut harness = window();
    let account = harness.state().session.mailbox.accounts.first().unwrap().id;
    let inbox = harness.state().session.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let at = harness.state().hit.rect("folder", inbox).unwrap().center();
    right_click(&mut harness, at);
    harness.get_by_label("Tag").hover();
    harness.run_steps(4);
    let tab = harness.state().hit.rect("tagTab", 2).expect("the Tag menu opens");
    click(&mut harness, tab.center());
    harness.run_steps(2);
    assert!(harness.state().hit.rect("tagTab", 2).is_some(), "still open after a tab's click");
    let search = harness.state().hit.rect("tagSearch", 0).unwrap();
    click(&mut harness, search.center());
    harness.run_steps(2);
    assert!(harness.state().hit.rect("tagTab", 2).is_some(), "still open after a click in the search");
    let choice = (0..2000).find_map(|n| harness.state().hit.rect("tagChoice", n)).unwrap();
    click(&mut harness, choice.center());
    harness.run_steps(3);
    assert!(!harness.state().session.mailbox.folder(inbox).unwrap().tag.is_empty(), "the choice tags the folder");
    assert!(harness.state().hit.rect("tagTab", 2).is_none(), "and closes the menu");
}

/// Three folders of the sample's first account at its top level, Zz Alpha, Zz Beta and Zz Gamma, with the
/// Favorites folded away; their ids and the account's.
fn three_folders(harness: &mut egui_kittest::Harness<'static, MailApp>) -> (Id, [Id; 3]) {
    let account = harness.state().session.mailbox.accounts[0].id;
    let mut new = |name: &str| {
        harness.state_mut().session.run("folder.new", &serde_json::json!({"name": name, "account": account, "parent": null})).unwrap()["id"]
            .as_u64()
            .unwrap()
    };
    // (Named to come last, side by side.)
    let ids = [new("Zz Alpha"), new("Zz Beta"), new("Zz Gamma")];
    harness.state_mut().execute("ui.toggleFolder", serde_json::json!({"id": FAVORITES})).unwrap();
    harness.run_steps(3);
    (account, ids)
}

/// #1514: a folder is dragged among the folders beside it and stays where it was let go; its
/// right-click menu moves it up and down; Inbox's has neither and doesn't drag.
#[test]
fn a_folder_is_dragged_and_moved_with_its_menu() {
    let mut harness = window();
    let (account, [alpha, beta, gamma]) = three_folders(&mut harness);
    let order = |h: &egui_kittest::Harness<'static, MailApp>| -> Vec<Id> {
        h.state().session.mailbox.reorder_siblings(alpha).into_iter().filter(|id| [alpha, beta, gamma].contains(id)).collect()
    };
    assert_eq!(order(&harness), [alpha, beta, gamma]);
    let row = |h: &egui_kittest::Harness<'static, MailApp>, id: Id| h.state().hit.rect("folder", id).unwrap();
    // Gamma into the upper half of Alpha's row: the line shows while it is held, and it goes first.
    let from = row(&harness, gamma).center();
    let to = pos2(from.x, row(&harness, alpha).min.y + 4.0);
    press_and_move(&mut harness, from, to);
    assert!(harness.state().hit.rect("folderGap", alpha).is_some(), "the line above Alpha");
    let_go(&mut harness, to);
    assert_eq!(order(&harness), [gamma, alpha, beta]);
    // The menu.
    let menu = |h: &mut egui_kittest::Harness<'static, MailApp>, id: Id, label: &str| {
        let at = h.state().hit.rect("folder", id).unwrap().center();
        right_click(h, at);
        h.get_by_label(label).click();
        h.run_steps(3);
    };
    menu(&mut harness, beta, "Move Up");
    assert_eq!(order(&harness), [gamma, beta, alpha]);
    menu(&mut harness, gamma, "Move Down");
    assert_eq!(order(&harness), [beta, gamma, alpha]);
    // Inbox leads: no Move Up in its menu.
    let inbox = harness.state().session.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let at = row(&harness, inbox).center();
    right_click(&mut harness, at);
    assert!(harness.query_by_label("Move Up").is_none());
}

/// #1950: a folded account shows the unread mail of its rows beside its name (not Junk Email's,
/// nor sent or deleted mail), and nothing once it is open again or when none of it is unread;
/// a screen reader hears it with the name.
#[test]
fn a_folded_account_shows_its_unread_mail() {
    use mailcraft_model::Message;
    let mut harness = window();
    let app = harness.state_mut();
    let work = app.execute("account.add", serde_json::json!({"email": "me@work.example"})).unwrap()["id"].as_u64().unwrap();
    let mb = &app.session.mailbox;
    let (inbox, junk, sent) = (
        mb.folder_of_kind(work, FolderKind::Inbox).unwrap(),
        mb.folder_of_kind(work, FolderKind::Junk).unwrap(),
        mb.folder_of_kind(work, FolderKind::Sent).unwrap(),
    );
    let projects = app.execute("folder.new", serde_json::json!({"name": "Projects", "parent": inbox})).unwrap()["id"].as_u64().unwrap();
    for (folder, read) in [(inbox, false), (inbox, false), (inbox, true), (projects, false), (junk, false), (sent, false)] {
        let m = Message { folder, subject: "Synthetic".into(), read, date: NOW - 60, ..Default::default() };
        app.session.mailbox.add_message(m).unwrap();
    }
    let name = heading_name(app, app.session.mailbox.account(work).unwrap());
    harness.run_steps(3);
    // Open, its rows show what is unread, and its heading doesn't.
    assert!(harness.state().hit.rect("headingCount", work).is_none());
    assert!(harness.query_by_label(&format!("{name}, 3 unread")).is_none());

    harness.state_mut().execute("ui.toggleFolder", serde_json::json!({"id": work})).unwrap();
    harness.run_steps(3);
    let pill = harness.state().hit.rect("headingCount", work).expect("a count on the folded heading");
    let heading = harness.state().hit.rect("folderHeading", work).unwrap();
    assert!(heading.contains_rect(pill) && pill.min.x > heading.center().x, "flush right on the heading");
    // Two in the Inbox and one in Projects; Junk Email's and Sent Items' don't count.
    harness.get_by_label(&format!("{name}, 3 unread"));

    // All of it read: nothing to show.
    let app = harness.state_mut();
    let ids: Vec<Id> = app.session.mailbox.messages.values().filter(|m| m.account == work).map(|m| m.id).collect();
    app.execute("mail.markRead", serde_json::json!({"ids": ids})).unwrap();
    harness.run_steps(3);
    assert!(harness.state().hit.rect("headingCount", work).is_none());
    harness.get_by_label(&name);

    // Open again: no count on the heading.
    harness.state_mut().execute("ui.toggleFolder", serde_json::json!({"id": work})).unwrap();
    harness.run_steps(3);
    assert!(harness.state().hit.rect("headingCount", work).is_none());
}

/// #1950: folded, All Accounts shows the unread mail of its rows (All Inboxes, All Archives)
/// together, every account's.
#[test]
fn folded_all_accounts_shows_every_accounts_unread_mail() {
    use mailcraft_model::Message;
    let mut harness = window();
    let app = harness.state_mut();
    let work = app.execute("account.add", serde_json::json!({"email": "me@work.example"})).unwrap()["id"].as_u64().unwrap();
    let inbox = app.session.mailbox.folder_of_kind(work, FolderKind::Inbox).unwrap();
    app.session.mailbox.add_message(Message { folder: inbox, subject: "Synthetic".into(), date: NOW - 60, ..Default::default() }).unwrap();
    let counts = app.session.folder_counts();
    let mb = &app.session.mailbox;
    let expected: usize = [FolderKind::Inbox, FolderKind::Archive]
        .into_iter()
        .flat_map(|kind| mailcraft_engine::unified::folders(mb, kind))
        .map(|f| counts.folder(f).unread)
        .sum();
    assert!(expected > 1, "the sample's unread mail and work's");
    app.execute("ui.toggleFolder", serde_json::json!({"id": ALL_ACCOUNTS})).unwrap();
    harness.run_steps(3);
    assert!(harness.state().hit.rect("headingCount", ALL_ACCOUNTS).is_some());
    harness.get_by_label(&format!("All Accounts, {expected} unread"));
}

/// #1950: an account's unread mail as its folded heading counts it, every folder's but Junk
/// Email's, Drafts', the Outbox's, sent and deleted mail; only for the accounts asked about.
#[test]
fn unread_by_account_counts_what_the_rows_show_unread() {
    let mut s = Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0);
    let counts = s.folder_counts();
    let mb = &s.mailbox;
    let account = mb.accounts[0].id;
    let all = unread_by_account(mb, &counts, |a| a == account);
    let expected: usize = mb
        .folders
        .iter()
        .filter(|f| f.account == account && matches!(f.kind, FolderKind::Inbox | FolderKind::Archive | FolderKind::Custom))
        .map(|f| mb.unread_count(f.id))
        .sum();
    assert!(expected > 0);
    assert_eq!(all.get(&account).copied(), Some(expected));
    assert!(unread_by_account(mb, &counts, |_| false).is_empty());
    assert_eq!(folded_count(0), Count::Nothing);
    assert_eq!(folded_count(4), Count::Unread(4));
}

/// The right-click menu of an account's heading offers Add Shared Mailbox… where a shared mailbox
/// can be opened under it (a work or school Microsoft account), and opens the dialog for that
/// account; a shared mailbox's own heading offers Remove Shared Mailbox… instead, which asks
/// first, as File › Info's Remove does. A local account's heading offers neither.
#[test]
fn the_account_heading_menu_offers_add_shared_mailbox_only_where_it_can_open_one() {
    let mut harness = window();
    let local = harness.state().session.mailbox.accounts[0].id;
    let app = harness.state_mut();
    let work = app.execute("account.add", serde_json::json!({"email": "noor@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let personal = app
        .execute("account.add", serde_json::json!({"email": "ada@personal.example", "kind": "microsoft", "auth": "oauth2", "directory": "personal"}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let shared = app.execute("account.addSharedMailbox", serde_json::json!({"account": work, "address": "support@example.org"})).unwrap()["id"]
        .as_u64()
        .unwrap();
    for id in [local, work, personal, shared] {
        harness.state_mut().execute("ui.toggleFolder", serde_json::json!({"id": id})).unwrap();
    }
    harness.run_steps(3);
    let offers = |h: &mut egui_kittest::Harness<'static, MailApp>, id: Id| {
        let at = h.state().hit.rect("folderHeading", id).unwrap().center();
        right_click(h, at);
        let found = (h.query_by_label("Add Shared Mailbox…").is_some(), h.query_by_label("Remove Shared Mailbox…").is_some());
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        found
    };
    assert_eq!(offers(&mut harness, local), (false, false), "a local account");
    assert_eq!(offers(&mut harness, personal), (false, false), "a personal Microsoft account has no shared mailboxes");
    assert_eq!(offers(&mut harness, work), (true, false), "a work account");
    assert_eq!(offers(&mut harness, shared), (false, true), "a shared mailbox");
    // Add Shared Mailbox… opens the dialog for the account whose heading it is.
    let at = harness.state().hit.rect("folderHeading", work).unwrap().center();
    right_click(&mut harness, at);
    harness.get_by_label("Add Shared Mailbox…").click();
    harness.run_steps(3);
    assert!(matches!(&harness.state().dialog, Some(crate::dialogs::Dialog::SharedMailbox { account, .. }) if *account == work));
    harness.state_mut().dialog = None;
    harness.run_steps(2);
    // Remove Shared Mailbox… asks first, and removes nothing until the yes.
    let at = harness.state().hit.rect("folderHeading", shared).unwrap().center();
    right_click(&mut harness, at);
    harness.get_by_label("Remove Shared Mailbox…").click();
    harness.run_steps(3);
    assert!(matches!(&harness.state().dialog, Some(crate::dialogs::Dialog::Confirm { .. })), "asked first");
    assert!(harness.state().session.mailbox.account(shared).is_some());
}

/// #3173: a gap is offered only where `folder.move` takes the folder.
#[test]
fn a_gap_the_mailbox_would_refuse_is_not_offered() {
    let mut harness = window();
    let (account, [alpha, beta, _]) = three_folders(&mut harness);
    let new = |h: &mut egui_kittest::Harness<'static, MailApp>, name: &str, parent: Id| -> Id {
        h.state_mut().session.run("folder.new", &serde_json::json!({"name": name, "parent": parent})).unwrap()["id"].as_u64().unwrap()
    };
    let to = |h: &egui_kittest::Harness<'static, MailApp>, id: Id, parent: Id| {
        let mb = &h.state().session.mailbox;
        let offered = moves_to(mb, mb.folder(id).unwrap(), account, Some(parent));
        assert_eq!(offered, mb.clone().move_folder(id, Some(parent)).is_ok(), "{id} into {parent}");
        offered
    };
    let sub = new(&mut harness, "Sub", alpha);
    let under = new(&mut harness, "Under", sub);
    assert!(to(&harness, sub, beta) && !to(&harness, sub, under), "not into itself");
    // Its name is taken there.
    let same = new(&mut harness, "sub", beta);
    assert!(!to(&harness, sub, beta));
    harness.state_mut().session.mailbox.folder_mut(same).unwrap().name = "Other".into();
    assert!(to(&harness, sub, beta));
    // A place that only holds others' folders.
    harness.state_mut().session.mailbox.folder_mut(beta).unwrap().holds_only = true;
    assert!(!to(&harness, sub, beta));
    harness.state_mut().session.mailbox.folder_mut(beta).unwrap().holds_only = false;
    // Too deep for it with what it holds, while a folder alone still fits.
    let mut deepest = beta;
    while let Ok(made) = harness.state_mut().session.run("folder.new", &serde_json::json!({"name": "Deep", "parent": deepest})) {
        deepest = made["id"].as_u64().unwrap();
    }
    let above = harness.state().session.mailbox.folder(deepest).unwrap().parent.unwrap();
    assert!(!to(&harness, sub, above) && to(&harness, under, above));
}

/// #3173: a subfolder an IMAP server has isn't dragged to another level, as the server wouldn't be
/// told (#2664); one that is only here is.
#[test]
fn an_imap_servers_subfolder_isnt_dragged_to_another_level() {
    let mut harness = window();
    let (account, [alpha, beta, _]) = three_folders(&mut harness);
    let mb = &mut harness.state_mut().session.mailbox;
    mb.accounts.iter_mut().find(|a| a.id == account).unwrap().kind = mailcraft_model::AccountKind::Imap;
    let sub = harness.state_mut().session.run("folder.new", &serde_json::json!({"name": "Sub", "parent": alpha})).unwrap()["id"].as_u64().unwrap();
    let to = |h: &egui_kittest::Harness<'static, MailApp>, parent: Option<Id>| {
        let mb = &h.state().session.mailbox;
        moves_to(mb, mb.folder(sub).unwrap(), account, parent)
    };
    assert!(to(&harness, None) && to(&harness, Some(beta)));
    harness.state_mut().session.mailbox.folder_mut(sub).unwrap().remote = "Zz Alpha/Sub".into();
    assert!(!to(&harness, None) && !to(&harness, Some(beta)));
    // Nor by letting go of it on the account's heading.
    harness.run_steps(3);
    let from = harness.state().hit.rect("folder", sub).unwrap().center();
    let heading = harness.state().hit.rect("folderHeading", account).unwrap().center();
    press_and_move(&mut harness, from, heading);
    assert!(harness.state().hit.rect("folderHeadingDrop", account).is_none());
    let_go(&mut harness, heading);
    assert_eq!(harness.state().session.mailbox.folder(sub).unwrap().parent, Some(alpha));
}
