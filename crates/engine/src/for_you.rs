// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! fork: For you (docs/superpowers/specs/2026-11-26-for-you-design.md). A section at the top of
//! the list of All mail and of an Inbox (the unified one, or one account's) with the unread mail
//! worth reading first, in tiers: from a new sender, from people the owner replies to, from
//! senders whose links he opens, from senders he reads. All mail's also always lists the unread
//! mail of the folders he switched on. An Inbox's ranks only the mail in that Inbox: it holds the
//! mail no rule filed, and mail filed into other folders is raised in All mail (owner, 2026-11-30).
//!
//! Worked out from the mailbox as it is whenever the list is built: nothing is stored but the
//! settings ([`ForYouPrefs`]) and the time a link of a message was opened here
//! ([`mailcraft_model::Message::link_opened`]). It never changes a message: reading one takes it
//! out of the section the next time the list is built.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::{Arc, PoisonError};

use mailcraft_model::sender_warnings::{self, Facts, FactsBuilder};
use mailcraft_model::{FolderKind, Id, Mailbox, Message};
use mailcraft_time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::list::{Row, when};
use crate::{Filter, Module, Scope, Session, SortBy};

const DAY: Timestamp = 86_400;

/// The heading of the section, as the list's other headings are (in English; the window shows
/// it through `tl!`).
pub const HEADING: &str = "For you";
/// Which of its message's rows a row of the section is ([`Row::copy`]): the section is a list of
/// its own above the list (v0.12.45), and its messages are listed there too, as copy 0.
pub const COPY: u16 = u16::MAX;
/// Which of its message's rows a message listed in the section under its open conversation is.
pub const UNDER_COPY: u16 = u16::MAX - 1;

/// Why a message is in the section. In the order the section lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tier {
    /// In a folder whose "Always in All mail's For you" is on (All mail's section alone).
    Folder,
    /// From a sender first seen within [`ForYouPrefs::new_sender_days`].
    NewSender,
    /// From a sender the owner answered at least once among the last [`ForYouPrefs::replied_last`].
    Replied,
    /// From a sender in more than half of whose mail of [`ForYouPrefs::links_days`] a link was opened.
    Links,
    /// From a sender more than half of whose mail of [`ForYouPrefs::read_days`] is read.
    Read,
}

impl Tier {
    /// What the row's tip says of why it is here (English; the window shows it through `tl!`).
    pub fn reason(self) -> &'static str {
        match self {
            Tier::Folder => "Its folder is always in For you",
            Tier::NewSender => "A new sender",
            Tier::Replied => "Someone you reply to",
            Tier::Links => "A sender whose links you open",
            Tier::Read => "A sender you read",
        }
    }
}

/// For you's settings (File › Options, the section's gear; `forYou.settings`): this computer's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ForYouPrefs {
    /// The section in All mail.
    pub all_mail: bool,
    /// The section in an Inbox (the unified one and each account's).
    pub inbox: bool,
    /// Only mail of the last this many days is in the tiers (v0.12.47): a sender who qualifies
    /// brings back none of their old unread mail. Switched-on folders keep their own age limit.
    pub max_days: u16,
    pub new_sender: bool,
    /// A sender is new for this many days after their first message here.
    pub new_sender_days: u16,
    pub replied: bool,
    /// Of how many of a sender's latest messages one answered keeps them in "People you reply to".
    pub replied_last: u16,
    pub links: bool,
    pub links_days: u16,
    pub read: bool,
    pub read_days: u16,
    /// The most rows of the tiers the section shows until Show all (those of switched-on folders
    /// are never held back). 0 is none.
    pub cap: u16,
    /// The names services give the owner as the one who did something (a GitHub notification of
    /// his own push is from "Darkaxt"): mail with one of them as its sender's name is his own
    /// doing and never in the section. Empty: the words of his own addresses ([`Own::of`]).
    /// (The fork: the lists are always written, so that an empty one, sent as the page's
    /// settings, clears it; audit #11.)
    pub own_names: Vec<String>,
    /// The folders with a setting of their own.
    pub folders: Vec<ForYouFolder>,
    /// (The fork: senders never in the section, owner 2026-12-16, "exclude AliExpress": an
    /// address, or a domain, which takes its subdomains too. Lowercase.)
    pub left_out: Vec<String>,
}

impl Default for ForYouPrefs {
    fn default() -> Self {
        // Off until turned on (`forYou.settings`), so that upstream's lists stay as they are.
        ForYouPrefs {
            all_mail: false,
            inbox: false,
            max_days: 30,
            new_sender: true,
            new_sender_days: 30,
            replied: true,
            replied_last: 10,
            links: true,
            links_days: 61,
            read: true,
            read_days: 61,
            cap: 15,
            own_names: Vec::new(),
            folders: Vec::new(),
            left_out: Vec::new(),
        }
    }
}

impl ForYouPrefs {
    /// The most days a window may be, the most messages "People you reply to" looks back over,
    /// the largest cap, and the longest age limit (a year).
    pub const MAX_DAYS: u16 = 3_650;
    pub const MAX_LAST: u16 = 1_000;
    pub const MAX_CAP: u16 = 500;
    pub const MAX_AGE_MINUTES: u32 = 525_600;
    /// (The fork.) The most senders left out.
    pub const MAX_LEFT_OUT: usize = 500;

    /// (The fork.) Whether `m`'s sender is left out ([`ForYouPrefs::left_out`]): its address, or
    /// its domain or one above it; a SimpleLogin alias's original sender too.
    pub fn leaves_out(&self, m: &Message) -> bool {
        if self.left_out.is_empty() {
            return false;
        }
        let original = m.simple_login().and_then(|identity| identity.original_from).map(|a| a.email);
        [Some(m.from.email.clone()), original].into_iter().flatten().any(|email| {
            let email = email.trim().trim_end_matches('.').to_lowercase();
            let domain = email.rsplit_once('@').map_or("", |(_, d)| d);
            self.left_out.iter().any(|x| {
                *x == email || (!domain.is_empty() && (domain == x || domain.strip_suffix(x.as_str()).is_some_and(|above| above.ends_with('.'))))
            })
        })
    }

    /// The setting of folder `id`, when it has one.
    pub fn folder(&self, id: Id) -> Option<&ForYouFolder> {
        self.folders.iter().find(|f| f.folder == id)
    }

    /// Every number within its bounds and the folders once each, as a settings file may say anything.
    pub fn tidy(&mut self) {
        for days in [&mut self.max_days, &mut self.new_sender_days, &mut self.links_days, &mut self.read_days] {
            *days = (*days).clamp(1, Self::MAX_DAYS);
        }
        self.replied_last = self.replied_last.clamp(1, Self::MAX_LAST);
        self.cap = self.cap.min(Self::MAX_CAP);
        self.own_names = self.own_names.iter().map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).take(50).collect();
        self.own_names.dedup();
        let mut seen = HashSet::new();
        self.left_out = self
            .left_out
            .iter()
            .map(|a| a.trim().trim_start_matches('@').trim_end_matches('.').to_lowercase())
            .filter(|a| !a.is_empty() && seen.insert(a.clone()))
            .take(Self::MAX_LEFT_OUT)
            .collect();
        let mut seen = HashSet::new();
        self.folders.retain(|f| seen.insert(f.folder) && (f.always || f.max_age_minutes.is_some()));
        for f in &mut self.folders {
            f.max_age_minutes = f.max_age_minutes.map(|m| m.clamp(1, Self::MAX_AGE_MINUTES));
        }
    }
}

/// A folder's own For you setting.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ForYouFolder {
    pub folder: Id,
    /// "Always in All mail's For you": its unread mail is always there.
    pub always: bool,
    /// Its mail leaves the section once older than this (an OTP's 30 minutes). `None`: when read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_age_minutes: Option<u32>,
}

/// What one sender's mail says, as [`SenderStats::of`] counts it.
#[derive(Clone, Debug, Default)]
struct Stat {
    /// When their first message here arrived.
    first: Timestamp,
    /// Their latest messages' arrival and whether each was answered, at most `replied_last`.
    latest: Vec<(Timestamp, bool)>,
    links_total: u32,
    links_opened: u32,
    read_total: u32,
    read_read: u32,
}

/// Each sender's mail, by address in lower case, over every account and folder but drafts.
#[derive(Clone, Debug, Default)]
pub struct SenderStats {
    by: HashMap<String, Stat>,
}

/// The key a sender's mail is counted under: the address in lower case.
fn sender_key(m: &Message) -> Option<String> {
    let email = m.from.email.trim();
    (!email.is_empty()).then(|| email.to_lowercase())
}

impl SenderStats {
    /// Counted over `messages` as of `now`, with the windows of `p`.
    pub fn of<'a>(messages: impl IntoIterator<Item = &'a Message>, now: Timestamp, p: &ForYouPrefs) -> SenderStats {
        let last = usize::from(p.replied_last.max(1));
        let links_from = now.saturating_sub(Timestamp::from(p.links_days) * DAY);
        let read_from = now.saturating_sub(Timestamp::from(p.read_days) * DAY);
        let mut by: HashMap<String, Stat> = HashMap::new();
        for m in messages {
            if m.draft {
                continue;
            }
            let Some(key) = sender_key(m) else { continue };
            let at = when(m);
            let st = by.entry(key).or_insert_with(|| Stat { first: at, ..Stat::default() });
            st.first = st.first.min(at);
            if st.latest.len() < last {
                st.latest.push((at, m.answered));
            } else if let Some(oldest) = st.latest.iter_mut().min_by_key(|(t, _)| *t)
                && oldest.0 < at
            {
                *oldest = (at, m.answered);
            }
            if at >= links_from {
                st.links_total += 1;
                st.links_opened += u32::from(m.link_opened.is_some());
            }
            if at >= read_from {
                st.read_total += 1;
                st.read_read += u32::from(m.read);
            }
        }
        SenderStats { by }
    }

    fn get(&self, m: &Message) -> Option<&Stat> {
        self.by.get(&sender_key(m)?)
    }
}

/// The owner's own addresses and names, for telling mail of his own doing.
#[derive(Clone, Debug, Default)]
pub struct Own {
    /// His accounts' addresses and sender addresses, in lower case.
    pub addresses: HashSet<String>,
    /// The names services give him, in lower case ([`ForYouPrefs::own_names`]).
    pub names: Vec<String>,
}

impl Own {
    pub fn of(mb: &Mailbox, p: &ForYouPrefs) -> Own {
        let addresses: HashSet<String> = mb
            .account_rows()
            .into_iter()
            .map(|row| row.account())
            .flat_map(|a| std::iter::once(a.email.as_str()).chain(a.sender_addresses().map(|x| x.email.as_str())))
            .map(|e| e.trim().to_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        let names = if p.own_names.is_empty() { names_of(&addresses) } else { p.own_names.iter().map(|n| n.trim().to_lowercase()).collect() };
        Own { addresses, names }
    }
}

/// The words of the local parts of `addresses` (`darkaxt.remaxku@…` gives darkaxt and remaxku):
/// those of four letters or more, once each.
fn names_of(addresses: &HashSet<String>) -> Vec<String> {
    let mut out: Vec<String> = addresses
        .iter()
        .filter_map(|a| a.split('@').next())
        .flat_map(|local| local.split(['.', '_', '-', '+']))
        .filter(|w| w.chars().count() >= 4)
        .map(str::to_string)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Whether `m` is mailing-list or machine mail: it has `List-Unsubscribe`, `Auto-Submitted`
/// other than `no`, `Precedence` bulk, list or junk, a no-reply address or a `[bot]` name.
pub fn is_bulk(m: &Message) -> bool {
    let auto = m.header("Auto-Submitted").is_some_and(|v| !v.trim().eq_ignore_ascii_case("no"));
    let precedence = m.header("Precedence").is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "bulk" | "list" | "junk"));
    let local = m.from.email.split('@').next().unwrap_or_default().to_ascii_lowercase();
    let no_reply = ["noreply", "no-reply", "no_reply", "donotreply", "do-not-reply", "do_not_reply"].iter().any(|p| local.starts_with(p));
    let bot = m.from.name.trim().to_ascii_lowercase().ends_with("[bot]");
    m.header("List-Unsubscribe").is_some() || auto || precedence || no_reply || bot
}

/// Whether `m` is of the owner's own doing: from one of his addresses, or with one of his names
/// as its sender's name.
pub fn self_triggered(m: &Message, own: &Own) -> bool {
    let email = m.from.email.trim().to_lowercase();
    let name = m.from.name.trim().to_lowercase();
    own.addresses.contains(&email) || (!name.is_empty() && own.names.contains(&name))
}

/// The highest tier of the tiers of `p` the unread message `m` is in, by its sender's mail
/// (`stats`) as of `now`; `None` for a message that is read, a draft, of the owner's own doing,
/// older than [`ForYouPrefs::max_days`], or in none. (Sender warnings and folders are the section's to judge: [`section`].)
pub fn tier(m: &Message, stats: &SenderStats, p: &ForYouPrefs, own: &Own, now: Timestamp) -> Option<Tier> {
    if m.read || m.draft || self_triggered(m, own) || when(m) < now.saturating_sub(Timestamp::from(p.max_days) * DAY) {
        return None;
    }
    let st = stats.get(m)?;
    let new_from = now.saturating_sub(Timestamp::from(p.new_sender_days) * DAY);
    if p.new_sender && !is_bulk(m) && st.first >= new_from {
        return Some(Tier::NewSender);
    }
    if p.replied && st.latest.iter().any(|(_, answered)| *answered) {
        return Some(Tier::Replied);
    }
    if p.links && st.links_opened.saturating_mul(2) > st.links_total {
        return Some(Tier::Links);
    }
    if p.read && st.read_read.saturating_mul(2) > st.read_total {
        return Some(Tier::Read);
    }
    None
}

/// How strongly the sender of `m` qualifies for tier `t`, in thousandths: the share of their
/// latest messages answered, of their mail with a link opened, of their mail read. Within a tier
/// the section lists the strongest first, the newest first among equals; a new sender's and a
/// switched-on folder's mail go by date alone (0).
pub fn strength(t: Tier, m: &Message, stats: &SenderStats) -> u16 {
    let Some(st) = stats.get(m) else { return 0 };
    let share = |part: u64, whole: u64| (part.min(whole) * 1000).checked_div(whole).map_or(0, |v| u16::try_from(v).unwrap_or(1000));
    match t {
        Tier::Folder | Tier::NewSender => 0,
        Tier::Replied => share(st.latest.iter().filter(|(_, answered)| *answered).count() as u64, st.latest.len() as u64),
        Tier::Links => share(u64::from(st.links_opened), u64::from(st.links_total)),
        Tier::Read => share(u64::from(st.read_read), u64::from(st.read_total)),
    }
}

/// What of For you the message list is kept under ([`Session::rows`]): its settings, the day (mail
/// leaves the tiers by age, [`ForYouPrefs::max_days`]), and while a folder's mail leaves All
/// mail's section by age, the minute.
pub(crate) fn list_key(s: &Session) -> String {
    let mut key = serde_json::to_string(&s.prefs.for_you).unwrap_or_default();
    key.push_str(&format!("#{}", s.now().div_euclid(DAY)));
    if s.prefs.for_you.folders.iter().any(|f| f.max_age_minutes.is_some()) && applies(s) == Some(Where::AllMail) {
        key.push_str(&format!("@{}", s.now().div_euclid(60)));
    }
    key
}

/// Which list has the section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    AllMail,
    /// The accounts whose Inbox is in view.
    Inbox,
}

/// Whether the list in view has the section: All mail or an Inbox, by date, with no search and
/// every message or only the unread ones shown, and the section on for it.
pub fn applies(s: &Session) -> Option<Where> {
    let p = &s.prefs.for_you;
    let v = &s.view;
    let plain = v.module == Module::Mail
        && v.sort == SortBy::Date
        && matches!(v.filter, Filter::All | Filter::Unread)
        && mailcraft_model::search::Query::parse(&v.search).is_empty()
        && v.search_folder.is_none()
        && v.filing.is_none()
        && v.gmail.is_none();
    if !plain {
        return None;
    }
    if v.scope == Scope::Inboxes {
        return match (v.kind, v.all_mail) {
            (None, true) => p.all_mail.then_some(Where::AllMail),
            (None, false) => p.inbox.then_some(Where::Inbox),
            _ => None,
        };
    }
    let inbox = match v.unified {
        Some(kind) => kind == FolderKind::Inbox,
        None => v.scope == Scope::Folder && s.mailbox.folder(v.folder).is_some_and(|f| f.kind == FolderKind::Inbox),
    };
    (inbox && p.inbox).then_some(Where::Inbox)
}

/// Whether mail in folder `id` was filed there: a folder mail arrives in or is filed to that
/// is not an Inbox, nor the Archive or under it, nor the local archive's.
pub fn filed_folder(s: &Session, id: Id) -> bool {
    let Some(f) = s.mailbox.folder(id) else { return false };
    if f.kind == FolderKind::Inbox || f.twin_of.is_some() || !crate::cmd::filing::receiving_folder(s, id) {
        return false;
    }
    let mut next = Some(id);
    for _ in 0..s.mailbox.folders.len() {
        let Some(folder) = next.and_then(|id| s.mailbox.folder(id)) else { break };
        if folder.kind == FolderKind::Archive {
            return false;
        }
        next = folder.parent;
    }
    true
}

/// Whether `m` is past its folder's age limit.
/// The folders whose unread mail is always in All mail's For you: those switched on, and (fork,
/// owner 2026-12-15: the mail filed into his Favorites didn't show) the Favorites, as the folder
/// pane lists them.
fn always_folders(s: &Session) -> HashSet<Id> {
    let mut always: HashSet<Id> = crate::cmd::folder::favorites(s).into_iter().collect();
    always.extend(s.prefs.for_you.folders.iter().filter(|f| f.always).map(|f| f.folder));
    always
}

fn too_old(p: &ForYouPrefs, m: &Message, now: Timestamp) -> bool {
    p.folder(m.folder).and_then(|f| f.max_age_minutes).is_some_and(|minutes| when(m) < now.saturating_sub(Timestamp::from(minutes) * 60))
}

/// (The fork.) The domain a sender's address is of, as "leave out everyone at" offers it: the
/// organisation's, not a mail subdomain's ("notice.aliexpress.com" is "aliexpress.com"; a
/// country's "co.uk" keeps one more label).
pub fn sender_domain(email: &str) -> Option<String> {
    let domain = email.trim().rsplit_once('@')?.1.trim_end_matches('.').to_lowercase();
    if !domain.contains('.') || domain.split('.').any(str::is_empty) {
        return None;
    }
    // (audit #14: the site the folder icons use, so a help desk's customer, shop.zendesk.com,
    // is its own.)
    Some(mailcraft_model::provider::site(&domain).to_string())
}

/// What the sender statistics were counted for: the mailbox as it is, the hour (the windows
/// move with the clock) and the windows.
type StatsKey = (u64, u64, u64, usize, Timestamp, String);

/// The kept statistics ([`Session::for_you_stats`]).
pub(crate) type StatsCache = std::sync::Mutex<Option<(StatsKey, Arc<SenderStats>)>>;

impl Session {
    /// The sender statistics of the mailbox as it is, counted once for it (they are the same for
    /// every list built until it changes).
    pub fn for_you_stats(&self) -> Arc<SenderStats> {
        let p = &self.prefs.for_you;
        let now = self.now();
        let windows = format!("{}|{}|{}|{}", p.new_sender_days, p.replied_last, p.links_days, p.read_days);
        let key: StatsKey = (self.openings(), self.restored(), self.rev(), self.mailbox.messages.len(), now / 3_600, windows);
        let mut cache = self.for_you_stats.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, stats)) = cache.as_ref()
            && *at == key
        {
            return stats.clone();
        }
        let stats = Arc::new(SenderStats::of(self.mailbox.messages.values().map(|m| m.as_ref()), now, p));
        *cache = Some((key, stats.clone()));
        stats
    }

    /// Settles what the section measures sender warnings against before the list is built
    /// ([`Session::rows`]): only when the list in view has the section.
    pub(crate) fn for_you_ready(&mut self) {
        if applies(self).is_some() {
            let _ = self.known_facts();
        }
    }

    /// Notes that a link of message `id` was opened from where it is read (the time, never the
    /// link). Not a step to undo, and nothing goes to a server.
    pub fn note_link_opened(&mut self, id: Id) {
        let now = self.now();
        let Ok(m) = self.mailbox.message_mut(id) else { return };
        m.link_opened = Some(now);
        self.dirty = true;
        self.rev += 1;
    }

    /// Forgets every link opened (`forYou.clearLinks`); how many messages had one.
    pub fn clear_link_history(&mut self) -> usize {
        let ids: Vec<Id> = self.mailbox.messages.values().filter(|m| m.link_opened.is_some()).map(|m| m.id).collect();
        for id in &ids {
            if let Ok(m) = self.mailbox.message_mut(*id) {
                m.link_opened = None;
            }
        }
        if !ids.is_empty() {
            self.dirty = true;
            self.rev += 1;
        }
        ids.len()
    }
}

/// One row the section may list: the tiers of its messages that qualify, best first, with the
/// row's arrival.
struct Candidate {
    at: Timestamp,
    row: Row,
    /// (tier, message), best first; the first not warned is the row's.
    tiers: Vec<(Tier, Id)>,
    next: usize,
}

/// Puts the rows of the section at the top of `out` (the list's rows, sorted by date, without
/// headings yet), the first wearing [`HEADING`], each as row [`COPY`] of its message: the window
/// shows them as a list of their own above the list, which still lists every message (v0.12.45).
/// By tier, then [`strength`], then newest first. How many there are; nothing when the list in
/// view has no section.
pub(crate) fn section(s: &Session, out: &mut Vec<Row>) -> usize {
    let Some(place) = applies(s) else { return 0 };
    let p = &s.prefs.for_you;
    let mb = &s.mailbox;
    let now = s.now();
    let stats = s.for_you_stats();
    let own = Own::of(mb, p);
    // fork: a message read leaves the section at once, selected or not (owner, 2026-12-15); it
    // stays selected and in the list below.
    let always = if place == Where::AllMail { always_folders(s) } else { HashSet::new() };
    let folder_tier = |m: &Message| (always.contains(&m.folder) && filed_folder(s, m.folder) && !m.read).then_some(Tier::Folder);
    let tier_of = |m: &Message| -> Option<Tier> {
        if m.pinned || too_old(p, m, now) || p.leaves_out(m) {
            return None;
        }
        folder_tier(m).or_else(|| tier(m, &stats, p, &own, now))
    };
    // fork: a conversation he has read on from (its newest message opened from For you, owner,
    // 2026-12-08) no longer brings it back for an older unread message of it.
    let tiers_of = |members: &[Id]| -> Vec<(Tier, Id)> {
        let seen = members.iter().filter_map(|id| mb.message(*id)).filter(|m| m.read).map(when).max();
        let mut t: Vec<(Tier, Id)> = members
            .iter()
            .filter_map(|id| mb.message(*id))
            .filter(|m| seen.is_none_or(|seen| when(m) >= seen))
            .filter_map(|m| tier_of(m).map(|t| (t, m.id)))
            .collect();
        t.sort();
        t
    };
    let mut candidates: Vec<Candidate> = Vec::new();
    for row in out.iter() {
        // What is listed under an open conversation or run is its row's: an open one stays in the
        // section, its messages under it there too (fork, owner, 2026-12-08: opening it there took
        // it out).
        if row.under.is_some() || mb.message(row.id).is_none_or(|m| m.pinned) {
            continue;
        }
        let tiers = tiers_of(&row.members);
        if !tiers.is_empty() {
            let at = mb.message(row.id).map(when).unwrap_or_default();
            candidates.push(Candidate { at, row: row.clone(), tiers, next: 0 });
        }
    }
    if candidates.is_empty() {
        return 0;
    }
    // Sender warnings are looked at only for the rows that would be shown: a message that has
    // them is never in the section, and its row goes by its next message that qualifies.
    let facts = s.last_facts().unwrap_or_else(|| accounts_facts(mb));
    let warned = |id: Id| mb.message(id).is_none_or(|m| warned(s, m, &facts));
    let strong = |t: Tier, id: Id| mb.message(id).map_or(0, |m| strength(t, m, &stats));
    let mut heap: BinaryHeap<(Reverse<Tier>, u16, Timestamp, Reverse<usize>)> =
        candidates.iter().enumerate().filter_map(|(i, c)| c.tiers.first().map(|(t, id)| (Reverse(*t), strong(*t, *id), c.at, Reverse(i)))).collect();
    let cap = if s.view.for_you_all || p.cap == 0 { usize::MAX } else { usize::from(p.cap) };
    let mut chosen: Vec<(usize, Tier)> = Vec::new();
    let mut capped = 0usize;
    let mut more = false;
    while let Some((Reverse(t), _, at, Reverse(i))) = heap.pop() {
        let Some(c) = candidates.get_mut(i) else { continue };
        let Some(&(_, id)) = c.tiers.get(c.next) else { continue };
        if warned(id) {
            c.next += 1;
            if let Some((next, id)) = c.tiers.get(c.next) {
                heap.push((Reverse(*next), strong(*next, *id), at, Reverse(i)));
            }
            continue;
        }
        if t != Tier::Folder {
            if capped >= cap {
                more = true;
                break;
            }
            capped += 1;
        }
        chosen.push((i, t));
    }
    if chosen.is_empty() {
        return 0;
    }
    let mut rows: Vec<Row> = Vec::new();
    for (i, t) in &chosen {
        let Some(c) = candidates.get(*i) else { continue };
        rows.push(Row { for_you: Some(*t), group: None, copy: COPY, ..c.row.clone() });
        if c.row.open {
            rows.extend(out.iter().filter(|r| r.under == Some(c.row.id)).map(|r| Row {
                for_you: Some(*t),
                group: None,
                copy: UNDER_COPY,
                ..r.clone()
            }));
        }
    }
    if let Some(first) = rows.first_mut() {
        first.group = Some(HEADING.into());
        first.for_you_more = more;
    }
    let n = rows.len();
    rows.append(out);
    *out = rows;
    n
}

/// Whether `m` would be in For you were it listed (a desktop alert asks, for mail just come):
/// in a tier, or unread in a folder that is always in it; never pinned, past its folder's age
/// limit or with a sender warning.
pub fn alerts_for(s: &Session, m: &Message) -> bool {
    let p = &s.prefs.for_you;
    let now = s.now();
    if m.pinned || too_old(p, m, now) || p.leaves_out(m) {
        return false;
    }
    let folder = !m.read && always_folders(s).contains(&m.folder) && filed_folder(s, m.folder);
    if !folder && tier(m, &s.for_you_stats(), p, &Own::of(&s.mailbox, p), now).is_none() {
        return false;
    }
    let facts = s.last_facts().unwrap_or_else(|| accounts_facts(&s.mailbox));
    !warned(s, m, &facts)
}

/// What the accounts alone say for the sender warnings, until the window has worked out the rest.
/// (An online archive has its account's address and name, so it adds nothing.)
fn accounts_facts(mb: &Mailbox) -> Arc<Facts> {
    Arc::new(FactsBuilder::default().accounts(mb.account_rows().into_iter().map(|row| row.account())).build())
}

/// Whether the sender warnings of `m` (its header alone) would show a banner.
fn warned(s: &Session, m: &Message, facts: &Facts) -> bool {
    let account = s.mailbox.account(m.account);
    let kind = s.mailbox.folder(m.folder).map(|f| f.kind);
    let w = sender_warnings::check(m, account, kind, facts, None::<std::iter::Empty<(&str, &str)>>);
    sender_warnings::banner_level(&w).is_some()
}
