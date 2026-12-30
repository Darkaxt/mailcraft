// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The desktop tray: bounded, coalesced events wake the main window even while it is hidden.
//! The window is hidden only while a tray is available; losing the tray brings it back.
//! (The fork: on Windows the icon is looked for, not taken for granted ([`Tray::check`], #128), and
//! a window whose icon can't be put back comes back minimized, without taking the keyboard; it goes
//! back to the tray with the icon unless the owner has used it meanwhile. After a start in the tray
//! the taskbar has half a minute to get ready first (#129).)

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU8, Ordering},
};
use std::time::{Duration, Instant};

use egui::{Context, ViewportCommand};
use mailcraft_ui_egui::MailApp;

#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly"))]
#[path = "tray_unix.rs"]
mod backend;
#[cfg(any(target_os = "windows", target_os = "macos"))]
#[path = "tray_native.rs"]
mod backend;

#[cfg(any(test, target_os = "macos"))]
#[path = "tray_template.rs"]
mod template;
#[cfg(target_os = "macos")]
use template::template_icons;

const SHOW: u8 = 1;
const QUIT: u8 = 2;
const SYNC: u8 = 4;

/// How often the icon is looked for while the window is hidden, and while there is none.
const CHECK_HIDDEN: Duration = Duration::from_secs(15);
const CHECK_MISSING: Duration = Duration::from_secs(60);
/// (The fork: at sign-in Windows may still be making the taskbar: how long a window started in the
/// tray stays hidden without an icon, and how often it is looked for meanwhile, #129.)
const START_WAIT: Duration = Duration::from_secs(30);
const CHECK_START: Duration = Duration::from_secs(3);

/// (The fork: whether the icon is to be looked for now: `since` the last look, if there was one;
/// `starting`: none was found yet after a start in the tray. An icon that is there is left alone
/// while the window is on screen: a close looks for itself.)
fn check_due(hidden: bool, online: bool, starting: bool, since: Option<Duration>) -> bool {
    let every = if starting {
        CHECK_START
    } else if hidden {
        CHECK_HIDDEN
    } else {
        CHECK_MISSING
    };
    (hidden || !online) && since.is_none_or(|since| since >= every)
}

/// Reuse the folder pane's cached counts for Inboxes of the owner's server accounts,
/// the same account and folder scope as new-mail alerts. Shared, local and imported
/// mail, and mail filed outside the Inbox, must not keep the indicator lit.
fn has_unread(session: &mut mailcraft_engine::Session) -> bool {
    unread_inbox_count(session) > 0
}

/// How many messages the tray's dot stands for: the unread mail in the Inboxes of the owner's
/// server accounts. The Dock's number (`dock_badge`, #2859) is this count, so the two agree.
pub fn unread_inbox_count(session: &mut mailcraft_engine::Session) -> usize {
    use mailcraft_model::FolderKind;
    let counts = session.folder_counts();
    session
        .mailbox
        .folders
        .iter()
        .filter(|f| {
            f.kind == FolderKind::Inbox
                && session.mailbox.account(f.account).is_some_and(|a| !a.is_shared() && a.kind.has_server())
                && session.mailbox.counts_as_new_mail(f.account)
        })
        .fold(0usize, |sum, f| sum.saturating_add(counts.unread(f.id)))
}

/// Windows, Linux and the BSDs use the app icon. Generate the badge once, never on each frame,
/// and composite it into the icon so desktops cannot place it in a different corner.
#[cfg(any(test, not(target_os = "macos")))]
fn icons() -> Option<[egui::IconData; 2]> {
    let plain = crate::app_icon()?;
    let mut badged = plain.clone();
    let side = badged.width.min(badged.height) as f32;
    let center = side * 0.20;
    let radius = side * 0.15;
    let rim = side * 0.035;
    let width = usize::try_from(badged.width).ok().filter(|w| *w > 0)?;
    for (i, pixel) in badged.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (i % width) as f32 + 0.5 - center;
        let y = (i / width) as f32 + 0.5 - center;
        let distance = x.hypot(y);
        let coverage = (radius + rim + 0.5 - distance).clamp(0.0, 1.0);
        if coverage == 0.0 {
            continue;
        }
        let red = (radius + 0.5 - distance).clamp(0.0, 1.0);
        let color = [255.0 - red * 25.0, 255.0 - red * 215.0, 255.0 - red * 200.0];
        let alpha = coverage + f32::from(pixel[3]) / 255.0 * (1.0 - coverage);
        for (channel, color) in pixel.iter_mut().take(3).zip(color) {
            *channel = ((color * coverage + f32::from(*channel) * (alpha - coverage)) / alpha).round() as u8;
        }
        pixel[3] = (alpha * 255.0).round() as u8;
    }
    Some([plain, badged])
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub fn prefer_x11(close_to_tray: bool, reachable: impl FnOnce() -> bool) -> bool {
    close_to_tray && reachable()
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub fn x11_reachable() -> bool {
    if !std::env::var_os("DISPLAY").is_some_and(|display| !display.is_empty()) {
        return false;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    if std::thread::Builder::new()
        .name("probe-x11".into())
        .spawn(move || {
            let _ = tx.send(x11rb::connect(None).is_ok());
        })
        .is_err()
    {
        return false;
    }
    // Test reachability before the one event loop is built: winit 0.30 marks an event loop
    // created even on failure, so a failed forced build cannot be retried in this process.
    rx.recv_timeout(std::time::Duration::from_secs(1)).unwrap_or(false)
}

/// Native Wayland cannot hide a winit 0.30 window. Never swallow a close there.
pub fn can_hide(cc: &eframe::CreationContext<'_>) -> bool {
    #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly"))]
    {
        use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
        cc.display_handle().is_ok_and(|d| matches!(d.as_raw(), RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_)))
    }
    #[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly")))]
    {
        let _ = cc;
        cfg!(any(target_os = "windows", target_os = "macos"))
    }
}

/// muda's one menu handler is shared with the macOS application menu.
#[cfg(target_os = "macos")]
pub fn on_menu_event(ctx: &Context, id: &str) -> bool {
    match id {
        "mailcraft.tray.show" => {
            unhide_app();
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            ctx.request_repaint();
        }
        "mailcraft.tray.quit" => crate::quit::request(ctx),
        "mailcraft.tray.sync" => {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("mailcraft.tray.sync"), true));
            ctx.request_repaint();
        }
        _ => return false,
    }
    true
}

struct Signals {
    pending: AtomicU8,
    online: AtomicBool,
    ctx: Context,
}

impl Signals {
    fn send(&self, action: u8) {
        self.pending.fetch_or(action, Ordering::Relaxed);
        self.ctx.request_repaint();
    }

    fn online(&self, online: bool) {
        self.online.store(online, Ordering::Relaxed);
        // A hidden window must be reachable even if the desktop's tray disappears.
        self.ctx.request_repaint();
    }
}

pub struct Tray {
    backend: Option<backend::Backend>,
    signals: Arc<Signals>,
    hidden: bool,
    can_hide: bool,
    /// When the icon was last looked for ([`Tray::check`]).
    checked: Option<Instant>,
    /// The window is to come back minimized ([`Tray::take_back_minimized`]).
    back_minimized: bool,
    /// The program left the window minimized as its icon was missing, and the owner hasn't used it
    /// since: it goes back to the tray with the icon.
    left_minimized: bool,
    /// Started in the tray, and no icon found yet: until when the window stays hidden without one.
    waits_until: Option<Instant>,
}

impl Tray {
    /// Called on the GUI thread after eframe has created its window and event loop.
    /// `start_hidden`: this is a start in the tray.
    pub fn new(ctx: &Context, can_hide: bool, start_hidden: bool) -> Self {
        let signals = Arc::new(Signals { pending: AtomicU8::new(0), online: AtomicBool::new(false), ctx: ctx.clone() });
        let waits_until = start_hidden.then(|| Instant::now() + START_WAIT);
        Self { backend: None, signals, hidden: false, can_hide, checked: None, back_minimized: false, left_minimized: false, waits_until }
    }

    /// Whether the main window is put away in the tray.
    pub fn hidden(&self) -> bool {
        self.hidden
    }

    pub fn available(&self) -> bool {
        self.can_hide && self.signals.online.load(Ordering::Relaxed) && self.backend.as_ref().is_some_and(backend::Backend::ready)
    }

    pub fn show(&mut self, ctx: &Context) {
        #[cfg(target_os = "macos")]
        unhide_app();
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
        self.hidden = false;
        self.back_minimized = false;
        self.left_minimized = false;
        self.waits_until = None;
    }

    /// (The fork: Windows: look for the icon, put it back when it is gone, and remember what came
    /// of it. While Explorer hangs there is no look, and what the last one found still counts
    /// (#130). Elsewhere the desktop says itself when the tray comes and goes.)
    fn check(&mut self) {
        self.checked = Some(Instant::now());
        #[cfg(target_os = "windows")]
        {
            let was = self.signals.online.load(Ordering::Relaxed);
            if let Some(backend) = &mut self.backend
                && let Some(there) = backend.check(was)
            {
                if there != was {
                    self.signals.online(there);
                }
                if there {
                    self.waits_until = None;
                }
            }
        }
    }

    /// (The fork: whether the icon is missing, or may be: Windows refused a change to it.)
    fn missing(&self) -> bool {
        #[cfg(target_os = "windows")]
        if self.backend.as_ref().is_some_and(|backend| !backend.there) {
            return true;
        }
        !self.signals.online.load(Ordering::Relaxed)
    }

    /// (The fork: whether a close may put the window away in the tray now, with the icon looked
    /// for first when one is about to.)
    pub fn available_for_close(&mut self, ctx: &Context, app: &MailApp) -> bool {
        if crate::quit::about_to_hide(ctx, app) {
            self.check();
        }
        self.available()
    }

    /// (The fork: whether the host is to show the window minimized without the keyboard now, said
    /// once. No viewport command does that: they activate the window on the way.)
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn take_back_minimized(&mut self) -> bool {
        std::mem::take(&mut self.back_minimized)
    }

    /// After the app's logic: tray actions and existing requests to focus the window (a
    /// notification, another launch, an unsaved-work question) restore a hidden window too.
    pub fn pump(&mut self, ctx: &Context, app: &mut MailApp) {
        self.configure(app.ui.close_to_tray, backend::Backend::start);
        self.look_after_icon();
        let unread = self.backend.is_some() && has_unread(&mut app.session);
        if let Some(backend) = &mut self.backend {
            backend.poll(unread);
        }
        let pending = self.signals.pending.swap(0, Ordering::Relaxed);
        let sync = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("mailcraft.tray.sync"))).unwrap_or(false);
        if pending & SYNC != 0 || sync {
            let _ = app.run("ui.sync", serde_json::json!({}));
            // A sign-in or other question must be visible if Send/Receive needs one.
            self.show(ctx);
        }
        let wanted = std::mem::take(&mut app.wants_main);
        if wanted && !self.hidden {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        let focus = wanted
            || ctx.viewport(|v| {
                v.commands.iter().any(|c| matches!(c, ViewportCommand::Focus | ViewportCommand::Minimized(false) | ViewportCommand::Visible(true)))
            });
        if pending & QUIT != 0 {
            app.quit_requested = true;
        }
        // (The fork: restored or focused, the window is the owner's again.)
        if focus || ctx.input(|i| i.viewport().focused == Some(true) || i.viewport().minimized == Some(false)) {
            self.left_minimized = false;
        }
        if pending & (SHOW | QUIT) != 0 || app.quit_requested || self.hidden && (focus || !app.ui.close_to_tray) {
            self.show(ctx);
        } else if self.hidden && !self.available() {
            // (The fork: on Windows only the icon is missing: the owner may be typing elsewhere,
            // so the window goes to the taskbar. After a start in the tray it waits for one first.)
            if !cfg!(target_os = "windows") {
                self.show(ctx);
            } else if self.waits_until.is_none_or(|until| Instant::now() >= until) {
                self.hidden = false;
                self.back_minimized = true;
                self.left_minimized = true;
                self.waits_until = None;
                ctx.request_repaint();
            }
        } else if self.left_minimized && !self.hidden && self.available() {
            // (The fork: the icon is back, and the window is as the program left it.)
            self.left_minimized = false;
            hide(ctx);
        }
    }

    fn look_after_icon(&mut self) {
        let since = self.checked.map(|at| at.elapsed());
        if cfg!(target_os = "windows") && self.backend.is_some() && check_due(self.hidden, !self.missing(), self.waits_until.is_some(), since) {
            self.check();
        }
    }

    fn configure(&mut self, enabled: bool, start: impl FnOnce(Arc<Signals>) -> backend::Backend) {
        if enabled && self.backend.is_none() {
            // Each lifetime owns its signals: a callback from a stopped service cannot mark
            // its replacement online or deliver a late menu action to it.
            self.signals = Arc::new(Signals { pending: AtomicU8::new(0), online: AtomicBool::new(false), ctx: self.signals.ctx.clone() });
            self.backend = Some(start(self.signals.clone()));
            // An icon Windows refused is made to look made: it is looked for at once.
            self.check();
        } else if !enabled && self.backend.is_some() {
            self.backend = None;
            self.left_minimized = false;
            self.signals.online(false);
            self.signals.pending.store(0, Ordering::Relaxed);
        }
    }

    pub fn after_frame(&mut self, ctx: &Context) {
        #[cfg(target_os = "macos")]
        let native_hidden = Some(app_hidden());
        #[cfg(not(target_os = "macos"))]
        let native_hidden = None;
        self.after_frame_with_visibility(ctx, native_hidden);
    }

    fn after_frame_with_visibility(&mut self, ctx: &Context, native_hidden: Option<bool>) {
        if let Some(native_hidden) = native_hidden {
            let requested = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("mailcraft.tray.hidden"))).unwrap_or(false);
            // Track our own hide only: ordinary Cmd+H must keep working with the option off.
            // Dock unhide ends it. AppKit's state wins over earlier viewport commands.
            self.hidden = (self.hidden || requested) && native_hidden;
        } else {
            ctx.viewport(|v| {
                for command in &v.commands {
                    if let ViewportCommand::Visible(visible) = command {
                        self.hidden = !visible;
                    }
                }
            });
        }
        if self.hidden {
            ctx.request_repaint_after(Duration::from_secs(1));
        } else if cfg!(target_os = "windows") && self.backend.is_some() && (self.missing() || !self.available()) {
            // The missing icon is tried again although nothing else happens.
            ctx.request_repaint_after(CHECK_MISSING);
        }
    }
}

/// Whether the main window still counts as in the tray for the windows of the system
/// ([`MailApp::in_tray`]): while the tray has it hidden, and after it is shown until the system
/// says it has the keyboard. Used with X11 only: there the window is mapped some time after
/// `Visible(true)`, and until then the toolkit may still paint it outside its event loop, where
/// no window can be made. (Windows shows it at once, and macOS doesn't paint it while hidden.) A
/// window manager that refuses the keyboard leaves the windows waiting until the main window is
/// clicked.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly")),
    allow(dead_code)
)]
pub fn held_in_tray(hidden: bool, was: bool, focused: Option<bool>) -> bool {
    hidden || (was && focused != Some(true))
}

/// AppKit's application hide preserves Dock reopening; ordering the last window out does not.
pub fn hide(ctx: &Context) {
    #[cfg(all(target_os = "macos", not(test)))]
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("mailcraft.tray.hidden"), true));
        objc2_app_kit::NSApplication::sharedApplication(mtm).hide(None);
        return;
    }
    ctx.send_viewport_cmd(ViewportCommand::Visible(false));
}

#[cfg(target_os = "macos")]
pub fn unhide_app() {
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        objc2_app_kit::NSApplication::sharedApplication(mtm).unhide(None);
    }
}

#[cfg(target_os = "macos")]
fn app_hidden() -> bool {
    objc2::MainThreadMarker::new().is_some_and(|mtm| objc2_app_kit::NSApplication::sharedApplication(mtm).isHidden())
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly",
    target_os = "windows",
    target_os = "macos"
)))]
mod backend {
    pub struct Backend;
    impl Backend {
        pub fn start(_: std::sync::Arc<super::Signals>) -> Self {
            Self
        }
        pub fn poll(&mut self, _: bool) {}
        pub fn ready(&self) -> bool {
            false
        }
    }
}

#[cfg(test)]
#[path = "tray_tests.rs"]
mod tests;
