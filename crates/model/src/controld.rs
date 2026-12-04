// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! ControlD's view of a domain (fork, 2026-12-03 spec `docs/superpowers/specs/2026-12-03-controld-design.md`):
//! what its free resolvers block it for, and what its Dragonfly classifier says it is; and from
//! those, the small icon after a link and the label on a row of the mail list.
//!
//! Nothing here asks anybody anything: the host asks (only the registrable domain), and this reads
//! the answers.
//!
//! - The free resolvers (`p1`, `p2`, `p3`, `family`) answer a blocked domain with `0.0.0.0`. They
//!   are cumulative, so the first that blocks names the security category ([`ladder`]).
//! - Dragonfly answers `{"body":{"status":"complete","features":{"classification":{"categories":[…]}}}}`,
//!   or `in_progress` (ask again later), or `error` (a classification in it still counts), or
//!   refuses with 429 and a `resetAt` ([`parse_dragonfly`]).
//! - A row's label is its sender's, raised by a link only when that link is dangerous or adult:
//!   a Facebook button by the signature, or a newsletter's tracking redirector, never makes a
//!   shop's mail "Social" ([`row_label`]).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::provider;

/// What a free resolver of ControlD blocks a domain for: the first of `p1`, `p2`, `p3`, `family`
/// that blocks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Security {
    /// `p1`: malware and phishing.
    Malware,
    /// `p2`: ads and tracking (on top of `p1`).
    Ads,
    /// `p3`: social networks (on top of `p2`).
    Social,
    /// `family`: adult content (with malware and ads, but not social networks).
    Adult,
}

impl Security {
    /// The resolver that blocks for it, as its address ends: `p1`, `p2`, `p3`, `family`.
    pub fn resolver(self) -> &'static str {
        match self {
            Security::Malware => "p1",
            Security::Ads => "p2",
            Security::Social => "p3",
            Security::Adult => "family",
        }
    }

    /// How much it matters on a row.
    pub fn severity(self) -> Severity {
        match self {
            Security::Malware => Severity::Dangerous,
            Security::Adult => Severity::Sensitive,
            Security::Ads => Severity::Ads,
            Security::Social => Severity::Social,
        }
    }
}

/// The resolvers asked, in the order [`ladder`] takes their answers: `p1`, `p2`, `p3`, `family`.
pub const RESOLVERS: [Security; 4] = [Security::Malware, Security::Ads, Security::Social, Security::Adult];

/// The security category of a domain from whether `p1`, `p2`, `p3` and `family` block it.
///
/// `p1` ⊂ `p2` ⊂ `p3`, and `family` blocks malware, ads and adult content: so `p1` says malware,
/// `family` without `p2` says adult (anything else `family` blocks `p2` blocks too), `p2` says ads,
/// `p3` says social. Adult goes before ads and social, as it matters more.
pub fn ladder(blocked: [bool; 4]) -> Option<Security> {
    let [p1, p2, p3, family] = blocked;
    if p1 {
        Some(Security::Malware)
    } else if family && !p2 {
        Some(Security::Adult)
    } else if p2 {
        Some(Security::Ads)
    } else if p3 {
        Some(Security::Social)
    } else {
        None
    }
}

/// How much a classification matters on a row of the list, least first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// A Dragonfly category that is neither dangerous nor sensitive (`Shopping`, `News`).
    Neutral,
    Social,
    Ads,
    /// Adult, or a category Dragonfly marks sensitive.
    Sensitive,
    /// Malware, phishing, or a category Dragonfly marks dangerous.
    Dangerous,
}

/// One of Dragonfly's categories for a domain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Category {
    pub id: u32,
    pub name: String,
    /// 0 to 1.
    pub confidence: f64,
    /// `high`, `medium`, `low`, as Dragonfly says.
    pub confidence_label: String,
    pub dangerous: bool,
    pub sensitive: bool,
    /// Why, in a sentence.
    pub reasoning: String,
    /// The grouping it is in (`media`, `commerce`, `info`, `lifestyle`, `sensitive`, `social`,
    /// `tech`), which picks its icon; the host fills it in from `/category-groupings`.
    #[serde(default)]
    pub group: Option<String>,
}

impl Category {
    /// How much it matters on a row.
    pub fn severity(&self) -> Severity {
        if self.dangerous {
            Severity::Dangerous
        } else if self.sensitive {
            Severity::Sensitive
        } else {
            Severity::Neutral
        }
    }

    /// Whether Dragonfly is sure enough of it to say it on a row: `high` or `medium`.
    pub fn is_sure(&self) -> bool {
        self.confidence_label.eq_ignore_ascii_case("high") || self.confidence_label.eq_ignore_ascii_case("medium")
    }
}

/// What ControlD says of one domain.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    /// The security category its free resolvers block it for; none when none does, or none was
    /// reached.
    pub blocked: Option<Security>,
    /// Dragonfly's categories, as it lists them; empty while it is still classifying, or when it
    /// couldn't be asked.
    pub categories: Vec<Category>,
    /// Dragonfly is still classifying it: asked again in a few minutes.
    pub pending: bool,
}

/// The icon after a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Icon {
    /// Malware, phishing, or dangerous: a red shield.
    Danger,
    /// Adult or sensitive: an 18+ mark.
    Adult,
    /// Ads & Tracking: an eye.
    Ads,
    /// Social: people.
    Social,
    /// Otherwise, the icon of the Dragonfly grouping of its top category.
    Group(String),
}

/// A label, as a row shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    /// Dragonfly's name for it (in English, as Dragonfly says it); for a resolver's block with no
    /// Dragonfly category as bad, empty: the window names [`Label::security`] in its language.
    pub name: String,
    pub severity: Severity,
    /// The resolver's block it comes from, if it does.
    pub security: Option<Security>,
}

impl Verdict {
    /// Dragonfly's surest category of those it is sure enough of ([`Category::is_sure`]), the worst
    /// first: a dangerous one below a harmless top category still counts. Never "Unclassified".
    pub fn top(&self) -> Option<&Category> {
        let mut top: Option<&Category> = None;
        for c in self.categories.iter().filter(|c| c.id != 0 && c.is_sure()) {
            // Among equals, the one Dragonfly lists first.
            if top.is_none_or(|t| (c.severity(), c.confidence) > (t.severity(), t.confidence)) {
                top = Some(c);
            }
        }
        top
    }

    /// The label a domain earns on its own: the resolvers' block, named by Dragonfly's category when
    /// that is as bad (`Phishing` for what `p1` blocks); else Dragonfly's top category. None when
    /// nothing is known.
    pub fn label(&self) -> Option<Label> {
        let top = self.top();
        match self.blocked {
            Some(security) => {
                let severity = security.severity();
                let name = top.filter(|c| c.severity() == severity).map(|c| c.name.clone()).unwrap_or_default();
                Some(Label { name, severity, security: Some(security) })
            }
            None => top.map(|c| Label { name: c.name.clone(), severity: c.severity(), security: None }),
        }
    }

    /// The icon after a link to the domain: security categories first, else the grouping's; none
    /// while nothing is known.
    pub fn icon(&self) -> Option<Icon> {
        let label = self.label()?;
        Some(match (label.severity, label.security) {
            (Severity::Dangerous, _) => Icon::Danger,
            (Severity::Sensitive, _) => Icon::Adult,
            (_, Some(Security::Ads)) => Icon::Ads,
            (_, Some(Security::Social)) => Icon::Social,
            _ => Icon::Group(self.top().and_then(|c| c.group.clone()).unwrap_or_default()),
        })
    }
}

/// The label of a row: its sender's ([`Verdict::label`]), raised by a link only when the link is
/// dangerous or adult, and worse than the sender. Social networks and ads & tracking in links never
/// raise it (the buttons by a signature, a newsletter's tracking redirector), nor does a link's
/// harmless category.
pub fn row_label<'a>(sender: Option<&Verdict>, links: impl IntoIterator<Item = &'a Verdict>) -> Option<Label> {
    let mut label = sender.and_then(Verdict::label);
    for link in links {
        let Some(found) = link.label() else { continue };
        if found.severity >= Severity::Sensitive && label.as_ref().is_none_or(|l| found.severity > l.severity) {
            label = Some(found);
        }
    }
    label
}

/// What Dragonfly answered for a domain.
#[derive(Clone, Debug, PartialEq)]
pub enum Dragonfly {
    /// Classified.
    Complete(Vec<Category>),
    /// Still classifying: ask again in a few minutes.
    Pending,
    /// Too many questions: none until then (Unix seconds), or for a while when it didn't say.
    Limited(Option<i64>),
    /// Anything else: an error, or an answer that isn't what it should be.
    Failed,
}

/// Most categories taken of one answer.
const MAX_CATEGORIES: usize = 16;
/// Longest name and reasoning kept.
const MAX_NAME: usize = 80;
const MAX_REASONING: usize = 400;

/// What Dragonfly's answer to `GET /api/v1/domains/{domain}` says, from its status and body.
pub fn parse_dragonfly(status: u16, body: &[u8]) -> Dragonfly {
    let json = serde_json::from_slice::<Value>(body).ok();
    if status == 429 {
        return Dragonfly::Limited(json.as_ref().and_then(reset_at));
    }
    let Some(json) = json.filter(|_| status == 200) else { return Dragonfly::Failed };
    let Some(answer) = json.get("body") else { return Dragonfly::Failed };
    let list = answer.pointer("/features/classification/categories").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let categories: Vec<Category> = list.iter().take(MAX_CATEGORIES).filter_map(category).collect();
    match answer.get("status").and_then(Value::as_str) {
        Some("in_progress") => Dragonfly::Pending,
        Some("complete") => Dragonfly::Complete(categories),
        // "error" when one of its other checks (often the screenshot) failed: the classification
        // in the same answer still stands (aliexpress.com, amazon.de, 2026-12-04).
        Some("error") if !categories.is_empty() => Dragonfly::Complete(categories),
        _ => Dragonfly::Failed,
    }
}

/// One category of an answer; none for one without an id or a name.
fn category(c: &Value) -> Option<Category> {
    let text = |key: &str, most: usize| c.get(key).and_then(Value::as_str).map(|s| clean(s, most)).unwrap_or_default();
    let name = text("name", MAX_NAME);
    if name.is_empty() {
        return None;
    }
    Some(Category {
        id: id(c.get("id")?)?,
        name,
        confidence: c.get("confidence").and_then(Value::as_f64).filter(|f| f.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0),
        confidence_label: text("confidenceLabel", 16),
        dangerous: c.get("dangerous").and_then(Value::as_bool).unwrap_or(false),
        sensitive: c.get("sensitive").and_then(Value::as_bool).unwrap_or(false),
        reasoning: text("reasoning", MAX_REASONING),
        group: None,
    })
}

/// A category's id: a number, or a number written as text.
fn id(v: &Value) -> Option<u32> {
    v.as_u64().and_then(|n| u32::try_from(n).ok()).or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

/// One line of at most `most` characters, nothing that hides or turns text.
fn clean(text: &str, most: usize) -> String {
    mailcraft_names::incoming(text, most).unwrap_or_default()
}

/// When a 429 says asking may start again (`error.resetAt`, or `resetAt`): Unix seconds or
/// milliseconds, or an ISO 8601 time. None when it says nothing that reads as one.
fn reset_at(json: &Value) -> Option<i64> {
    let v = json.pointer("/error/resetAt").or_else(|| json.get("resetAt")).or_else(|| json.pointer("/body/resetAt"))?;
    let number = v
        .as_i64()
        .or_else(|| v.as_f64().filter(|f| f.is_finite()).map(|f| f as i64))
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()));
    if let Some(n) = number {
        // Milliseconds since 1970 are past 10^12 by now; seconds won't be for thousands of years.
        return Some(if n > 100_000_000_000 { n / 1000 } else { n }).filter(|&s| s > 0);
    }
    let text = v.as_str()?.trim();
    // `2026-12-03T17:23:10.059Z`: the fraction of a second isn't read.
    let text = match (text.find('.'), text.find('T')) {
        (Some(dot), Some(t)) if dot > t => {
            let end = text[dot + 1..].find(|c: char| !c.is_ascii_digit()).map_or(text.len(), |n| dot + 1 + n);
            format!("{}{}", &text[..dot], &text[end..])
        }
        _ => text.to_string(),
    };
    mailcraft_time::iso_to_timestamp(&text, 0)
}

/// Dragonfly's groupings (`GET /api/v1/category-groupings`): the grouping of each category id.
pub fn parse_groupings(body: &[u8]) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    let json = serde_json::from_slice::<Value>(body).unwrap_or_default();
    let list = json.pointer("/body/groupings").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    for grouping in list.iter().take(64) {
        let Some(group) = grouping.get("id").and_then(Value::as_str).map(|s| clean(s, 32)).filter(|s| !s.is_empty()) else { continue };
        for category in grouping.get("categoryIds").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default().iter().take(512) {
            if let Some(id) = id(category) {
                out.insert(id, group.clone());
            }
        }
    }
    out
}

/// How long a resolvers' answer is kept: a day.
pub const RESOLVERS_KEPT: i64 = 24 * 3600;
/// How long Dragonfly's classification is kept: 30 days.
pub const DRAGONFLY_KEPT: i64 = 30 * 24 * 3600;
/// How soon Dragonfly is asked again about a domain it is still classifying.
pub const PENDING_AGAIN: i64 = 5 * 60;
/// How long Dragonfly's "still classifying" is waited out before the domain counts as unclassified
/// (asked again when a failure would be).
pub const PENDING_GIVEN_UP: i64 = 3600;
/// How long a question that failed isn't asked again.
pub const FAILED_AGAIN: i64 = 30 * 60;
/// How long Dragonfly isn't asked anything after a 429 that doesn't say until when.
pub const LIMITED_FOR: i64 = 15 * 60;
/// Most domains kept on disk.
pub const MAX_KEPT: usize = 5_000;

/// What is kept of one domain between runs, with when each part was learnt (Unix seconds; 0 for
/// never).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Kept {
    pub blocked: Option<Security>,
    pub resolved_at: i64,
    pub resolvers_failed_at: i64,
    pub categories: Vec<Category>,
    pub classified_at: i64,
    /// Dragonfly first said, and last said, that it is still classifying.
    pub pending_since: i64,
    pub pending_at: i64,
    pub dragonfly_failed_at: i64,
    /// Last asked about by the window: the least used go first when there are too many.
    pub used_at: i64,
}

impl Kept {
    /// Whether the resolvers are to be asked (again).
    pub fn resolvers_due(&self, now: i64) -> bool {
        now - self.resolved_at >= RESOLVERS_KEPT && now - self.resolvers_failed_at >= FAILED_AGAIN
    }

    /// Whether Dragonfly is to be asked (again), unless it asked for a pause.
    pub fn dragonfly_due(&self, now: i64) -> bool {
        if now - self.dragonfly_failed_at < FAILED_AGAIN {
            return false;
        }
        if self.is_pending(now) {
            return now - self.pending_at >= PENDING_AGAIN;
        }
        // Gave up waiting for it: as a failure is.
        if self.pending_since > self.classified_at && now - self.pending_at < FAILED_AGAIN {
            return false;
        }
        now - self.classified_at >= DRAGONFLY_KEPT
    }

    /// Whether Dragonfly is still classifying it, and is waited for.
    fn is_pending(&self, now: i64) -> bool {
        self.pending_since > self.classified_at && now - self.pending_since < PENDING_GIVEN_UP
    }

    /// Take in what the resolvers said: whether `[p1, p2, p3, family]` block it, or none.
    pub fn resolved(&mut self, now: i64, blocked: Option<[bool; 4]>) {
        match blocked {
            Some(blocked) => {
                self.blocked = ladder(blocked);
                self.resolved_at = now;
            }
            None => self.resolvers_failed_at = now,
        }
    }

    /// Take in what Dragonfly said; with the grouping of each category. A 429 gives when Dragonfly
    /// may be asked again (anything at all), which is not this domain's to keep.
    pub fn classified(&mut self, now: i64, answer: Dragonfly, groups: &HashMap<u32, String>) -> Option<i64> {
        match answer {
            Dragonfly::Complete(mut categories) => {
                for c in &mut categories {
                    c.group = groups.get(&c.id).cloned();
                }
                self.categories = categories;
                self.classified_at = now;
                self.pending_since = 0;
            }
            Dragonfly::Pending => {
                if self.pending_since <= self.classified_at {
                    self.pending_since = now;
                }
                self.pending_at = now;
            }
            Dragonfly::Limited(until) => return Some(until.filter(|&t| t > now).unwrap_or(now + LIMITED_FOR).min(now + 24 * 3600)),
            Dragonfly::Failed => self.dragonfly_failed_at = now,
        }
        None
    }

    /// What is known of it now. Old answers still count until new ones come.
    pub fn verdict(&self, now: i64) -> Verdict {
        Verdict { blocked: self.blocked, categories: self.categories.clone(), pending: self.is_pending(now) }
    }
}

/// What is kept on disk: each domain's [`Kept`], by a hash of the domain, and Dragonfly's groupings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KeptFile {
    pub domains: HashMap<String, Kept>,
    pub groupings: HashMap<u32, String>,
    pub groupings_at: i64,
}

impl KeptFile {
    /// Let go of the least used domains while there are more than [`MAX_KEPT`].
    pub fn trim(&mut self) {
        if self.domains.len() <= MAX_KEPT {
            return;
        }
        let mut used: Vec<(i64, String)> = self.domains.iter().map(|(k, v)| (v.used_at, k.clone())).collect();
        used.sort();
        for (_, key) in used.into_iter().take(self.domains.len() - MAX_KEPT) {
            self.domains.remove(&key);
        }
    }
}

/// The registrable domains a link to `href` is asked about by: where it goes (a Safe Links or
/// URL Defense address read for the one it stands for, never followed), else its own host, so a
/// tracking redirector is classified as itself. None for no web address, or an IP address.
pub fn link_sites(href: &str) -> Vec<String> {
    let mut targets = crate::sender_warnings::link_targets(href);
    if targets.is_empty() {
        targets.extend(mailcraft_link::WebLink::parse(href.trim()));
    }
    let mut out: Vec<String> = Vec::new();
    for link in targets {
        let host = link.host().trim_end_matches('.');
        if provider::is_domain(host) && !host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            let site = provider::site(host).to_string();
            if !out.contains(&site) {
                out.push(site);
            }
        }
    }
    out
}
