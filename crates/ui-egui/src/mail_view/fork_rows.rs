// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! fork: what the fork's rows show that upstream's don't, painted here so that `row_lines` stays
//! close to upstream's: the relevance of a search's result, ControlD's label, the folder before
//! the subject, the sender in Normal and Folder & subject rows, and what a search's words matched.

use egui::{Align2, Color32, Pos2, Rect, Sense, Ui, pos2, vec2};
use mailcraft_engine::Session;
use mailcraft_engine::list::Row;
use mailcraft_model::{Folder, FolderKind, Message};

use super::LIST_TEXT;
use crate::control::HitMap;
use crate::theme::{Tokens, paint_clipped, regular, semibold};
use crate::{MailApp, icons};

/// The Score column of a free-text search: room for "100".
const SCORE_W: f32 = 24.0;

/// What the account a message came to is called: its address, else its name.
pub(super) fn origin_account_name(s: &Session, m: &Message) -> String {
    s.mailbox
        .account(m.origin_account())
        .map(|a| if a.email.is_empty() { a.name.clone() } else { a.email.clone() })
        .unwrap_or_else(|| format!("{} #{}", tl!("Unavailable account"), m.origin_account()))
}

/// A conversation's count, ending at `end` (before the time): where it starts.
pub(super) fn count_before_time(hit: &mut HitMap, ui: &Ui, row: &Row, end: Pos2) -> f32 {
    let (t, p) = (Tokens::get(ui.ctx()), ui.painter());
    let n = row.size().to_string();
    let w = n.len() as f32 * 6.5 + 10.0;
    let br = Rect::from_min_max(pos2(end.x - w, end.y - 7.0), pos2(end.x, end.y + 7.0));
    p.rect_filled(br, 7.0, t.pressed);
    p.text(br.center(), Align2::CENTER_CENTER, n, regular(10.0), t.text_dim);
    hit.add("conversationCount", row.id, br);
    br.min.x
}

/// While a free-text search is in effect, the row's relevance: a right-aligned number in a column
/// of its own ending at `end`, and under the pointer how each term matched. Where the column
/// starts, and what each term was found in ([`match_pills`]).
pub(super) fn score(s: &Session, hit: &mut HitMap, ui: &Ui, row: &Row, end: Pos2) -> Option<(f32, Vec<String>)> {
    let (score, detail, labels) = crate::search_options::free_text_active(s).then(|| crate::search_options::score(row)).flatten()?;
    let t = Tokens::get(ui.ctx());
    let column = Rect::from_min_max(pos2(end.x - SCORE_W, end.y - 8.0), pos2(end.x, end.y + 8.0));
    ui.painter().text(end, Align2::RIGHT_CENTER, score.to_string(), semibold(LIST_TEXT), t.text_dim);
    let mut tip = crate::i18n::fmt(tl!("Relevance {score} of 100"), &[("score", &score.to_string())]);
    for line in &detail {
        tip.push('\n');
        tip.push_str(line);
    }
    let _ = ui.interact(column, ui.scope_id().with(("msg_score", (row.id, row.copy))), Sense::hover()).on_hover_text(tip);
    hit.add("messageScore", row.id, column);
    Some((column.min.x, labels))
}

/// ControlD's label of the message, a pill ending at `end`; under the pointer, whose it is. Where
/// it starts.
pub(super) fn controld_pill(hit: &mut HitMap, ui: &Ui, row: &Row, label: &mailcraft_model::controld::Label, end: Pos2) -> f32 {
    let pill = crate::controld::paint_label(ui.painter(), label, end.x, end.y, &Tokens::get(ui.ctx()));
    let _ =
        ui.interact(pill, ui.scope_id().with(("msg_controld", (row.id, row.copy))), Sense::hover()).on_hover_text(crate::controld::label_tip(label));
    hit.add("messageControlD", row.id, pill);
    pill.min.x
}

/// The folder a row names before its subject: its tag, or its icon in the origin's colour, then
/// its name and "›". The name is left out where the list already says it (an Inbox in All
/// inboxes, a unified folder's own name); the whole label, with whose it is, comes under the
/// pointer.
pub(super) struct FolderLabel {
    full: String,
    name: String,
    tag: Option<String>,
}

impl FolderLabel {
    pub(super) fn of(s: &Session, m: &Message, folder: &Folder, folder_rows: bool, unified: bool) -> Self {
        let view = &s.view;
        let tag = s.mailbox.tag_of(folder.id).map(str::to_owned);
        let inboxes = view.scope == mailcraft_engine::Scope::Inboxes;
        if !(view.search_folder.is_some() || view.filing.is_some() || inboxes || unified) {
            let label = crate::nav::result_folder_label(&s.mailbox, folder);
            return Self { full: label.clone(), name: label, tag };
        }
        let account = origin_account_name(s, m);
        let origin = match m.origin_alias() {
            Some(alias) => format!("{account} · {alias}"),
            None => account,
        };
        let name = crate::nav::folder_name(folder);
        let implied = (inboxes && folder.kind == FolderKind::Inbox)
            || (view.filing.is_some() && s.mailbox.folder(view.folder).is_some_and(|f| crate::nav::folder_name(f) == name));
        let full = crate::i18n::fmt(tl!("{folder} - {mailbox}"), &[("folder", name), ("mailbox", &origin)]);
        Self { full, name: if implied && !folder_rows { String::new() } else { name.to_string() }, tag }
    }

    /// Whether its name already says who the message is from.
    pub(super) fn says(&self, who: &str) -> bool {
        !self.name.is_empty() && self.name.trim().eq_ignore_ascii_case(who.trim())
    }

    /// Paints it from `at`, to `end` at most: where it ends.
    pub(super) fn paint(
        &self,
        app: &mut MailApp,
        ui: &Ui,
        row: &Row,
        m: &Message,
        at: Pos2,
        end: f32,
        origin_color: Option<mailcraft_model::Rgb>,
    ) -> f32 {
        let ink = origin_color.map(crate::theme::c32);
        let site = crate::sender_images::folder_icon(app, ui.ctx(), m.folder);
        let t = Tokens::get(ui.ctx());
        let end = paint_folder_prefix(ui.painter(), at, (end - at.x).max(0.0), &self.name, site.as_ref(), self.tag.as_deref(), ink, &t);
        if end > at.x {
            if site.is_some() {
                app.hit.add("messageFolderIcon", row.id, Rect::from_min_size(pos2(at.x, at.y - 6.0), vec2(12.0, 12.0)));
            }
            let label = Rect::from_min_max(pos2(at.x, at.y - 7.0), pos2(end, at.y + 7.0));
            let _ = ui.interact(label, ui.scope_id().with(("msg_folder", (row.id, row.copy))), Sense::hover()).on_hover_text(self.full.as_str());
            app.hit.add("messageFolder", row.id, label);
        }
        end
    }
}

/// A row's folder at the start of its subject's line (#fork, v0.12.25), from `at`: the icon of
/// the site its mail comes from (`site`, as the folder pane shows it, 0.12.36), else its tag
/// (`folder.tag`), else its icon in the origin's colour (`ink`); then its name, in at most two
/// fifths of `room`, and "›". Where the subject starts: `at.x` when there is no room for it.
#[allow(clippy::too_many_arguments)]
fn paint_folder_prefix(
    p: &egui::Painter,
    at: egui::Pos2,
    room: f32,
    name: &str,
    site: Option<&crate::sender_images::SiteIcon>,
    tag: Option<&str>,
    ink: Option<Color32>,
    t: &Tokens,
) -> f32 {
    const ICON: f32 = 12.0;
    const GAP: f32 = 4.0;
    if room < 60.0 {
        return at.x;
    }
    let mut x = at.x;
    match (site, tag) {
        (Some(site), _) => {
            let rect = Rect::from_min_size(pos2(x, at.y - ICON / 2.0), vec2(ICON, ICON));
            // On the row itself, as in the folder pane.
            site.paint(p, rect, t.text);
            x += ICON + GAP;
        }
        (None, Some(tag)) => x += paint_clipped(p, at, 3.0 * ICON, tag, regular(LIST_TEXT), t.text) + GAP,
        (None, None) => {
            icons::paint(p, Rect::from_min_size(pos2(x, at.y - ICON / 2.0), vec2(ICON, ICON)), "folder", ink.unwrap_or(t.text_dim), t.accent);
            x += ICON + GAP;
        }
    }
    if !name.is_empty() {
        x += paint_clipped(p, pos2(x, at.y), (room * 0.4).min(180.0), name, regular(LIST_TEXT), t.text_dim);
        x += GAP + p.text(pos2(x + GAP, at.y), Align2::LEFT_CENTER, "›", regular(LIST_TEXT), t.text_dim).width() + GAP;
    }
    x
}

/// The sender as the fork's rows write it, in the size of the subject's line.
pub(super) struct Sender<'a> {
    pub(super) name: &'a str,
    pub(super) color: Color32,
    pub(super) unread: bool,
    /// The colour of "[Draft]" before it, for a draft.
    pub(super) draft: Option<Color32>,
}

impl Sender<'_> {
    /// Paints it from `at` to `end` at most, on a line that starts at `left`: where it ends.
    pub(super) fn paint(&self, hit: &mut HitMap, ui: &Ui, row: &Row, at: Pos2, left: f32, end: f32) -> f32 {
        let p = ui.painter();
        let mut x = at.x;
        if let Some(ink) = self.draft {
            x += paint_clipped(p, at, (end - x).max(0.0), tl!("[Draft]"), regular(LIST_TEXT), ink) + 5.0;
        }
        let font = if self.unread { semibold(LIST_TEXT) } else { regular(LIST_TEXT) };
        x += paint_clipped(p, pos2(x, at.y), (end - x).max(0.0), self.name, font, self.color);
        hit.add("messageSender", row.id, Rect::from_min_max(pos2(left, at.y - 7.0), pos2(x, at.y + 7.0)));
        x
    }
}

/// Folder & subject rows: who it is from, under the pointer anywhere on the row's `text`.
pub(super) fn sender_tip(ui: &Ui, row: &Row, m: &Message, who: &str, text: Rect) {
    let tip =
        if m.from.email.is_empty() || m.from.name.trim().is_empty() { who.to_string() } else { format!("{} <{}>", m.from.name.trim(), m.from.email) };
    let _ = ui.interact(text, ui.scope_id().with(("msg_who", (row.id, row.copy))), Sense::hover()).on_hover_text(tip);
}

/// Folder & subject rows: the sender of mail in an Inbox leads the first line, from `at` to `end`
/// at most, after its site's icon, as a folder's comes before its name (v0.12.47). Where it ends.
pub(super) fn sender_on_top(app: &mut MailApp, ui: &Ui, row: &Row, m: &Message, sender: &Sender<'_>, at: Pos2, end: f32) -> f32 {
    let mut x = at.x;
    if let Some(site) = crate::sender_images::sender_icon(app, ui.ctx(), m) {
        let icon = Rect::from_min_size(pos2(x, at.y - 6.0), vec2(12.0, 12.0));
        site.paint(ui.painter(), icon, Tokens::get(ui.ctx()).text);
        app.hit.add("messageSenderIcon", row.id, icon);
        x += 16.0;
    }
    sender.paint(&mut app.hit, ui, row, pos2(x, at.y), at.x, end)
}

/// In a free-text search, what each word was found in, after the folder's name on the first line
/// of Folder & subject rows (`behavioral · body`), as many as there is room for up to `end`.
pub(super) fn match_pills(hit: &mut HitMap, ui: &Ui, row: &Row, labels: Vec<String>, at: Pos2, end: f32) {
    let (t, p) = (Tokens::get(ui.ctx()), ui.painter());
    let mut x = at.x;
    for label in labels {
        let galley = p.layout_no_wrap(label, regular(10.0), t.text_dim);
        let w = galley.size().x + 10.0;
        if x + w > end {
            break;
        }
        let pill = Rect::from_min_max(pos2(x, at.y - 7.0), pos2(x + w, at.y + 7.0));
        p.rect_filled(pill, 7.0, t.pressed);
        p.galley(pos2(x + 5.0, at.y - galley.size().y / 2.0), galley, t.text_dim);
        hit.add("messageMatch", row.id, pill);
        x += w + 4.0;
    }
}
