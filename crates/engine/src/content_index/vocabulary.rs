// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! (The fork.) The indexed words that contain a piece of a search term, read from the index's
//! vocabulary by several read-only connections at once, each a range of words. A large mailbox
//! has millions of distinct words: one after another they took 10 to 20 seconds to read, and
//! keeping them all in memory cost hundreds of megabytes. Only the words found are kept.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use mailcraft_model::search::text::fold_words;

use super::db::Database;
use super::matcher::EXPANSION_CAP;
use crate::store::IndexPlace;

/// Where each range of words begins; it ends where the next one begins. About equal parts of a
/// real mailbox, whose words are to a large part numbers and identifiers.
const STARTS: [&str; 22] = ["", "1", "2", "25", "3", "5", "8", "a", "b", "c", "d", "e", "g", "i", "k", "m", "o", "q", "s", "u", "w", "y"];
/// The most connections a search reads with at once, its own and the one for the coverage too.
const READERS: usize = 8;

/// The words that contain one piece: all of them, or the most frequent when there are too many.
#[derive(Clone, Default, Debug)]
pub struct Expansion {
    pub tokens: Vec<String>,
    pub too_broad: bool,
}

/// The words found so far for one piece, with the number of units that hold each.
#[derive(Default)]
struct Found {
    tokens: Vec<(String, u32)>,
    too_broad: bool,
}

impl Found {
    fn add(&mut self, token: &str, units: u32) {
        self.tokens.push((token.to_owned(), units));
        if self.tokens.len() >= EXPANSION_CAP * 4 {
            self.trim();
        }
    }

    /// Keep the most frequent [`EXPANSION_CAP`] words. (A word is in one range only, so what a
    /// range drops can't be among the most frequent of all.)
    fn trim(&mut self) {
        if self.tokens.len() > EXPANSION_CAP {
            self.too_broad = true;
            self.tokens.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            self.tokens.truncate(EXPANSION_CAP);
        }
    }
}

/// Read ranges into `found` (one entry per piece) with `database`, until none is left.
fn read(database: &Database, next: &AtomicUsize, pieces: &[String], found: &mut [Found], cancelled: &AtomicBool) -> Result<(), String> {
    loop {
        let at = next.fetch_add(1, Ordering::Relaxed);
        let Some(from) = STARTS.get(at) else { return Ok(()) };
        database.words(from, STARTS.get(at + 1).copied(), cancelled, &mut |token, units| {
            // (The tokenizer drops the accents of Latin letters only: a token in another
            // script, `καλημέρα`, is folded as the pieces are before it is compared.)
            let folded = (!token.is_ascii()).then(|| fold_words(token));
            let folded = folded.as_deref().unwrap_or(token);
            for (piece, found) in pieces.iter().zip(found.iter_mut()) {
                if folded.contains(piece.as_str()) {
                    found.add(token, units);
                }
            }
        })?;
    }
}

fn nothing_found(pieces: &[String]) -> Vec<Found> {
    pieces.iter().map(|_| Found::default()).collect()
}

fn expansions(pieces: &[String], found: Vec<Found>) -> HashMap<String, Expansion> {
    pieces
        .iter()
        .zip(found)
        .map(|(piece, mut found)| {
            found.trim();
            let tokens = found.tokens.into_iter().map(|(token, _)| token).collect();
            (piece.clone(), Expansion { tokens, too_broad: found.too_broad })
        })
        .collect()
}

/// The indexed words that contain each of `pieces` (folded), read by connections of their own.
/// Only for an index that is read side by side ([`Database::reads_side_by_side`]).
pub fn expand(place: &IndexPlace, pieces: &[String], cancelled: &Arc<AtomicBool>) -> Result<HashMap<String, Expansion>, String> {
    if pieces.is_empty() {
        return Ok(HashMap::new());
    }
    let next = AtomicUsize::new(0);
    // Half the processors at most, the search's own connection and the one for the coverage
    // among them.
    let readers = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).min(READERS).saturating_sub(2).max(1));
    let part = || -> Result<Vec<Found>, String> {
        let mut database = Database::reader(place)?;
        database.cancellation(cancelled.clone())?;
        let mut found = nothing_found(pieces);
        read(&database, &next, pieces, &mut found, cancelled)?;
        Ok(found)
    };
    let parts = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..readers).map(|_| scope.spawn(part)).collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap_or_else(|_| Err("reading the index's words stopped unexpectedly".into())))
            .collect::<Vec<_>>()
    });
    let mut all = nothing_found(pieces);
    for part in parts {
        for (all, found) in all.iter_mut().zip(part?) {
            all.too_broad |= found.too_broad;
            all.tokens.extend(found.tokens);
        }
    }
    Ok(expansions(pieces, all))
}

/// The same, read by `database` itself.
pub fn expand_on(database: &Database, pieces: &[String], cancelled: &AtomicBool) -> Result<HashMap<String, Expansion>, String> {
    if pieces.is_empty() {
        return Ok(HashMap::new());
    }
    let mut found = nothing_found(pieces);
    read(database, &AtomicUsize::new(0), pieces, &mut found, cancelled)?;
    Ok(expansions(pieces, found))
}
