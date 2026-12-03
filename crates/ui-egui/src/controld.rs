// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! fork: how ControlD sees what a mail points to (spec `docs/superpowers/specs/2026-12-03-controld-design.md`):
//! a small icon after each link in the reading pane, and a label on each row of the mail list.
//!
//! Off unless the owner turns it on in File › Options. Only a registrable domain is ever handed to
//! the host ([`Services::controld`]), never an address or a link, and only
//!
//! - while the switch is on and the program is not working offline;
//! - never for mail in Junk E-mail, as no sender image is;
//! - the sender's domain only when the server that took the mail in vouches for its sender
//!   (DMARC, [`crate::reading::remote::vouched`]): a forged bank's `From:` would earn the bank's
//!   harmless label;
//! - a link's domain for any other mail: it goes to ControlD, the owner's own DNS filter, and not
//!   to the domain, which learns nothing of it.
//!
//! The row label is the sender's, raised only by a dangerous or adult link
//! (`mailcraft_model::controld::row_label`). What comes back is kept in memory while the program
//! runs; the host keeps it on disk. "Still classifying" is asked again after a few minutes.
//!
//! [`Services::controld`]: crate::Services::controld

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{Color32, Painter, Rect, Ui, pos2, vec2};
use mailcraft_model::controld::{Icon, Label, Security, Severity, Verdict, link_sites};
use mailcraft_model::{Id, Message};
use serde_json::{Value, json};

use crate::MailApp;
use crate::reading::images;
use crate::theme::Tokens;

/// Most domains the host looks up at a time.
const AT_A_TIME: usize = 4;
/// Most domains waiting for their turn.
const MAX_WANTED: usize = 256;
/// Most domains whose answer is kept in memory.
const MAX_KNOWN: usize = 4_000;
/// Most messages whose link domains are kept.
const MAX_MESSAGES: usize = 1_000;
/// Most link domains of one message asked about.
const MAX_SITES: usize = 24;
/// Most message bodies read for their links in one frame: the rest in the next.
const READ_PER_FRAME: usize = 2;
/// How long the host is waited on for one domain, in milliseconds: four resolvers and Dragonfly,
/// each 10 s at most.
const PATIENCE_MS: f64 = 90_000.0;
/// When a domain Dragonfly is still classifying is asked about again (the host asks Dragonfly
/// again after 5 minutes), and one the host had nothing for.
const PENDING_AGAIN_MS: f64 = 5.0 * 60_000.0 + 5_000.0;
const MISSING_AGAIN_MS: f64 = 30.0 * 60_000.0;
/// Most new messages waiting to have their domains asked about.
const MAX_ARRIVED: usize = 64;

/// What is known of one domain.
enum Look {
    /// The host is looking (since when, in milliseconds); with what was known before, shown
    /// meanwhile.
    Asked(Receiver<Result<Verdict, String>>, f64, Option<Verdict>),
    /// Its verdict, and when it came.
    Known(Verdict, f64),
    /// Nothing to be had, for now (since when).
    Missing(f64),
}

/// ControlD's verdicts, for as long as the program runs.
#[derive(Default)]
pub struct ControlD {
    looks: HashMap<String, Look>,
    /// Domains wanted on screen that nothing is known of yet; the open message's first.
    wanted: VecDeque<String>,
    /// The frame arrivals were last looked for in.
    ticked: Option<u64>,
    /// The frame and how many bodies were read for their links in it.
    read: (u64, usize),
    /// The link domains of each message, by its id.
    sites: HashMap<Id, Arc<[String]>>,
    /// Handed to the host with every look-up, weakly: gone with this state, it stops.
    alive: Arc<()>,
    /// The newest message there was when last looked: what comes after it is new mail.
    seen_up_to: Option<Id>,
    /// New messages whose domains are still to be asked about, the oldest first.
    arrived: VecDeque<Id>,
}

/// Whether anything is asked or shown at all.
fn on(app: &MailApp) -> bool {
    app.ui.controld && app.services.controld.is_some()
}

/// Take in what the host found, and hand it the domains wanted. Once a frame.
fn tick(app: &mut MailApp, ctx: &egui::Context) {
    let frame = images::frame(ctx);
    let offline = app.offline();
    let state = &mut app.controld;
    if state.ticked == Some(frame) {
        return;
    }
    state.ticked = Some(frame);
    let now = crate::now_ms();
    let mut flying = 0;
    let mut again = Vec::new();
    for (site, look) in state.looks.iter_mut() {
        match look {
            Look::Asked(answer, since, before) => {
                *look = match answer.try_recv() {
                    Ok(Ok(verdict)) => Look::Known(verdict, now),
                    // What was known stays: the host answers from its file, or not at all.
                    Ok(Err(_)) | Err(TryRecvError::Disconnected) => before.take().map_or(Look::Missing(now), |v| Look::Known(v, now)),
                    Err(TryRecvError::Empty) if now - *since > PATIENCE_MS => before.take().map_or(Look::Missing(now), |v| Look::Known(v, now)),
                    Err(TryRecvError::Empty) => {
                        flying += 1;
                        continue;
                    }
                };
                ctx.request_repaint();
            }
            Look::Known(verdict, at) if verdict.pending && now - *at > PENDING_AGAIN_MS => again.push(site.clone()),
            Look::Missing(at) if now - *at > MISSING_AGAIN_MS => again.push(site.clone()),
            _ => {}
        }
    }
    // Asked again the next time it is on screen; meanwhile what it said stays shown.
    for site in again {
        if let Some(Look::Known(_, at) | Look::Missing(at)) = state.looks.get_mut(&site) {
            *at = now;
        }
        if state.wanted.len() < MAX_WANTED && !state.wanted.contains(&site) {
            state.wanted.push_back(site);
        }
    }
    if offline {
        state.wanted.clear();
        return;
    }
    let Some(look_up) = &app.services.controld else { return };
    while flying < AT_A_TIME {
        let Some(site) = state.wanted.pop_front() else { break };
        if matches!(state.looks.get(&site), Some(Look::Asked(..))) {
            continue;
        }
        if state.looks.len() >= MAX_KNOWN && !state.looks.contains_key(&site) {
            // Forget what isn't on its way, to make room; it is asked for again when shown.
            state.looks.retain(|_, look| matches!(look, Look::Asked(..)));
        }
        let answer = look_up(site.clone(), Arc::downgrade(&state.alive));
        // What was known stays shown while it is asked again.
        let before = match state.looks.remove(&site) {
            Some(Look::Known(verdict, _)) => Some(verdict),
            _ => None,
        };
        state.looks.insert(site, Look::Asked(answer, now, before));
        flying += 1;
    }
    if flying > 0 {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

impl ControlD {
    /// What is known of `site`; one nothing is known of is wanted (`first`: before the rest).
    fn known(&mut self, site: &str, first: bool) -> Option<Verdict> {
        match self.looks.get(site) {
            Some(Look::Known(verdict, _)) => Some(verdict.clone()),
            Some(Look::Asked(_, _, before)) => before.clone(),
            Some(Look::Missing(_)) => None,
            None => {
                if !self.wanted.iter().any(|w| w == site) {
                    if first {
                        self.wanted.push_front(site.to_string());
                        self.wanted.truncate(MAX_WANTED);
                    } else if self.wanted.len() < MAX_WANTED {
                        self.wanted.push_back(site.to_string());
                    }
                }
                None
            }
        }
    }
}

/// The domain `m` is from, when it may be asked about: its server vouches for its sender. Never
/// one of the owner's own addresses.
fn sender_site(app: &MailApp, m: &Message) -> Option<String> {
    if !crate::reading::remote::vouched(app.session.mailbox.account(m.account), m) {
        return None;
    }
    let own: HashSet<String> = app.session.mailbox.accounts.iter().map(|a| a.email.trim().to_lowercase()).filter(|a| !a.is_empty()).collect();
    mailcraft_model::folder_sites::sender_site(m, &own)
}

/// The link domains of blocks of a body.
fn sites_of(blocks: &[mailcraft_html::Block]) -> Arc<[String]> {
    let mut out: Vec<String> = Vec::new();
    for (_, href) in mailcraft_engine::sender_warnings::links(blocks) {
        for site in link_sites(&href) {
            if out.len() < MAX_SITES && !out.contains(&site) {
                out.push(site);
            }
        }
    }
    out.into()
}

/// The link domains of `m`, read from its body when there is budget left this frame; `None` until
/// then (a repaint comes for it).
fn message_sites(app: &mut MailApp, ctx: &egui::Context, m: &Message) -> Option<Arc<[String]>> {
    if let Some(sites) = app.controld.sites.get(&m.id) {
        return Some(sites.clone());
    }
    let frame = images::frame(ctx);
    let state = &mut app.controld;
    if state.read.0 != frame {
        state.read = (frame, 0);
    }
    if state.read.1 >= READ_PER_FRAME {
        ctx.request_repaint();
        return None;
    }
    state.read.1 += 1;
    // Its HTML as the reading pane reads it, else what it shows of its text part; nothing while
    // its HTML is kept outside memory.
    let blocks = match m.body.html.as_deref() {
        _ if m.html_kept() => Vec::new(),
        Some(html) => mailcraft_html::parse_text(html),
        None => mailcraft_html::text_blocks(&m.shown_text()),
    };
    let sites = sites_of(&blocks);
    if state.sites.len() >= MAX_MESSAGES {
        state.sites.clear();
    }
    state.sites.insert(m.id, sites.clone());
    Some(sites)
}

/// The label of `m`'s row: its sender's domain's, raised by a dangerous or adult link. None while
/// the switch is off, for Junk E-mail, and while nothing is known.
pub fn row_label(app: &mut MailApp, ctx: &egui::Context, m: &Message) -> Option<Label> {
    if !on(app) || app.session.mailbox.in_junk(m.folder) {
        return None;
    }
    tick(app, ctx);
    let sender = sender_site(app, m).and_then(|site| app.controld.known(&site, false));
    let sites = message_sites(app, ctx, m).unwrap_or_default();
    let links: Vec<Verdict> = sites.iter().filter_map(|site| app.controld.known(site, false)).collect();
    mailcraft_model::controld::row_label(sender.as_ref(), &links)
}

/// What ControlD says of the links of a message being read, for the reading pane (`reading::view::paint`).
#[derive(Default)]
pub struct Seen {
    verdicts: HashMap<String, Verdict>,
}

impl Seen {
    /// The verdict a link to `url` wears: the worst of its domains'.
    fn of(&self, url: &str) -> Option<&Verdict> {
        if self.verdicts.is_empty() {
            return None;
        }
        link_sites(url).iter().filter_map(|site| self.verdicts.get(site)).max_by_key(|v| v.label().map(|l| l.severity))
    }

    /// The icon after a link to `url`; none while nothing is known.
    pub fn icon(&self, url: &str) -> Option<Icon> {
        self.of(url)?.icon()
    }

    /// The lines its tip adds: the category and how sure Dragonfly is, why, and which resolver
    /// blocks it.
    pub fn tip(&self, url: &str) -> Vec<String> {
        let Some(verdict) = self.of(url) else { return Vec::new() };
        let mut lines = Vec::new();
        match verdict.top() {
            Some(c) => {
                lines.push(crate::i18n::fmt(
                    tl!("ControlD: {category} ({confidence})"),
                    &[("category", &c.name), ("confidence", &c.confidence_label)],
                ));
                if !c.reasoning.is_empty() {
                    lines.push(c.reasoning.clone());
                }
            }
            None => {
                if let Some(security) = verdict.blocked {
                    lines.push(crate::i18n::fmt(tl!("ControlD: {category}"), &[("category", security_name(security))]));
                }
            }
        }
        if let Some(security) = verdict.blocked {
            lines.push(crate::i18n::fmt(tl!("Blocked by ControlD {resolver}"), &[("resolver", security.resolver())]));
        }
        lines
    }
}

/// What ControlD says of the link domains of `m`, being read, whose body is `blocks`; its sender's
/// domain and its links' are asked about before any row's.
pub fn reader(app: &mut MailApp, ctx: &egui::Context, m: &Message, blocks: &[mailcraft_html::Block]) -> Seen {
    if !on(app) || app.session.mailbox.in_junk(m.folder) {
        return Seen::default();
    }
    tick(app, ctx);
    let sites = match app.controld.sites.get(&m.id) {
        Some(sites) => sites.clone(),
        None => {
            let sites = sites_of(blocks);
            app.controld.sites.insert(m.id, sites.clone());
            sites
        }
    };
    // Asked first: pushed to the front in reverse, so they go in order, the sender's leading.
    let mut verdicts = HashMap::new();
    for site in sites.iter().rev() {
        if let Some(verdict) = app.controld.known(site, true) {
            verdicts.insert(site.clone(), verdict);
        }
    }
    if let Some(site) = sender_site(app, m) {
        let _ = app.controld.known(&site, true);
    }
    Seen { verdicts }
}

/// New mail, as it arrives: its sender's and its links' domains are asked about as if its row had
/// been shown, by the same rules (not in Junk E-mail, the sender only when vouched for, nothing
/// while offline). Once a frame, while the switch is on; the mail there when it was turned on, or
/// when the program started, waits for its row.
pub(crate) fn arrivals(app: &mut MailApp, ctx: &egui::Context) {
    if !on(app) {
        return;
    }
    let newest = app.session.mailbox.messages.last_key_value().map(|(id, _)| *id);
    let state = &mut app.controld;
    match (state.seen_up_to, newest) {
        (None, _) => state.seen_up_to = Some(newest.unwrap_or(0)),
        (Some(last), Some(newest)) if newest > last => {
            for (id, m) in app.session.mailbox.messages.range(last.saturating_add(1)..) {
                if !m.draft && state.arrived.len() < MAX_ARRIVED {
                    state.arrived.push_back(*id);
                }
            }
            state.seen_up_to = Some(newest);
        }
        _ => {}
    }
    // Kept while working offline: asked about once back online. What earlier frames queued is
    // handed over even when nothing new is waiting.
    if app.offline() {
        return;
    }
    tick(app, ctx);
    if app.controld.arrived.is_empty() {
        return;
    }
    while let Some(id) = app.controld.arrived.front().copied() {
        let Some(m) = app.session.mailbox.messages.get(&id).cloned() else {
            app.controld.arrived.pop_front();
            continue;
        };
        if app.session.mailbox.in_junk(m.folder) {
            app.controld.arrived.pop_front();
            continue;
        }
        // Its body is read within the frame's budget: the rest in the next frames.
        let Some(sites) = message_sites(app, ctx, &m) else { break };
        app.controld.arrived.pop_front();
        if let Some(site) = sender_site(app, &m) {
            let _ = app.controld.known(&site, false);
        }
        for site in sites.iter() {
            let _ = app.controld.known(site, false);
        }
    }
}

/// A security category's name, in the window's language.
pub fn security_name(security: Security) -> &'static str {
    match security {
        Security::Malware => tl!("Malware"),
        Security::Ads => tl!("Ads & Tracking"),
        Security::Social => tl!("Social"),
        Security::Adult => tl!("Adult"),
    }
}

/// A label's text: Dragonfly's name for it, else its security category's.
pub fn label_text(label: &Label) -> String {
    match (label.name.is_empty(), label.security) {
        (true, Some(security)) => security_name(security).to_string(),
        _ => label.name.clone(),
    }
}

/// The colour of a label's pill: red for danger, amber for sensitive, else the quiet grey.
pub fn label_fill(label: &Label, t: &Tokens) -> Color32 {
    match label.severity {
        Severity::Dangerous => t.red,
        Severity::Sensitive => t.orange,
        _ => t.pressed,
    }
}

/// Paint a row's label as a pill that ends at `right`, centred on `y`; where it went. The same in
/// the list with columns and without.
pub fn paint_label(p: &Painter, label: &Label, right: f32, y: f32, t: &Tokens) -> Rect {
    let fill = label_fill(label, t);
    let ink = t.text_ink_on(t.text, fill);
    let galley = p.layout_no_wrap(label_text(label), crate::theme::regular(10.0), ink);
    let w = galley.size().x + 10.0;
    let pill = Rect::from_min_max(pos2(right - w, y - 7.0), pos2(right, y + 7.0));
    p.rect_filled(pill, 7.0, fill);
    p.galley(pos2(pill.min.x + 5.0, y - galley.size().y / 2.0), galley, ink);
    pill
}

/// What a row's label says under the pointer.
pub fn label_tip(label: &Label) -> String {
    crate::i18n::fmt(tl!("ControlD: {category}"), &[("category", &label_text(label))])
}

/// Paint `icon` into `r` (a square of about 10 points).
pub fn paint_icon(p: &Painter, r: Rect, icon: &Icon, t: &Tokens) {
    let c = r.center();
    let s = r.width().min(r.height()) / 2.0;
    match icon {
        Icon::Danger => {
            // A shield.
            let points = vec![
                pos2(c.x - s * 0.85, c.y - s * 0.75),
                pos2(c.x, c.y - s),
                pos2(c.x + s * 0.85, c.y - s * 0.75),
                pos2(c.x + s * 0.75, c.y + s * 0.2),
                pos2(c.x, c.y + s),
                pos2(c.x - s * 0.75, c.y + s * 0.2),
            ];
            p.add(egui::Shape::convex_polygon(points, t.red, egui::Stroke::NONE));
        }
        Icon::Adult => {
            p.rect_stroke(r, 2.0, egui::Stroke::new(1.0, t.orange), egui::StrokeKind::Inside);
            p.text(c, egui::Align2::CENTER_CENTER, "18", egui::FontId::proportional(s * 1.1), t.orange);
        }
        Icon::Ads => {
            // An eye.
            let eye: Vec<egui::Pos2> = (0..=16)
                .map(|n| {
                    let a = std::f32::consts::TAU * n as f32 / 16.0;
                    pos2(c.x + s * a.cos(), c.y + s * 0.55 * a.sin())
                })
                .collect();
            p.add(egui::Shape::closed_line(eye, egui::Stroke::new(1.0, t.text_dim)));
            p.circle_filled(c, s * 0.35, t.text_dim);
        }
        Icon::Social => crate::icons::paint(p, r, "people", t.text_dim, t.text_dim),
        Icon::Group(group) => {
            let name = match group.as_str() {
                "media" => "picture",
                "commerce" => "work",
                "info" => "info",
                "lifestyle" => "react",
                "sensitive" => "warning",
                "social" => "people",
                "tech" => "server",
                _ => "globe",
            };
            crate::icons::paint(p, r, name, t.text_dim, t.text_dim);
        }
    }
}

/// The row of File › Options: the switch, and what it tells whom.
pub fn options(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    let mut on = app.ui.controld;
    if ui.checkbox(&mut on, tl!("Classify links with ControlD")).changed() {
        let _ = app.run("ui.controld", json!({"value": on}));
    }
    let said = tl!(
        "Shows how ControlD classifies what a mail points to: an icon after each link, and a label on each mail in the list. The domains of links and senders (never addresses or whole links) are sent to ControlD's free resolvers and its Dragonfly classifier, and remembered on this computer. Never for Junk E-mail, and a sender's domain only when your mail server confirms the mail is from them."
    );
    ui.label(egui::RichText::new(said).color(t.text_dim));
}

/// `ui.controld`, forgetting what is in memory when it is turned off.
pub(crate) fn ui_command(app: &mut MailApp, id: &str, p: &Value) -> Option<Result<Value, String>> {
    (id == "ui.controld").then(|| {
        let on = p.get("value").and_then(Value::as_bool).unwrap_or(!app.ui.controld);
        app.ui.controld = on;
        if !on {
            app.controld = ControlD::default();
        }
        Ok(json!({"value": on}))
    })
}

/// The size of the square a link's icon is painted in.
pub const ICON: f32 = 9.0;

/// Where a link's icon goes: after the end of its last character, raised as a superscript.
pub fn icon_rect(last: Rect) -> Rect {
    Rect::from_min_size(pos2(last.max.x + 1.0, last.min.y), vec2(ICON, ICON))
}

#[cfg(test)]
#[path = "controld_tests.rs"]
mod tests;
