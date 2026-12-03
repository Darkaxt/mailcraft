// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! fork: what ControlD says of a domain, for the icons after links and the labels on rows
//! (`mailcraft_ui_egui::controld`), once the owner turned that on in File › Options.
//!
//! The window hands over a registrable domain, never an address or a link; here its free
//! resolvers and its Dragonfly classifier are asked about it (`mailcraft_net::controld`), and the
//! answers are kept in the settings folder (`controld.json`, by the SHA-256 of the domain), so a
//! domain isn't asked about at every view or every start: the resolvers' answers for a day,
//! Dragonfly's for 30 days, "still classifying" asked again after a few minutes, a failure after
//! half an hour (`mailcraft_model::controld::Kept`). A 429 from Dragonfly stops every question to it
//! until the time it gives. Dragonfly may go away at any time: the resolvers' answers are shown
//! alone then, and nothing is said of it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use mailcraft_engine::store::Digest;
use mailcraft_model::controld::{DRAGONFLY_KEPT, FAILED_AGAIN, Kept, KeptFile, Verdict, parse_dragonfly, parse_groupings};
use mailcraft_model::provider;

/// The file the answers are kept in, in the settings folder.
pub const FILE: &str = "controld.json";
/// Largest file read back: anything bigger is no file of ours, and is started afresh.
const MAX_FILE: u64 = 16 * 1024 * 1024;

/// How ControlD is asked: by the network (`mailcraft_net::controld`), or by a test's stand-in.
pub struct Ask<'a> {
    /// Whether `[p1, p2, p3, family]` block a domain.
    pub resolvers: &'a dyn Fn(&str) -> Result<[bool; 4], String>,
    /// Dragonfly's status and body for a domain.
    pub dragonfly: &'a dyn Fn(&str) -> Result<(u16, Vec<u8>), String>,
    /// Dragonfly's status and body for its category groupings.
    pub groupings: &'a dyn Fn() -> Result<(u16, Vec<u8>), String>,
}

/// The answers kept, for every look-up of the run.
pub struct Store {
    /// None: kept in memory only (a run that keeps nothing).
    path: Option<PathBuf>,
    /// Read from the file at the first look-up.
    file: Mutex<Option<KeptFile>>,
    /// Dragonfly isn't asked anything before this (Unix seconds): a 429.
    limited_until: AtomicI64,
    /// The groupings couldn't be had at this time: not asked again for a while.
    groupings_failed_at: AtomicI64,
}

/// The store of this run: in the settings folder when it keeps anything there (`keep`).
pub fn store(keep: bool) -> Arc<Store> {
    static STORE: OnceLock<Arc<Store>> = OnceLock::new();
    STORE.get_or_init(|| Arc::new(Store::at(keep.then(mailcraft_control_key::settings_dir).flatten().map(|dir| dir.join(FILE))))).clone()
}

/// What ControlD says of `domain`, asked over the network when what is kept is out of date. On a
/// background thread: it waits for the network.
pub fn look_up(store: &Store, domain: &str, wanted: &Weak<()>) -> Result<Verdict, String> {
    use mailcraft_net::controld;
    let ask = Ask {
        resolvers: &|d| controld::resolvers(d).map_err(|e| e.to_string()),
        dragonfly: &|d| controld::dragonfly(d).map_err(|e| e.to_string()),
        groupings: &|| controld::groupings().map_err(|e| e.to_string()),
    };
    store.look_up(domain, wanted, mailcraft_time::now(), &ask)
}

impl Store {
    pub fn at(path: Option<PathBuf>) -> Store {
        Store { path, file: Mutex::new(None), limited_until: AtomicI64::new(0), groupings_failed_at: AtomicI64::new(i64::MIN / 2) }
    }

    /// `f` on what is kept, read from the file first when it hasn't been.
    fn with_file<T>(&self, f: impl FnOnce(&mut KeptFile) -> T) -> T {
        let mut guard = self.file.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let file = guard.get_or_insert_with(|| self.read());
        f(file)
    }

    fn read(&self) -> KeptFile {
        let Some(path) = &self.path else { return KeptFile::default() };
        if std::fs::metadata(path).map(|m| m.len() > MAX_FILE).unwrap_or(true) {
            return KeptFile::default();
        }
        std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    /// Write what is kept to the file: whole, beside it first, then in its place.
    fn write(&self, file: &KeptFile) {
        let Some(path) = &self.path else { return };
        let Ok(json) = serde_json::to_vec(file) else { return };
        let beside = path.with_extension("json.part");
        let written = std::fs::write(&beside, json).and_then(|()| std::fs::rename(&beside, path));
        if let Err(e) = written {
            log::warn!("ControlD's answers couldn't be kept: {e}");
            let _ = std::fs::remove_file(&beside);
        }
    }

    /// What ControlD says of `domain` at `now`, asking `ask` about what is out of date, for as
    /// long as the window still wants it.
    pub fn look_up(&self, domain: &str, wanted: &Weak<()>, now: i64, ask: &Ask<'_>) -> Result<Verdict, String> {
        let turned_off = || Err("ControlD classification was turned off".to_string());
        if wanted.strong_count() == 0 {
            return turned_off();
        }
        let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
        if !provider::is_domain(&domain) || provider::site(&domain) != domain {
            return Err("only a registrable domain is asked about".to_string());
        }
        let key = Digest::of(domain.as_bytes()).hex();
        let mut kept: Kept = self.with_file(|f| f.domains.get(&key).cloned().unwrap_or_default());
        kept.used_at = now;
        let mut changed = false;
        if kept.resolvers_due(now) {
            if wanted.strong_count() == 0 {
                return turned_off();
            }
            let blocked = (ask.resolvers)(&domain).inspect_err(|e| log::debug!("ControlD's resolvers couldn't be asked: {e}")).ok();
            kept.resolved(now, blocked);
            changed = true;
        }
        if kept.dragonfly_due(now) && self.limited_until.load(Ordering::Relaxed) <= now {
            if wanted.strong_count() == 0 {
                return turned_off();
            }
            let groups = self.groupings(now, ask);
            let answer = match (ask.dragonfly)(&domain) {
                Ok((status, body)) => parse_dragonfly(status, &body),
                Err(e) => {
                    log::debug!("Dragonfly couldn't be asked: {e}");
                    mailcraft_model::controld::Dragonfly::Failed
                }
            };
            if let Some(until) = kept.classified(now, answer, &groups) {
                self.limited_until.fetch_max(until, Ordering::Relaxed);
            }
            changed = true;
        }
        let verdict = kept.verdict(now);
        self.with_file(|f| {
            f.domains.insert(key, kept);
            if changed {
                f.trim();
                self.write(f);
            }
        });
        Ok(verdict)
    }

    /// Dragonfly's groupings, asked for again every 30 days; none while they can't be had.
    fn groupings(&self, now: i64, ask: &Ask<'_>) -> std::collections::HashMap<u32, String> {
        let (kept, at) = self.with_file(|f| (f.groupings.clone(), f.groupings_at));
        if now - at < DRAGONFLY_KEPT || now - self.groupings_failed_at.load(Ordering::Relaxed) < FAILED_AGAIN {
            return kept;
        }
        let fresh = match (ask.groupings)() {
            Ok((200, body)) => parse_groupings(&body),
            Ok((429, body)) => {
                if let mailcraft_model::controld::Dragonfly::Limited(until) = parse_dragonfly(429, &body) {
                    let until = until.filter(|&t| t > now).unwrap_or(now + mailcraft_model::controld::LIMITED_FOR);
                    self.limited_until.fetch_max(until, Ordering::Relaxed);
                }
                Default::default()
            }
            _ => Default::default(),
        };
        if fresh.is_empty() {
            self.groupings_failed_at.store(now, Ordering::Relaxed);
            return kept;
        }
        self.with_file(|f| {
            f.groupings = fresh.clone();
            f.groupings_at = now;
        });
        fresh
    }
}

#[cfg(test)]
#[path = "controld_tests.rs"]
mod tests;
