// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Read-only snapshot queries run away from the UI and native ingestion writer.
//! Cancellation is an actual request signal, never a search-time deadline.

use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc,
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mailcraft_model::{Id, search::Query};
use serde_json::Value;

use super::db::{Database, MatchFrame};
use super::matcher::{EXPANSION_CAP, Matcher, group, pieces};
use super::vocabulary::{self, Expansion};
use crate::SearchOptions;
use crate::store::IndexPlace;

/// How often a running search sends the hits it has found since ([`Event::Partial`]).
const PARTIAL_EVERY: Duration = Duration::from_millis(250);

pub struct Answer {
    pub query: Query,
    pub options: SearchOptions,
    pub generation: u64,
    /// Terms answered approximately (too broad), for the status line.
    pub notes: Vec<String>,
    pub frames: HashMap<Id, MatchFrame>,
    pub coverage: Value,
}

pub enum Request {
    Search { query: Query, options: SearchOptions, generation: u64, cancelled: Arc<AtomicBool> },
    Coverage { generation: u64, cancelled: Arc<AtomicBool> },
    Detail { token: u64, request: DetailRequest, generation: u64, cancelled: Arc<AtomicBool> },
}

#[derive(Clone, PartialEq, Eq)]
pub enum DetailRequest {
    Sources { document: Id, query: Query, options: SearchOptions, offset: usize, limit: usize },
    Gaps { account: Option<Id>, offset: usize, limit: usize },
    Coverage { document: Id, attachment: Option<usize>, field: Option<String>, section: String, offset: usize, limit: usize },
}

impl DetailRequest {
    pub fn same_scope(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Sources { document: a, .. }, Self::Sources { document: b, .. }) => a == b,
            (Self::Gaps { account: a, .. }, Self::Gaps { account: b, .. }) => a == b,
            (Self::Coverage { document: a, attachment: aa, field: af, .. }, Self::Coverage { document: b, attachment: ba, field: bf, .. }) => {
                a == b && aa == ba && af == bf
            }
            _ => false,
        }
    }
}

pub enum Event {
    Answer(Box<Answer>),
    /// Hits found so far by a search still running: messages that match every term (no other
    /// frame), sent as they are found, never a no-match. The [`Event::Answer`] follows.
    Partial(Box<Answer>),
    Coverage {
        generation: u64,
        coverage: Value,
    },
    Failed(String),
    Cancelled,
    Detail {
        token: u64,
        generation: u64,
        result: Result<Value, String>,
    },
}

pub struct Reader {
    sender: Option<mpsc::SyncSender<Request>>,
    events: mpsc::Receiver<Event>,
    worker: Option<JoinHandle<()>>,
    pub active: bool,
    cancellation: Option<Arc<AtomicBool>>,
    completed: Option<Event>,
    /// Units verified by the running search, and how many a scan may read.
    pub progress: Arc<(AtomicU64, AtomicU64)>,
}

/// The words that contain each piece searched for, of one index generation.
#[derive(Default)]
struct Known {
    generation: u64,
    expansions: HashMap<String, Expansion>,
}

/// One free-text term of the search, of the parts it looks in.
struct Term {
    index: usize,
    bit: u64,
    fields: u8,
    negated: bool,
    matcher: Matcher,
    /// Its folded word pieces; none for a regular expression without literal text, which is
    /// answered by a bounded scan.
    pieces: Vec<String>,
}

/// Sends the hits of a running search as they are found: the first at once, the rest at most
/// every [`PARTIAL_EVERY`], and what is left at the end of a pass.
struct Stream<'a> {
    query: &'a Query,
    options: &'a SearchOptions,
    generation: u64,
    events: &'a mpsc::Sender<Event>,
    held: HashMap<Id, MatchFrame>,
    /// The hits checked in the message itself: the index's words may leave one out of the whole
    /// answer when a term is in too many of them, and what was shown stays.
    checked: HashMap<Id, MatchFrame>,
    sent: Option<Instant>,
}

impl Stream<'_> {
    fn push(&mut self, id: Id, frame: MatchFrame) {
        self.held.insert(id, frame);
        if self.sent.is_none_or(|at| at.elapsed() >= PARTIAL_EVERY) {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if self.held.is_empty() {
            return;
        }
        self.sent = Some(Instant::now());
        let partial = Answer {
            query: self.query.clone(),
            options: self.options.clone(),
            generation: self.generation,
            notes: Vec::new(),
            frames: std::mem::take(&mut self.held),
            coverage: Value::Null,
        };
        let _ = self.events.send(Event::Partial(Box::new(partial)));
    }
}

/// The shortest piece looked up by itself before the words that contain it are known: a single
/// letter starts too many words for its first hit to come any sooner.
const QUICK_PIECE: usize = 2;
/// How long the first hits are read for when nothing else is read meanwhile.
const QUICK_ALONE: Duration = Duration::from_secs(1);

/// The free-text terms of `query`.
fn terms(query: &Query, options: &SearchOptions) -> Result<Vec<Term>, String> {
    let mut terms = Vec::new();
    for index in 0..query.len() {
        let Some(term) = query.text_of(index) else { continue };
        let fields = term.fields & options.fields();
        if fields == 0 {
            continue;
        }
        let bit = 1u64.checked_shl(u32::try_from(index).map_err(|why| why.to_string())?).ok_or("query exceeds its term-bit allowance")?;
        terms.push(Term {
            index,
            bit,
            fields,
            negated: query.term_negated(index),
            matcher: Matcher::new(&term.source, term.case_sensitive, options)?,
            pieces: pieces(&term.source, options.regex),
        });
    }
    Ok(terms)
}

/// Stage 1 for one term: the FTS5 candidate expression (its pieces ANDed), or `None` for a
/// bounded scan. The `Err(())`: some piece is in no word, so the term matches nothing.
fn expression(term: &Term, expansions: &HashMap<String, Expansion>) -> Result<Option<String>, ()> {
    let mut groups = Vec::new();
    for piece in &term.pieces {
        let found = expansions.get(piece).ok_or(())?;
        groups.push(group(piece, &found.tokens, found.too_broad).ok_or(())?);
    }
    Ok((!groups.is_empty()).then(|| groups.join(" AND ")))
}

/// The same with only the words that start with each piece, which needs no list of words. `None`:
/// every piece is too short.
fn quick_expression(term: &Term) -> Option<String> {
    let groups: Vec<_> =
        term.pieces.iter().filter(|piece| piece.chars().count() >= QUICK_PIECE).filter_map(|piece| group(piece, &[], true)).collect();
    (!groups.is_empty()).then(|| groups.join(" AND "))
}

/// Read every term's hits into `frames`. The hits of the last term go to `stream` as they are
/// found, when every term before it is known for each message: with no `-` word, a message that
/// has every term so far and this one matches whatever comes after. The terms of `rest` are looked
/// for only in a message that has all of `terms`, before it is sent.
fn pass(
    database: &Database,
    terms: &[&Term],
    rest: &[&Term],
    candidates: &dyn Fn(&Term) -> Result<Option<String>, ()>,
    frames: &mut HashMap<Id, MatchFrame>,
    stream: &mut Stream<'_>,
    stopped: &dyn Fn() -> bool,
    progress: &AtomicU64,
) -> Result<(), String> {
    let streaming = terms.iter().all(|term| !term.negated);
    let mut required = 0u64;
    for (at, term) in terms.iter().enumerate() {
        if stopped() {
            return Err("search cancelled".into());
        }
        if let Ok(candidates) = candidates(term) {
            let last = streaming && at + 1 == terms.len();
            let hits = database.matching(&term.matcher, candidates.as_deref(), term.fields, stopped, progress, &mut |id, hit| {
                let Some(frame) = frames.get(&id).filter(|frame| last && frame.hits & required == required) else { return };
                let mut frame = frame.clone();
                frame.hits |= term.bit;
                frame.terms.push((term.index, hit.clone()));
                for term in rest {
                    let Ok(Some(hit)) = database.matching_in(id, &term.matcher, term.fields) else { return };
                    frame.hits |= term.bit;
                    frame.terms.push((term.index, hit));
                }
                if !rest.is_empty() {
                    stream.checked.insert(id, frame.clone());
                }
                stream.push(id, frame);
            });
            stream.flush();
            for (id, hit) in hits? {
                if let Some(frame) = frames.get_mut(&id) {
                    frame.hits |= term.bit;
                    frame.terms.push((term.index, hit));
                }
            }
        }
        if !term.negated {
            required |= term.bit;
        }
    }
    Ok(())
}

/// Answer one search. The words that contain its pieces are looked up in millions of words, which
/// takes seconds on a large mailbox: meanwhile the words that start with them are read, which are
/// at hand, and their hits are sent.
fn answer(
    place: &IndexPlace,
    database: &Database,
    (query, options): (Query, SearchOptions),
    generation: u64,
    known: &mut Known,
    cancelled: &Arc<AtomicBool>,
    progress: &(AtomicU64, AtomicU64),
    events: &mpsc::Sender<Event>,
) -> Result<Answer, String> {
    if let Some(why) = query.error() {
        return Err(why.into());
    }
    progress.0.store(0, Ordering::Relaxed);
    progress.1.store(0, Ordering::Relaxed);
    if known.generation != generation || known.expansions.len() > 64 {
        *known = Known { generation, expansions: HashMap::new() };
    }
    let terms = terms(&query, &options)?;
    let mut wanted: Vec<String> = Vec::new();
    for piece in terms.iter().flat_map(|term| &term.pieces) {
        if !known.expansions.contains_key(piece) && !wanted.contains(piece) {
            wanted.push(piece.clone());
        }
    }
    // (Each term is checked whole: a piece too short to look up only leaves more to check, and a
    // term with nothing to look up is checked in the messages that have the others.)
    let (looked_up, rest): (Vec<&Term>, Vec<&Term>) = terms.iter().partition(|term| quick_expression(term).is_some());
    let quick = !wanted.is_empty() && !looked_up.is_empty() && terms.iter().all(|term| !term.negated);
    let mut stream = Stream { query: &query, options: &options, generation, events, held: HashMap::new(), checked: HashMap::new(), sent: None };
    let mut frames = database.frames()?;
    let mut first_hits = |over: &dyn Fn() -> bool| {
        if !quick {
            return;
        }
        let stopped = || cancelled.load(Ordering::Acquire) || over();
        if let Err(why) = pass(database, &looked_up, &rest, &|term| Ok(quick_expression(term)), &mut frames, &mut stream, &stopped, &progress.0)
            && !stopped()
        {
            log::debug!("content search: the first hits couldn't be read: {why}");
        }
        for frame in frames.values_mut() {
            frame.hits = 0;
            frame.terms.clear();
        }
    };
    let (expansions, coverage) = if database.reads_side_by_side() {
        std::thread::scope(|scope| {
            let words = scope.spawn(|| vocabulary::expand(place, &wanted, cancelled));
            let coverage = scope.spawn(|| -> Result<Value, String> {
                let mut database = Database::reader(place)?;
                database.cancellation(cancelled.clone())?;
                database.coverage()
            });
            // (It ends when the words are known: the whole search then finds the same hits again.)
            first_hits(&|| words.is_finished());
            let panicked = "a part of the content search stopped unexpectedly";
            (words.join().unwrap_or_else(|_| Err(panicked.into())), coverage.join().unwrap_or_else(|_| Err(panicked.into())))
        })
    } else {
        let started = Instant::now();
        first_hits(&|| started.elapsed() >= QUICK_ALONE);
        (vocabulary::expand_on(database, &wanted, cancelled), database.coverage())
    };
    known.expansions.extend(expansions?);
    let mut notes = Vec::new();
    for term in &terms {
        for piece in term.pieces.iter().filter(|piece| known.expansions.get(*piece).is_some_and(|found| found.too_broad)) {
            let note = format!("\"{piece}\" is very common: matched through its {EXPANSION_CAP} most frequent words and words starting with it");
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
        if term.pieces.is_empty() {
            progress.1.fetch_add(database.unit_count()?, Ordering::Relaxed);
        }
    }
    let stopped = || cancelled.load(Ordering::Acquire);
    pass(
        database,
        &terms.iter().collect::<Vec<_>>(),
        &[],
        &|term| expression(term, &known.expansions),
        &mut frames,
        &mut stream,
        &stopped,
        &progress.0,
    )?;
    for (id, found) in std::mem::take(&mut stream.checked) {
        let Some(frame) = frames.get_mut(&id) else { continue };
        for (index, hit) in found.terms {
            if !frame.terms.iter().any(|(known, _)| *known == index) {
                frame.terms.push((index, hit));
            }
        }
        frame.hits |= found.hits;
    }
    Ok(Answer { query, options, generation, notes, frames, coverage: coverage? })
}

impl Reader {
    pub fn new(place: IndexPlace) -> Result<Self, String> {
        let (sender, requests) = mpsc::sync_channel::<Request>(1);
        let (events, received) = mpsc::channel();
        let progress = Arc::new((AtomicU64::new(0), AtomicU64::new(0)));
        let shared = progress.clone();
        let worker = std::thread::Builder::new()
            .name("mailcraft-content-search".into())
            .spawn(move || {
                let progress = shared;
                let mut known = Known::default();
                while let Ok(request) = requests.recv() {
                    if let Request::Detail { token, request, generation, cancelled } = request {
                        let result = (|| -> Result<Value, String> {
                            let mut database = Database::reader(&place)?;
                            database.cancellation(cancelled.clone())?;
                            database.begin_read()?;
                            let result = match request {
                                DetailRequest::Sources { document, query, options, offset, limit } => {
                                    database.sources(document, &query, &options, offset, limit, &cancelled)
                                }
                                DetailRequest::Gaps { account, offset, limit } => database.gaps(account, offset, limit),
                                DetailRequest::Coverage { document, attachment, field, section, offset, limit } => {
                                    database.coverage_details(document, attachment, field.as_deref(), &section, offset, limit)
                                }
                            };
                            database.end_read()?;
                            result
                        })();
                        if events.send(Event::Detail { token, generation, result }).is_err() {
                            return;
                        }
                        continue;
                    }
                    let (generation, cancelled, query) = match request {
                        Request::Search { query, options, generation, cancelled } => (generation, cancelled, Some((query, options))),
                        Request::Coverage { generation, cancelled } => (generation, cancelled, None),
                        Request::Detail { .. } => continue,
                    };
                    let result = (|| -> Result<Event, String> {
                        let mut database = Database::reader(&place)?;
                        database.cancellation(cancelled.clone())?;
                        database.begin_read()?;
                        let result = if let Some((query, options)) = query {
                            Event::Answer(Box::new(answer(
                                &place,
                                &database,
                                (query, options),
                                generation,
                                &mut known,
                                &cancelled,
                                &progress,
                                &events,
                            )?))
                        } else {
                            Event::Coverage { generation, coverage: database.coverage()? }
                        };
                        database.end_read()?;
                        Ok(result)
                    })();
                    let event = match result {
                        Ok(event) => event,
                        Err(_) if cancelled.load(Ordering::Acquire) => Event::Cancelled,
                        Err(why) => Event::Failed(why),
                    };
                    if events.send(event).is_err() {
                        return;
                    }
                }
            })
            .map_err(|why| why.to_string())?;
        Ok(Self { sender: Some(sender), events: received, worker: Some(worker), active: false, cancellation: None, completed: None, progress })
    }

    pub fn request(&mut self, query: Option<(Query, SearchOptions)>, generation: u64) -> Result<(), String> {
        if self.active {
            return Err("the original content query is still running".into());
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let request = match query {
            Some((query, options)) => Request::Search { query, options, generation, cancelled: cancelled.clone() },
            None => Request::Coverage { generation, cancelled: cancelled.clone() },
        };
        self.sender.as_ref().ok_or("the content reader is closed")?.send(request).map_err(|why| why.to_string())?;
        self.cancellation = Some(cancelled);
        self.active = true;
        Ok(())
    }

    #[cfg(test)]
    pub fn cancelled(&self) -> bool {
        self.cancellation.as_ref().is_some_and(|cancelled| cancelled.load(Ordering::Acquire))
    }

    pub fn cancel(&self) {
        if let Some(cancelled) = &self.cancellation {
            cancelled.store(true, Ordering::Release)
        }
    }

    pub fn detail(&mut self, token: u64, request: DetailRequest, generation: u64) -> Result<(), String> {
        if self.active {
            return Err("the original read-only content query is still running".into());
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        self.sender
            .as_ref()
            .ok_or("the content reader is closed")?
            .send(Request::Detail { token, request, generation, cancelled: cancelled.clone() })
            .map_err(|why| why.to_string())?;
        self.cancellation = Some(cancelled);
        self.active = true;
        Ok(())
    }

    pub fn poll(&mut self) -> Option<Event> {
        if let Some(event) = self.completed.take() {
            self.active = false;
            self.cancellation = None;
            return Some(event);
        }
        match self.events.try_recv() {
            // Hits so far: the search is still running.
            Ok(Event::Partial(partial)) => Some(Event::Partial(partial)),
            Ok(event) => {
                self.active = false;
                self.cancellation = None;
                Some(event)
            }
            Err(mpsc::TryRecvError::Disconnected) if self.active => {
                self.active = false;
                Some(Event::Failed("the original content-reader worker exited without its result".into()))
            }
            _ => None,
        }
    }

    /// Block only on the original worker's completion event. The next poll
    /// consumes that same event through the normal controller transition.
    pub fn wait(&mut self) {
        if self.active && self.completed.is_none() {
            // (Hits so far are passed over: the whole answer follows them.)
            self.completed = Some(loop {
                match self.events.recv() {
                    Ok(Event::Partial(_)) => {}
                    Ok(event) => break event,
                    Err(_) => break Event::Failed("the original content-reader worker exited without its result".into()),
                }
            });
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.cancel();
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
