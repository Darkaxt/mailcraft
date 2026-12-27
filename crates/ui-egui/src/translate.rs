// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! fork: Translate (0.12.50). A message in a language the owner doesn't read is offered in
//! another, translated on this computer.
//!
//! - Its language is told from its text here ([`whatlang`]), once a message, and kept only
//!   when the guess is sure.
//! - The globe in the reader's corner bar ([`crate::reading::controls`]) is there when the
//!   language is neither the one translated into nor one the owner reads (File › Options ›
//!   Translation: English and Spanish to begin with), and the host has packs that take one to
//!   the other.
//! - Clicked, the host ([`Host`]) downloads what is missing of the packs (from Mozilla, checked
//!   against pinned digests) and translates the message's HTML, or its text, by a program of
//!   its own. Nothing of the mail leaves the computer.
//! - What it gives back is shown in place of the body, through the same reader, so nothing in
//!   it runs: a copy of the message with its body changed, nothing else. Replies, forwards and
//!   the mailbox keep the original. "Show original" goes back to it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{Color32, Ui};
use mailcraft_model::update::Progress;
use mailcraft_model::{Id, Message};
use serde_json::{Value, json};

use crate::MailApp;
use crate::theme::Tokens;

/// One translation asked of the host.
#[derive(Clone, Debug)]
pub struct Request {
    /// The language of the text, and the one it is translated into (Mozilla's codes: `ru`,
    /// `zh-Hans`).
    pub from: String,
    pub to: String,
    pub text: String,
    /// `text` is the message's HTML.
    pub html: bool,
    /// The mailbox's file: the packs are kept next to it.
    pub mailbox: Option<PathBuf>,
    /// Working offline: only what is downloaded already is used.
    pub offline: bool,
}

/// A translation under way: how far the download of what it needs has got, and its answer.
pub struct Job {
    pub progress: Arc<Progress>,
    pub answer: Receiver<Result<String, String>>,
}

/// The host's translation (the desktop on Windows).
pub struct Host {
    /// The languages there are packs for into English, and out of it.
    pub into_english: Vec<String>,
    pub from_english: Vec<String>,
    pub start: Box<dyn Fn(Request) -> Job>,
    /// How many packs are kept and how many bytes they take, for the mailbox given.
    pub kept: Box<dyn Fn(Option<PathBuf>) -> (usize, u64)>,
    /// The packs and the program let go of.
    pub remove: Box<dyn Fn(Option<PathBuf>) -> Result<(), String>>,
}

impl Host {
    /// Whether `from` can be translated into `to`, straight or through English.
    pub fn can(&self, from: &str, to: &str) -> bool {
        let into = from == "en" || self.into_english.iter().any(|c| c == from);
        let out = to == "en" || self.from_english.iter().any(|c| c == to);
        from != to && into && out
    }
}

/// The most text handed to the host (its own cap is the same).
const MAX_TEXT: usize = 2 * 1024 * 1024;
/// How much of a message's text its language is told from.
const SAMPLE: usize = 4 * 1024;
/// How sure the guess at a language must be for the globe to be offered.
const MIN_CONFIDENCE: f64 = 0.5;
/// Most messages whose language is kept in memory.
const MAX_KNOWN: usize = 2_000;

enum State {
    Working { job: Job, from: String, to: String, html: bool },
    Done { text: String, html: bool, copy: Option<Arc<Message>>, from: String, to: String, showing: bool },
    Failed { why: String, from: String, to: String },
}

/// A message's translation, of the body it had when it was asked for.
struct Entry {
    mark: u64,
    /// The copy of the message last found to have that body.
    seen: usize,
    state: State,
}

/// What is known of the messages' languages and their translations, for as long as the window runs.
#[derive(Default)]
pub struct Translations {
    languages: HashMap<Id, Option<&'static str>>,
    states: HashMap<Id, Entry>,
    kept: Option<(f64, (usize, u64))>,
}

/// The languages a pack may be had for, Mozilla's code with its English name.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("af", tl_later!("Afrikaans")),
    ("ar", tl_later!("Arabic")),
    ("az", tl_later!("Azerbaijani")),
    ("be", tl_later!("Belarusian")),
    ("bg", tl_later!("Bulgarian")),
    ("bn", tl_later!("Bengali")),
    ("bs", tl_later!("Bosnian")),
    ("ca", tl_later!("Catalan")),
    ("cs", tl_later!("Czech")),
    ("da", tl_later!("Danish")),
    ("de", tl_later!("German")),
    ("el", tl_later!("Greek")),
    ("en", tl_later!("English")),
    ("es", tl_later!("Spanish")),
    ("et", tl_later!("Estonian")),
    ("eu", tl_later!("Basque")),
    ("fa", tl_later!("Persian")),
    ("fi", tl_later!("Finnish")),
    ("fr", tl_later!("French")),
    ("gl", tl_later!("Galician")),
    ("gu", tl_later!("Gujarati")),
    ("he", tl_later!("Hebrew")),
    ("hi", tl_later!("Hindi")),
    ("hr", tl_later!("Croatian")),
    ("hu", tl_later!("Hungarian")),
    ("id", tl_later!("Indonesian")),
    ("is", tl_later!("Icelandic")),
    ("it", tl_later!("Italian")),
    ("ja", tl_later!("Japanese")),
    ("kn", tl_later!("Kannada")),
    ("ko", tl_later!("Korean")),
    ("lt", tl_later!("Lithuanian")),
    ("lv", tl_later!("Latvian")),
    ("ml", tl_later!("Malayalam")),
    ("mr", tl_later!("Marathi")),
    ("ms", tl_later!("Malay")),
    ("nb", tl_later!("Norwegian")),
    ("nl", tl_later!("Dutch")),
    ("pl", tl_later!("Polish")),
    ("pt", tl_later!("Portuguese")),
    ("ro", tl_later!("Romanian")),
    ("ru", tl_later!("Russian")),
    ("sk", tl_later!("Slovak")),
    ("sl", tl_later!("Slovenian")),
    ("sq", tl_later!("Albanian")),
    ("sr", tl_later!("Serbian")),
    ("sv", tl_later!("Swedish")),
    ("ta", tl_later!("Tamil")),
    ("te", tl_later!("Telugu")),
    ("th", tl_later!("Thai")),
    ("tl", tl_later!("Tagalog")),
    ("tr", tl_later!("Turkish")),
    ("uk", tl_later!("Ukrainian")),
    ("ur", tl_later!("Urdu")),
    ("vi", tl_later!("Vietnamese")),
    ("zh-Hans", tl_later!("Chinese")),
];

/// The language's name in the interface's language.
pub fn name(code: &str) -> String {
    match LANGUAGES.iter().find(|(c, _)| *c == code) {
        Some((_, n)) => tl!(n).to_string(),
        None => code.to_string(),
    }
}

/// Mozilla's code for a language [`whatlang`] tells.
fn code(lang: whatlang::Lang) -> Option<&'static str> {
    use whatlang::Lang::*;
    Some(match lang {
        Eng => "en",
        Rus => "ru",
        Cmn => "zh-Hans",
        Spa => "es",
        Por => "pt",
        Ita => "it",
        Ben => "bn",
        Fra => "fr",
        Deu => "de",
        Ukr => "uk",
        Ara => "ar",
        Hin => "hi",
        Jpn => "ja",
        Heb => "he",
        Pol => "pl",
        Kor => "ko",
        Nob => "nb",
        Dan => "da",
        Swe => "sv",
        Fin => "fi",
        Tur => "tr",
        Nld => "nl",
        Hun => "hu",
        Ces => "cs",
        Ell => "el",
        Bul => "bg",
        Bel => "be",
        Mar => "mr",
        Kan => "kn",
        Ron => "ro",
        Slv => "sl",
        Hrv => "hr",
        Srp => "sr",
        Lit => "lt",
        Lav => "lv",
        Est => "et",
        Tam => "ta",
        Vie => "vi",
        Urd => "ur",
        Tha => "th",
        Guj => "gu",
        Aze => "az",
        Ind => "id",
        Tel => "te",
        Pes => "fa",
        Mal => "ml",
        Afr => "af",
        Slk => "sk",
        Cat => "ca",
        Tgl => "tl",
        _ => return None,
    })
}

/// The language of `text`, when the guess is sure.
pub fn detect(text: &str) -> Option<&'static str> {
    // (The fork, owner 2026-12-15.) Only words are told from: links, addresses and long tokens
    // (a newsletter's tracking links) are Latin letters in any language, and in a Greek mail they
    // outnumbered the Greek and hid the globe.
    let mut words = String::new();
    for word in text.split_whitespace() {
        if words.len() >= SAMPLE {
            break;
        }
        let link = word.contains("://") || word.contains("www.") || word.contains('@') || word.starts_with('<');
        if link || word.chars().count() > 30 {
            continue;
        }
        words.push_str(word);
        words.push(' ');
    }
    let mut end = words.len().min(SAMPLE);
    while !words.is_char_boundary(end) {
        end -= 1;
    }
    let sample = words.get(..end)?;
    if sample.chars().filter(|c| c.is_alphabetic()).count() < 20 {
        return None;
    }
    let info = whatlang::detect(sample)?;
    // whatlang's own "reliable" (above 0.9) leaves out most mail in Cyrillic, whose languages
    // share their letters: a clear lead is enough, and a wrong one is put right by Show original.
    if info.confidence() < MIN_CONFIDENCE {
        return None;
    }
    code(info.lang())
}

/// What tells a body from another, so that a translation is never shown for a body it isn't of.
fn body_mark(m: &Message) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    m.body.text.hash(&mut h);
    m.body.html.hash(&mut h);
    h.finish()
}

/// The translation kept for a message, when it is of the body `m` has now. The body is hashed
/// only when `m` is another copy than the one last asked about.
fn entry<'a>(states: &'a mut HashMap<Id, Entry>, m: &Message) -> Option<&'a mut Entry> {
    let e = states.get_mut(&m.id)?;
    let at = std::ptr::from_ref(m) as usize;
    if e.seen != at {
        if body_mark(m) != e.mark {
            return None;
        }
        e.seen = at;
    }
    Some(e)
}

fn language(app: &mut MailApp, m: &Message) -> Option<&'static str> {
    if let Some(known) = app.translations.languages.get(&m.id) {
        return *known;
    }
    let text = mailcraft_engine::cmd::item_from_message::text_of(&app.session, m);
    // Not here yet (only its headers, or still on disk): told when it is.
    if text.trim().is_empty() {
        return None;
    }
    let found = detect(&text);
    if app.translations.languages.len() >= MAX_KNOWN {
        app.translations.languages.clear();
    }
    app.translations.languages.insert(m.id, found);
    found
}

/// The language `m` is offered translated from, with the one it goes into: none when it is
/// one the owner reads, or there is nothing to translate it with.
pub(crate) fn offer(app: &mut MailApp, m: &Message) -> Option<(&'static str, String)> {
    app.services.translate.as_ref()?;
    if m.draft || m.unfetched {
        return None;
    }
    let from = language(app, m)?;
    let to = app.ui.translate_to.clone();
    if from == to || app.ui.translate_read.iter().any(|c| c == from) {
        return None;
    }
    app.services.translate.as_ref().filter(|h| h.can(from, &to)).map(|_| (from, to))
}

/// Take in what the host finished.
fn tick(app: &mut MailApp, ctx: &egui::Context) {
    let mut working = false;
    for e in app.translations.states.values_mut() {
        let State::Working { job, from, to, html } = &mut e.state else { continue };
        let done = match job.answer.try_recv() {
            Ok(done) => done,
            Err(TryRecvError::Empty) => {
                working = true;
                continue;
            }
            Err(TryRecvError::Disconnected) => Err(tl!("the translation stopped").to_string()),
        };
        let (from, to, html) = (std::mem::take(from), std::mem::take(to), *html);
        e.state = match done {
            Ok(text) => State::Done { text, html, copy: None, from, to, showing: true },
            Err(why) => State::Failed { why, from, to },
        };
        app.translations.kept = None;
        ctx.request_repaint();
    }
    if working {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// Start translating `m` from `from` into `to`.
fn start(app: &mut MailApp, m: &Message, from: &str, to: &str) -> Result<(), String> {
    let host = app.services.translate.as_ref().ok_or_else(|| tl!("Translation isn't available here.").to_string())?;
    let (text, html) = source(m);
    if text.trim().is_empty() {
        return Err(tl!("This message has no text.").to_string());
    }
    if text.len() > MAX_TEXT {
        return Err(tl!("This message is too long to translate.").to_string());
    }
    let request = Request { from: from.to_string(), to: to.to_string(), text, html, mailbox: app.session.path.clone(), offline: app.offline() };
    let job = (host.start)(request);
    let state = State::Working { job, from: from.to_string(), to: to.to_string(), html };
    app.translations.states.insert(m.id, Entry { mark: body_mark(m), seen: std::ptr::from_ref(m) as usize, state });
    Ok(())
}

/// What is handed to the host: the message's HTML as the reader shows it, when there is some;
/// else what the reading pane shows of it as text (never a text part beside HTML that the pane
/// doesn't show). The HTML is written anew ([`mailcraft_html::quotable`]): the inside of its
/// body, every tag closed, without the doctype, the head or comments, which the translation
/// program's HTML reader refuses ("Not all tags were closed: <!doctype html="">", 2026-12-05).
fn source(m: &Message) -> (String, bool) {
    if let Some(h) = &m.body.html
        && !h.trim().is_empty()
        && h.len() <= MAX_TEXT
    {
        let written = mailcraft_html::quotable(h);
        if !written.trim().is_empty() {
            return (written, true);
        }
    }
    (m.shown_text().into_owned(), false)
}

/// The copy of `m` to show in its place: its translation, while the owner wants it. The copy
/// is made once and kept, so the reader lays it out once.
pub(crate) fn shown(app: &mut MailApp, m: &Arc<Message>) -> Option<Arc<Message>> {
    let e = entry(&mut app.translations.states, m)?;
    let State::Done { text, html, copy, showing: true, .. } = &mut e.state else { return None };
    let copy = copy.get_or_insert_with(|| {
        let mut c = (**m).clone();
        if *html {
            c.body.html = Some(text.clone());
        } else {
            c.body.text = text.clone();
            c.body.html = None;
        }
        Arc::new(c)
    });
    Some(copy.clone())
}

/// The globe in the reader's corner bar: whether it is shown, and whether it is pressed (the
/// translation is shown).
pub(crate) fn tool_state(app: &mut MailApp, m: &Message) -> Option<bool> {
    if let Some(e) = entry(&mut app.translations.states, m) {
        return Some(matches!(e.state, State::Done { showing: true, .. }));
    }
    offer(app, m).map(|_| false)
}

/// The globe was clicked: translate, or go back to the original, or to the translation.
pub(crate) fn clicked(app: &mut MailApp, m: &Message) {
    let _ = app.run("ui.translate", json!({"message": m.id}));
}

const MB: u64 = 1024 * 1024;

/// The bar under the header: translating, translated (with the way back), or why not.
pub(crate) fn bar(app: &mut MailApp, ui: &mut Ui, m: &Message) {
    tick(app, ui.ctx());
    let t = Tokens::get(ui.ctx());
    let Some(e) = entry(&mut app.translations.states, m) else { return };
    let (hue, said, action): (Color32, String, Option<(String, Value)>) = match &e.state {
        State::Working { job, from, to, .. } => {
            let (got, total) = (job.progress.received(), job.progress.total());
            let said = if total > 0 && got < total {
                format!("{} {} / {} MB", tl!("Downloading the language pack…"), got / MB, total.div_ceil(MB))
            } else {
                format!("{} {} → {}…", tl!("Translating"), name(from), name(to))
            };
            (t.blue, said, None)
        }
        State::Done { from, to, showing: true, .. } => (
            t.blue,
            format!("{} {} → {}", tl!("Translated on this computer:"), name(from), name(to)),
            Some((tl!("Show original").to_string(), json!({"message": m.id, "show": false}))),
        ),
        State::Done { from, to, showing: false, .. } => (
            t.blue,
            format!("{} {}", tl!("Written in"), name(from)),
            Some((format!("{} {}", tl!("Show in"), name(to)), json!({"message": m.id, "show": true}))),
        ),
        State::Failed { why, from, to } => (
            t.orange,
            format!("{} {} → {} — {why}", tl!("Couldn't translate:"), name(from), name(to)),
            Some((tl!("Try again").to_string(), json!({"message": m.id, "from": from, "to": to, "again": true}))),
        ),
    };
    egui::Frame::NONE.inner_margin(egui::Margin { left: 20, right: 20, top: 4, bottom: 4 }).show(ui, |ui| {
        crate::reading::remote::notice(hue, &t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);
                let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                crate::icons::paint(ui.painter(), r.shrink(1.0), "globe", t.text, hue);
                ui.add(egui::Label::new(egui::RichText::new(said).font(crate::theme::regular(11.5)).color(t.text)).wrap());
                if let Some((label, p)) = action
                    && ui.add(egui::Link::new(egui::RichText::new(label).font(crate::theme::semibold(11.5)))).clicked()
                {
                    let _ = app.run("ui.translate", p);
                }
            });
        });
    });
}

/// File › Options › Translation.
pub fn options(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    let Some(host) = app.services.translate.as_ref() else {
        ui.label(egui::RichText::new(tl!("Translation isn't available here.")).color(t.text_dim));
        return;
    };
    let targets: Vec<&'static str> = LANGUAGES.iter().map(|(c, _)| *c).filter(|c| *c == "en" || host.from_english.iter().any(|x| x == c)).collect();
    let readable: Vec<&'static str> = LANGUAGES.iter().map(|(c, _)| *c).collect();
    ui.label(
        egui::RichText::new(tl!(
            "Mail in a language you don't read shows a globe at the top right of the message. Click it to translate the mail on this computer: the mail never leaves it. The first time a language is translated, its language pack (about 40 MB) is downloaded from Mozilla."
        ))
        .color(t.text_dim),
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(tl!("Translate into"));
        let now = app.ui.translate_to.clone();
        egui::ComboBox::from_id_salt("opt_translate_to").selected_text(name(&now)).show_ui(ui, |ui| {
            for code in &targets {
                if ui.selectable_label(now == *code, name(code)).clicked() {
                    let _ = app.run("ui.translation", json!({"to": code}));
                }
            }
        });
    });
    ui.add_space(6.0);
    ui.label(tl!("Languages I read (never offered for translation)"));
    let read = app.ui.translate_read.clone();
    crate::rtl::table(ui, |ui| {
        egui::Grid::new("opt_translate_read").num_columns(4).spacing([12.0, 2.0]).show(ui, |ui| {
            for (i, code) in readable.iter().enumerate() {
                let mut on = read.iter().any(|c| c == code);
                if ui.checkbox(&mut on, name(code)).changed() {
                    let mut next: Vec<String> = read.iter().filter(|c| c.as_str() != *code).cloned().collect();
                    if on {
                        next.push((*code).to_string());
                    }
                    let _ = app.run("ui.translation", json!({"read": next}));
                }
                if i % 4 == 3 {
                    ui.end_row();
                }
            }
        })
    });
    ui.add_space(6.0);
    let now = crate::now_ms();
    let (count, bytes) = match app.translations.kept {
        Some((at, kept)) if now - at < 5_000.0 => kept,
        _ => {
            let kept = app.services.translate.as_ref().map(|h| (h.kept)(app.session.path.clone())).unwrap_or((0, 0));
            app.translations.kept = Some((now, kept));
            kept
        }
    };
    ui.horizontal(|ui| {
        let said = tln!(count, "{n} language pack downloaded", "{n} language packs downloaded");
        ui.label(egui::RichText::new(format!("{said} ({} MB)", bytes.div_ceil(1024 * 1024))).color(t.text_dim));
        if bytes > 0 && ui.button(tl!("Remove downloaded packs")).clicked() {
            let _ = app.run("ui.translation", json!({"removePacks": true}));
        }
    });
}

/// `ui.translate` and `ui.translation`.
pub(crate) fn ui_command(app: &mut MailApp, id: &str, p: &Value) -> Option<Result<Value, String>> {
    match id {
        "ui.translate" => Some(translate_command(app, p)),
        "ui.translation" => Some(settings_command(app, p)),
        _ => None,
    }
}

fn translate_command(app: &mut MailApp, p: &Value) -> Result<Value, String> {
    mailcraft_engine::p::only(p, &["message", "from", "to", "show", "again"]).map_err(|e| e.to_string())?;
    let id = match p.get("message") {
        None | Some(Value::Null) => app.session.sel.focus().ok_or_else(|| tl!("Select a message first.").to_string())?,
        Some(id) => id.as_u64().ok_or_else(|| "`message` is a message's id".to_string())?,
    };
    let m = app.session.mailbox.message(id).cloned().ok_or_else(|| tl!("There is no such message.").to_string())?;
    let show = p.get("show").and_then(Value::as_bool);
    let again = p.get("again").and_then(Value::as_bool) == Some(true);
    if !again && let Some(e) = entry(&mut app.translations.states, &m) {
        match &mut e.state {
            State::Done { showing, from, to, .. } => {
                *showing = show.unwrap_or(!*showing);
                return Ok(json!({"message": id, "from": from, "to": to, "showing": *showing}));
            }
            State::Working { from, to, .. } => return Ok(json!({"message": id, "from": from, "to": to, "working": true})),
            State::Failed { .. } => {}
        }
    }
    if show == Some(false) {
        app.translations.states.remove(&id);
        return Ok(json!({"message": id, "showing": false}));
    }
    let to = match p.get("to").and_then(Value::as_str) {
        Some(t) if LANGUAGES.iter().any(|(c, _)| *c == t) => t.to_string(),
        Some(_) => return Err(tl!("That language isn't one there are packs for.").to_string()),
        None => app.ui.translate_to.clone(),
    };
    let from = match p.get("from").and_then(Value::as_str) {
        Some(f) => {
            LANGUAGES.iter().map(|(c, _)| *c).find(|c| *c == f).ok_or_else(|| tl!("That language isn't one there are packs for.").to_string())?
        }
        None => language(app, &m).ok_or_else(|| tl!("The message's language couldn't be told.").to_string())?,
    };
    if !app.services.translate.as_ref().is_some_and(|h| h.can(from, &to)) {
        return Err(tl!("There is no language pack for that.").to_string());
    }
    start(app, &m, from, &to)?;
    Ok(json!({"message": id, "from": from, "to": to, "working": true}))
}

fn settings_command(app: &mut MailApp, p: &Value) -> Result<Value, String> {
    mailcraft_engine::p::only(p, &["to", "read", "removePacks"]).map_err(|e| e.to_string())?;
    let known = |c: &str| LANGUAGES.iter().any(|(x, _)| *x == c);
    if let Some(to) = p.get("to").and_then(Value::as_str) {
        if !known(to) {
            return Err(tl!("That language isn't one there are packs for.").to_string());
        }
        app.ui.translate_to = to.to_string();
    }
    if let Some(read) = p.get("read") {
        let list = read.as_array().ok_or_else(|| "`read` is a list of language codes".to_string())?;
        let mut codes = Vec::new();
        for c in list.iter().take(LANGUAGES.len()) {
            let c = c.as_str().filter(|c| known(c)).ok_or_else(|| "`read` is a list of language codes".to_string())?;
            if !codes.iter().any(|x: &String| x == c) {
                codes.push(c.to_string());
            }
        }
        app.ui.translate_read = codes;
    }
    if p.get("removePacks").and_then(Value::as_bool) == Some(true) {
        let host = app.services.translate.as_ref().ok_or_else(|| tl!("Translation isn't available here.").to_string())?;
        (host.remove)(app.session.path.clone())?;
        app.translations.kept = None;
    }
    Ok(json!({"to": app.ui.translate_to, "read": app.ui.translate_read}))
}

#[cfg(test)]
#[path = "translate_tests.rs"]
mod tests;
