// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tray events stay bounded and restore the window through the normal egui commands.

use super::*;

fn unread_session() -> (mailcraft_engine::Session, mailcraft_model::Id, mailcraft_model::Id) {
    use mailcraft_model::{Account, AccountKind, FolderKind, Message};
    let mut mailbox = mailcraft_model::Mailbox::default();
    let account = mailbox.add_account(Account { kind: AccountKind::Imap, email: "avery@example.org".into(), ..Default::default() });
    let inbox = mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let first = mailbox.add_message(Message { account, folder: inbox, subject: "First synthetic message".into(), ..Default::default() }).unwrap();
    let second = mailbox.add_message(Message { account, folder: inbox, subject: "Second synthetic message".into(), ..Default::default() }).unwrap();
    (mailcraft_engine::Session::new(mailbox), first, second)
}

#[test]
fn badge_stays_until_the_last_unread_message_is_read_and_follows_undo() {
    let (mut session, first, second) = unread_session();
    assert!(has_unread(&mut session));
    session.run("mail.markRead", &serde_json::json!({"id": first})).unwrap();
    assert!(has_unread(&mut session), "reading one message must not clear the other one's badge");
    session.run("mail.markRead", &serde_json::json!({"id": second})).unwrap();
    assert!(!has_unread(&mut session));
    session.run("edit.undo", &serde_json::json!({})).unwrap();
    assert!(has_unread(&mut session));
    session.run("mail.markAllRead", &serde_json::json!({})).unwrap();
    assert!(!has_unread(&mut session));
    session.run("mail.markUnread", &serde_json::json!({"id": first})).unwrap();
    assert!(has_unread(&mut session));
    session.run("mail.delete", &serde_json::json!({"id": first})).unwrap();
    assert!(!has_unread(&mut session), "unread deleted mail must not leave a stale badge");
    let read = session.mailbox.message(second).unwrap();
    let arriving = mailcraft_model::Message { account: read.account, folder: read.folder, subject: "New arrival".into(), ..Default::default() };
    let arriving = session.mailbox.add_message(arriving).unwrap();
    session.mailbox_changed();
    assert!(has_unread(&mut session), "new mail turns the badge on again after the Inbox was read");
    session.mailbox.message_mut(arriving).unwrap().read = true;
    session.mailbox_changed();
    assert!(!has_unread(&mut session), "a read mark received from another device clears it too");
}

#[test]
fn tray_events_coalesce_without_an_unbounded_queue() {
    let signals = Signals { pending: AtomicU8::new(0), online: AtomicBool::new(false), ctx: Context::default() };
    for _ in 0..100_000 {
        signals.send(SHOW);
        signals.send(QUIT);
    }
    assert_eq!(signals.pending.swap(0, Ordering::Relaxed), SHOW | QUIT);
    assert_eq!(signals.pending.load(Ordering::Relaxed), 0);
}

#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly"))]
#[test]
fn hidden_windows_remain_reachable_and_quit_keeps_using_the_apps_save_path() {
    // No desktop service or mail account is touched: only the tray's I/O is a stand-in.
    for action in ["click", "quit", "trayLost", "optionOff", "notification", "idle"] {
        let ctx = Context::default();
        let signals = Arc::new(Signals { pending: AtomicU8::new(0), online: AtomicBool::new(true), ctx: ctx.clone() });
        let mut tray = Tray { backend: Some(backend::Backend::stand_in()), signals, hidden: true, ..Tray::new(&ctx, true, false) };
        let mut app = MailApp::new(mailcraft_engine::Session::new(mailcraft_model::Mailbox::default()), mailcraft_ui_egui::Services::default());
        app.ui.close_to_tray = true;
        match action {
            "click" => tray.signals.send(SHOW),
            "quit" => tray.signals.send(QUIT),
            "trayLost" => tray.signals.online(false),
            "optionOff" => app.ui.close_to_tray = false,
            _ => (),
        }
        let out = ctx.run_logic(&egui::RawInput::default(), |ctx| {
            if action == "notification" {
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
            tray.pump(ctx, &mut app);
            tray.after_frame(ctx);
        });
        let commands = out.viewport_commands.get(&egui::ViewportId::ROOT).cloned().unwrap_or_default();
        assert_eq!(commands.contains(&ViewportCommand::Visible(true)), action != "idle", "{action}");
        assert_eq!(tray.hidden, action == "idle", "{action}");
        assert_eq!(app.quit_requested, action == "quit", "{action}");
        assert!(!commands.contains(&ViewportCommand::Close), "Quit must pass through the app's save and unsaved-work checks");
    }
}

/// Close to system tray on, with an icon that is a stand-in: `found` is what each look at it finds
/// (a missing one is put back between two looks). None is made.
#[cfg(target_os = "windows")]
fn windows_tray(ctx: &Context, online: bool, hidden: bool, found: &[bool]) -> (Tray, MailApp) {
    let signals = Arc::new(Signals { pending: AtomicU8::new(0), online: AtomicBool::new(online), ctx: ctx.clone() });
    let backend = Some(backend::Backend::stand_in(found));
    let tray = Tray { backend, signals, hidden, ..Tray::new(ctx, true, false) };
    let mut app = MailApp::new(mailcraft_engine::Session::new(mailcraft_model::Mailbox::default()), mailcraft_ui_egui::Services::default());
    app.ui.close_to_tray = true;
    app.ui.close_to_tray_notice_seen = true;
    (tray, app)
}

/// One logic frame as `App::logic` has it: the window's commands.
#[cfg(target_os = "windows")]
fn windows_frame(ctx: &Context, tray: &mut Tray, app: &mut MailApp, close: bool) -> Vec<ViewportCommand> {
    let events = if close { vec![egui::ViewportEvent::Close] } else { Vec::new() };
    windows_frame_as(ctx, tray, app, egui::ViewportInfo { events, ..Default::default() })
}

/// The same, with the window as `window` says.
#[cfg(target_os = "windows")]
fn windows_frame_as(ctx: &Context, tray: &mut Tray, app: &mut MailApp, window: egui::ViewportInfo) -> Vec<ViewportCommand> {
    let mut input = egui::RawInput::default();
    input.viewports.insert(egui::ViewportId::ROOT, window);
    app.in_tray = tray.hidden();
    let mut out = ctx.run_logic(&input, |ctx| {
        tray.pump(ctx, app);
        let available = tray.available_for_close(ctx, app);
        crate::quit::on_frame(ctx, app, available);
        tray.after_frame(ctx);
    });
    out.viewport_commands.remove(&egui::ViewportId::ROOT).unwrap_or_default()
}

#[test]
fn the_icon_is_looked_for_often_while_hidden_and_now_and_then_while_missing() {
    let secs = |s| Some(Duration::from_secs(s));
    assert!(!check_due(true, false, true, secs(2)) && check_due(true, false, true, secs(3)), "after a start in the tray");
    assert!(!check_due(true, true, false, secs(14)) && check_due(true, true, false, secs(15)));
    assert!(!check_due(false, false, false, secs(59)) && check_due(false, false, false, secs(60)));
    assert!(!check_due(false, true, false, secs(3600)), "an icon that is there is left alone while the window is on screen");
}

#[cfg(target_os = "windows")]
#[test]
fn an_icon_missing_at_the_start_is_put_back_at_once() {
    let ctx = Context::default();
    let (mut tray, _) = windows_tray(&ctx, false, false, &[]);
    tray.backend = None;
    tray.configure(true, |signals| {
        // What the library says of an icon Windows refused.
        signals.online(true);
        backend::Backend::stand_in(&[false, true])
    });
    assert!(tray.available());
}

#[cfg(target_os = "windows")]
#[test]
fn a_hidden_window_stays_hidden_when_its_lost_icon_is_put_back() {
    let ctx = Context::default();
    let (mut tray, mut app) = windows_tray(&ctx, true, true, &[false, true]);
    let commands = windows_frame(&ctx, &mut tray, &mut app, false);
    assert!(commands.is_empty(), "{commands:?}");
    assert!(tray.hidden() && tray.available() && !tray.take_back_minimized());
}

#[cfg(target_os = "windows")]
#[test]
fn a_hidden_window_whose_icon_stays_lost_comes_back_minimized_without_the_keyboard() {
    let ctx = Context::default();
    let (mut tray, mut app) = windows_tray(&ctx, true, false, &[false, false, false, true]);
    tray.checked = Some(Instant::now());
    hide_as_the_start_does(&ctx, &mut tray);
    tray.checked = None;
    let commands = windows_frame(&ctx, &mut tray, &mut app, false);
    assert!(commands.is_empty(), "nothing that shows it with the keyboard: {commands:?}");
    assert!(!tray.hidden() && !tray.available());
    assert!(tray.take_back_minimized() && !tray.take_back_minimized(), "asked for once");
    // The icon is tried again later, and the window goes back to it.
    tray.checked = None;
    let commands = windows_frame(&ctx, &mut tray, &mut app, false);
    assert_eq!(commands, [ViewportCommand::Visible(false)]);
    assert!(tray.available() && tray.hidden() && !tray.take_back_minimized());
}

/// The first frame's `Visible(false)`, as `MailApp::start_hidden` sends it.
#[cfg(target_os = "windows")]
fn hide_as_the_start_does(ctx: &Context, tray: &mut Tray) {
    let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
        hide(ctx);
        tray.after_frame(ctx);
    });
    assert!(tray.hidden());
}

/// Started in the tray, and looked for once: each look that finds none takes two of `found`.
#[cfg(target_os = "windows")]
fn started_in_the_tray(ctx: &Context, found: &[bool]) -> (Tray, MailApp) {
    let (_, app) = windows_tray(ctx, false, false, &[]);
    let mut tray = Tray::new(ctx, true, true);
    tray.configure(true, |signals| {
        signals.online(true);
        backend::Backend::stand_in(found)
    });
    hide_as_the_start_does(ctx, &mut tray);
    (tray, app)
}

#[cfg(target_os = "windows")]
#[test]
fn a_start_in_the_tray_waits_for_a_taskbar_that_is_not_ready() {
    let ctx = Context::default();
    let (mut tray, mut app) = started_in_the_tray(&ctx, &[false, false, false, false, false, true]);
    for there in [false, true] {
        assert!(!tray.available());
        tray.checked = None;
        let commands = windows_frame(&ctx, &mut tray, &mut app, false);
        assert!(commands.is_empty(), "never shown: {commands:?}");
        assert!(tray.hidden() && !tray.take_back_minimized());
        assert_eq!(tray.available(), there);
    }
    assert!(tray.waits_until.is_none(), "from here on it is looked for as ever");
}

#[cfg(target_os = "windows")]
#[test]
fn a_start_in_the_tray_without_an_icon_comes_back_minimized_after_the_wait() {
    let ctx = Context::default();
    let (mut tray, mut app) = started_in_the_tray(&ctx, &[]);
    assert!(windows_frame(&ctx, &mut tray, &mut app, false).is_empty());
    assert!(tray.hidden() && !tray.take_back_minimized());
    tray.waits_until = Some(Instant::now());
    assert!(windows_frame(&ctx, &mut tray, &mut app, false).is_empty());
    assert!(!tray.hidden() && tray.take_back_minimized());
}

#[cfg(target_os = "windows")]
#[test]
fn a_window_left_minimized_goes_back_to_the_tray_unless_the_owner_used_it() {
    let window = |minimized, focused| egui::ViewportInfo { minimized: Some(minimized), focused: Some(focused), ..Default::default() };
    for (used, seen) in [(false, window(true, false)), (true, window(false, false)), (true, window(true, true))] {
        let ctx = Context::default();
        let (mut tray, mut app) = windows_tray(&ctx, true, true, &[false, false, true]);
        windows_frame(&ctx, &mut tray, &mut app, false);
        assert!(tray.take_back_minimized());
        assert!(windows_frame_as(&ctx, &mut tray, &mut app, seen).is_empty());
        // Minimized again by the owner, when it was used; then the icon is there.
        tray.checked = None;
        let commands = windows_frame_as(&ctx, &mut tray, &mut app, window(true, false));
        assert!(tray.available());
        assert_eq!(commands.contains(&ViewportCommand::Visible(false)), !used, "{commands:?}");
        assert_eq!(tray.hidden(), !used);
    }
}

#[cfg(target_os = "windows")]
#[test]
fn nothing_is_looked_for_while_explorer_hangs() {
    // Hidden: it stays so, and the icon counts as lost only when a look says so.
    let ctx = Context::default();
    let (mut tray, mut app) = windows_tray(&ctx, true, true, &[]);
    tray.backend.as_mut().unwrap().hangs = true;
    assert!(windows_frame(&ctx, &mut tray, &mut app, false).is_empty());
    assert!(tray.hidden() && tray.available() && !tray.take_back_minimized());
    assert!(tray.checked.is_some(), "the next try is at the next interval");
    tray.backend.as_mut().unwrap().hangs = false;
    tray.checked = None;
    windows_frame(&ctx, &mut tray, &mut app, false);
    assert!(!tray.available() && tray.take_back_minimized());
    // A close goes by the last look, whatever one would find now.
    for there in [true, false] {
        let ctx = Context::default();
        let (mut tray, mut app) = windows_tray(&ctx, there, false, &[!there]);
        tray.backend.as_mut().unwrap().hangs = true;
        let commands = windows_frame(&ctx, &mut tray, &mut app, true);
        assert_eq!(commands.contains(&ViewportCommand::Visible(false)), there, "{commands:?}");
        assert_eq!(commands.contains(&ViewportCommand::Minimized(true)), !there, "{commands:?}");
    }
}

#[cfg(target_os = "windows")]
#[test]
fn a_refused_change_to_the_icon_has_it_looked_for_with_the_window_on_screen() {
    let ctx = Context::default();
    let (mut tray, mut app) = windows_tray(&ctx, true, false, &[true]);
    windows_frame(&ctx, &mut tray, &mut app, false);
    assert!(tray.checked.is_none(), "nothing to look for");
    tray.backend.as_mut().unwrap().there = false;
    windows_frame(&ctx, &mut tray, &mut app, false);
    assert!(tray.checked.is_some() && !tray.missing() && tray.available());
}

#[cfg(target_os = "windows")]
#[test]
fn a_close_looks_for_the_icon_and_minimizes_without_one() {
    for (found, there) in [(&[true][..], true), (&[false, true], true), (&[false, false], false)] {
        let ctx = Context::default();
        let (mut tray, mut app) = windows_tray(&ctx, true, false, found);
        let commands = windows_frame(&ctx, &mut tray, &mut app, true);
        assert!(commands.contains(&ViewportCommand::CancelClose), "MailCraft keeps running: {found:?}");
        assert_eq!(commands.contains(&ViewportCommand::Visible(false)), there, "{found:?}");
        assert_eq!(commands.contains(&ViewportCommand::Minimized(true)), !there, "{found:?}");
        assert_eq!(tray.hidden(), there, "{found:?}");
    }
}
