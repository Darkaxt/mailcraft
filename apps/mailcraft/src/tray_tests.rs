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
        let mut tray = Tray { backend: Some(backend::Backend::stand_in()), signals, hidden: true, can_hide: true };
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
