// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Windows notification area and macOS menu bar, created and owned on the GUI thread.

use std::sync::Arc;

#[cfg(target_os = "windows")]
use tray_icon::menu::MenuEvent;
use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[cfg(target_os = "windows")]
use super::{QUIT, SYNC};
use super::{SHOW, Signals};
use mailcraft_ui_egui::i18n::{self, Lang};

pub struct Backend {
    icon: Option<TrayIcon>,
    show: MenuItem,
    sync: MenuItem,
    quit: MenuItem,
    lang: Lang,
    icons: Option<[tray_icon::Icon; 2]>,
    badged: bool,
    /// (The fork: whether the last look found the icon, and no change to it was refused since.)
    pub there: bool,
    /// What each look at the icon finds, in order, with no icon made (tests).
    #[cfg(all(test, target_os = "windows"))]
    stand_in: Option<std::collections::VecDeque<bool>>,
    /// With a stand-in: whether Explorer hangs.
    #[cfg(all(test, target_os = "windows"))]
    pub hangs: bool,
}

type Failure = Box<dyn std::error::Error>;

impl Backend {
    pub fn start(signals: Arc<Signals>) -> Self {
        let (show, sync, quit) = mailcraft_ui_egui::menubar::tray_text();
        let show = MenuItem::with_id("mailcraft.tray.show", show, true, None);
        let sync = MenuItem::with_id("mailcraft.tray.sync", sync, true, None);
        let quit = MenuItem::with_id("mailcraft.tray.quit", quit, true, None);
        let built = read_icons().and_then(|icons| Ok((build([&show, &sync, &quit], icons[0].clone())?, icons)));
        let (icon, icons) = match built {
            Ok((icon, icons)) => (Some(icon), Some(icons)),
            Err(e) => {
                let closing = if cfg!(target_os = "windows") { "minimize" } else { "exit" };
                log::warn!("system tray unavailable; closing will {closing} MailCraft: {e}");
                (None, None)
            }
        };
        signals.online(icon.is_some());
        // muda has one global menu handler. The macOS app menu dispatches our ids too.
        #[cfg(target_os = "windows")]
        {
            let signals = signals.clone();
            MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
                if let Some(action) = menu_action(event.id.as_ref()) {
                    signals.send(action);
                }
            })));
        }
        let clicks = signals;
        TrayIconEvent::set_event_handler(Some(move |event| {
            if matches!(event, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) {
                clicks.send(SHOW);
            }
        }));
        Self {
            icon,
            show,
            sync,
            quit,
            lang: i18n::current(),
            icons,
            badged: false,
            there: true,
            #[cfg(all(test, target_os = "windows"))]
            stand_in: None,
            #[cfg(all(test, target_os = "windows"))]
            hangs: false,
        }
    }

    /// (The fork: whether the icon really is in the notification area, put back when it is not
    /// (#128). The library says an icon was made even when Windows refused it, and isn't told when
    /// it is lost later. `was`: what the last look found; the log hears of a change only. `None`:
    /// Explorer hangs, so nothing was looked for: each question to it would hold up the window, #130.)
    #[cfg(target_os = "windows")]
    pub fn check(&mut self, was: bool) -> Option<bool> {
        if self.taskbar_hangs() {
            log::debug!("the taskbar doesn't answer; the system tray icon is looked for later");
            return None;
        }
        self.there = self.look(was);
        Some(self.there)
    }

    /// Asked of Windows, not of the taskbar, so it doesn't wait.
    #[cfg(target_os = "windows")]
    fn taskbar_hangs(&self) -> bool {
        #[cfg(test)]
        if self.stand_in.is_some() {
            return self.hangs;
        }
        winit::platform::windows::taskbar_hangs()
    }

    #[cfg(target_os = "windows")]
    fn look(&mut self, was: bool) -> bool {
        let Err(gone) = self.probe() else {
            if !was {
                log::warn!("the system tray icon is there again");
            }
            return true;
        };
        match self.put_back().and_then(|()| self.probe()) {
            Ok(()) => {
                log::warn!("the system tray icon was missing and has been put back: {gone}");
                true
            }
            Err(e) => {
                if was {
                    log::warn!("the system tray icon is missing and couldn't be put back; closing will minimize MailCraft: {e}");
                }
                false
            }
        }
    }

    /// Setting the tooltip it already has fails when Windows doesn't have the icon.
    #[cfg(target_os = "windows")]
    fn probe(&mut self) -> Result<(), Failure> {
        #[cfg(test)]
        if let Some(found) = &mut self.stand_in {
            return if found.pop_front().unwrap_or(false) { Ok(()) } else { Err("not there (stand-in)".into()) };
        }
        Ok(self.icon.as_ref().ok_or("it couldn't be made")?.set_tooltip(Some(TOOLTIP))?)
    }

    /// The icon made anew: same menu (its texts follow the language), and with the dot when it
    /// had one. The handlers are the program's, not the icon's, and stay as they are.
    #[cfg(target_os = "windows")]
    fn put_back(&mut self) -> Result<(), Failure> {
        #[cfg(test)]
        if self.stand_in.is_some() {
            return Ok(());
        }
        // The old one first: letting go of it takes it out of the notification area.
        self.icon = None;
        let [plain, unread] = match &self.icons {
            Some(icons) => icons.clone(),
            None => self.icons.insert(read_icons()?).clone(),
        };
        self.icon = Some(build([&self.show, &self.sync, &self.quit], if self.badged { unread } else { plain })?);
        Ok(())
    }

    /// A backend that makes no icon: `found` is what each look at it finds.
    #[cfg(all(test, target_os = "windows"))]
    pub fn stand_in(found: &[bool]) -> Self {
        let item = || MenuItem::new("", true, None);
        Self {
            icon: None,
            show: item(),
            sync: item(),
            quit: item(),
            lang: i18n::current(),
            icons: None,
            badged: false,
            there: true,
            stand_in: Some(found.iter().copied().collect()),
            hangs: false,
        }
    }

    pub fn poll(&mut self, badged: bool) {
        // (The fork: not while the icon is gone: put back, it is the one that is due.)
        if self.badged != badged
            && self.there
            && let (Some(icon), Some([plain, unread])) = (&self.icon, &self.icons)
        {
            let next = Some(if badged { unread } else { plain }.clone());
            #[cfg(target_os = "macos")]
            let updated = icon.set_icon_templated(next);
            #[cfg(not(target_os = "macos"))]
            let updated = icon.set_icon(next);
            match updated {
                Ok(()) => self.badged = badged,
                Err(e) => {
                    log::debug!("tray icon couldn't be updated: {e}");
                    // (The fork: on Windows it may be gone: not tried again before the next look,
                    // which `Tray::missing` asks for. Elsewhere nothing looks for it.)
                    self.there = !cfg!(target_os = "windows");
                }
            }
        }
        let lang = i18n::current();
        if self.lang != lang {
            self.lang = lang;
            let (show, sync, quit) = mailcraft_ui_egui::menubar::tray_text();
            self.show.set_text(show);
            self.sync.set_text(sync);
            self.quit.set_text(quit);
        }
    }
    pub fn ready(&self) -> bool {
        #[cfg(all(test, target_os = "windows"))]
        if self.stand_in.is_some() {
            return true;
        }
        self.icon.is_some()
    }
}

const TOOLTIP: &str = "MailCraft";

/// The icon as it is, and with the dot for unread mail.
fn read_icons() -> Result<[tray_icon::Icon; 2], Failure> {
    #[cfg(target_os = "macos")]
    let [plain, badged] = super::template_icons();
    #[cfg(not(target_os = "macos"))]
    let [plain, badged] = super::icons().ok_or("MailCraft icon couldn't be read")?;
    Ok([to_icon(plain)?, to_icon(badged)?])
}

/// The icon with its menu: Show, Send/Receive and, apart, Quit.
fn build([show, sync, quit]: [&MenuItem; 3], icon: tray_icon::Icon) -> Result<TrayIcon, Failure> {
    let menu = Menu::new();
    menu.append_items(&[show, sync, &PredefinedMenuItem::separator(), quit])?;
    let builder = TrayIconBuilder::new();
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.with_icon(icon);
    Ok(builder.with_tooltip(TOOLTIP).with_menu(Box::new(menu)).with_menu_on_left_click(cfg!(target_os = "macos")).build()?)
}

/// macOS draws the icon at 2 pixels per point, so the 36 px artwork is 18 points high and stays
/// sharp on Retina displays; elsewhere the scale is not used.
fn to_icon(icon: egui::IconData) -> Result<tray_icon::Icon, tray_icon::BadIcon> {
    let scale = if cfg!(target_os = "macos") { 2.0 } else { 1.0 };
    tray_icon::Icon::from_rgba_with_scale(icon.rgba, icon.width, icon.height, scale)
}

#[cfg(target_os = "windows")]
fn menu_action(id: &str) -> Option<u8> {
    match id {
        "mailcraft.tray.show" => Some(SHOW),
        "mailcraft.tray.quit" => Some(QUIT),
        "mailcraft.tray.sync" => Some(SYNC),
        _ => None,
    }
}
