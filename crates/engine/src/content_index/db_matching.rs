// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stage 2 of a search: the stored text of what the index names is checked with the search's
//! own matcher.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use mailcraft_model::Id;
use rusqlite::params;

use super::super::matcher::{BestHit, Hit, Matcher, field_of};
use super::{Database, Result, error};

/// Whether the index surely has a word of `raw` starting with `piece`. Its tokenizer and
/// `char::is_alphanumeric` differ on accents and marks outside ASCII, so only a plain piece after
/// a plain separator counts; anything else is left to the whole answer.
fn starts_a_word(raw: &str, piece: &str) -> bool {
    piece.is_ascii()
        && raw
            .split(|ch: char| ch.is_ascii() && !ch.is_ascii_alphanumeric())
            .any(|word| word.get(..piece.len()).is_some_and(|start| start.eq_ignore_ascii_case(piece)))
}

impl Database {
    /// The best hit of `matcher` in the parts `fields` names of one document, in a text that has a
    /// word starting with each of `pieces`: such a hit is in the whole answer too, which finds a
    /// piece inside a word only as far as [`super::super::matcher::EXPANSION_CAP`] goes.
    pub fn matching_in(&self, document: Id, matcher: &Matcher, pieces: &[String], fields: u8) -> Result<Option<BestHit>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT u.raw,u.starts_word,u.ends_word,l.fields FROM links l JOIN units u ON u.part_key=l.part_key
                 WHERE l.document=?1 AND (l.fields & ?2)<>0 AND l.available=1",
            )
            .map_err(error)?;
        let mut rows = statement.query(params![document.to_string(), i64::from(fields)]).map_err(error)?;
        let mut best: Option<BestHit> = None;
        while let Some(row) = rows.next().map_err(error)? {
            let raw = row.get_ref(0).map_err(error)?.as_str().map_err(error)?;
            let Some(hit) = matcher.best(raw, row.get(1).map_err(error)?, row.get(2).map_err(error)?) else { continue };
            if !pieces.iter().all(|piece| starts_a_word(raw, piece)) {
                continue;
            }
            let link_fields: u8 = row.get(3).map_err(error)?;
            let hit = BestHit { score: hit.score, matched: hit.matched, extra: hit.extra, field: field_of(link_fields & fields) };
            if best.as_ref().is_none_or(|known| hit.better_than(known)) {
                best = Some(hit);
            }
        }
        Ok(best)
    }

    /// Stage 2: verify each candidate unit's stored text with `matcher` and
    /// keep each document's best hit in the parts `fields` names. Candidates
    /// come from the FTS5 `expression` (stage 1), or without one from a
    /// bounded, cancellable scan of every unit that reports its progress. A unit also needs a word
    /// starting with each of `pieces`, those a first look leaves out of the expression.
    pub fn matching(
        &self,
        matcher: &Matcher,
        (expression, pieces): (Option<&str>, &[String]),
        fields: u8,
        stopped: &dyn Fn() -> bool,
        progress: &AtomicU64,
        found: &mut dyn FnMut(Id, &BestHit),
    ) -> Result<HashMap<Id, BestHit>> {
        let sql = if expression.is_some() {
            "SELECT u.id,u.raw,u.starts_word,u.ends_word,l.document,l.fields FROM content_fts
             JOIN units u ON u.id=content_fts.rowid JOIN links l ON l.part_key=u.part_key
             WHERE content_fts MATCH ?1 AND (l.fields & ?2)<>0 AND l.available=1"
        } else {
            "SELECT u.id,u.raw,u.starts_word,u.ends_word,l.document,l.fields FROM units u
             JOIN links l ON l.part_key=u.part_key WHERE ?1 IS NULL AND (l.fields & ?2)<>0 AND l.available=1"
        };
        let mut statement = self.connection.prepare(sql).map_err(error)?;
        let mut rows = statement.query(params![expression, i64::from(fields)]).map_err(error)?;
        let mut best: HashMap<Id, BestHit> = HashMap::new();
        // One unit linked from several documents (a shared attachment) is
        // verified once.
        let mut verified: HashMap<i64, Option<Hit>> = HashMap::new();
        while let Some(row) = rows.next().map_err(error)? {
            if stopped() {
                return Err("search cancelled".into());
            }
            let unit: i64 = row.get(0).map_err(error)?;
            let hit = match verified.get(&unit) {
                Some(hit) => hit.clone(),
                None => {
                    progress.fetch_add(1, Ordering::Relaxed);
                    let raw: String = row.get(1).map_err(error)?;
                    let hit = matcher
                        .best(&raw, row.get(2).map_err(error)?, row.get(3).map_err(error)?)
                        .filter(|_| pieces.iter().all(|piece| starts_a_word(&raw, piece)));
                    verified.insert(unit, hit.clone());
                    hit
                }
            };
            let Some(hit) = hit else { continue };
            let id: Id = row.get::<_, String>(4).map_err(error)?.parse().map_err(error)?;
            let link_fields: u8 = row.get(5).map_err(error)?;
            let candidate = BestHit { score: hit.score, matched: hit.matched, extra: hit.extra, field: field_of(link_fields & fields) };
            // (Each message the first time it is found, for a search that shows hits as they come.)
            let new = !best.contains_key(&id);
            match best.get(&id) {
                Some(known) if !candidate.better_than(known) => {}
                _ => {
                    if new {
                        found(id, &candidate);
                    }
                    best.insert(id, candidate);
                }
            }
        }
        Ok(best)
    }
}
