// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! fork: Translate. Mail translated on this computer (`mailcraft_ui_egui::translate`).
//!
//! The translating is done by translateLocally (MIT, Bergamot/Marian), a program of its own run
//! once for each translation in a folder of MailCraft's, with no window, spoken to through its
//! pipes in its native-messaging JSON. Its models are Mozilla's Firefox Translations packs: the
//! list in `translation-packs.json` (written by `native/translate/refresh-packs.py`) pins every
//! file's size and SHA-256. What is missing of a translation's packs (and, the first time, the
//! program) is downloaded when the owner asks for it, only from Mozilla's CDN and this fork's
//! GitHub release, and put in place only when its digest is the pinned one. Nothing of the mail
//! leaves the computer: a download names only the file it is of.
//!
//! The folder is `<mailbox>.translation` next to the mailbox (else `translation` in the
//! settings folder): `engine/` holds the program, `packs/` a folder for each pack, in the layout
//! the program reads.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mailcraft_model::update::Progress;
use mailcraft_net::update_download::{DownloadError, download_pinned};
use mailcraft_ui_egui::translate::{Host, Request};
use serde_json::{Value, json};

/// The pinned list of packs.
const PACKS: &str = include_str!("translation-packs.json");
/// Where Mozilla keeps the packs' files.
const CDN: &str = "https://firefox-settings-attachments.cdn.mozilla.net/";
const CDN_HOSTS: &[&str] = &["firefox-settings-attachments.cdn.mozilla.net"];
/// The program: translateLocally v0.0.2+8e31cff for Windows (AVX), mirrored unchanged on this
/// fork's release `translate-engine-0.0.2`.
const ENGINE_URL: &str =
    "https://github.com/Darkaxt/mailcraft/releases/download/translate-engine-0.0.2/translatelocally-0.0.2-8e31cff-windows-x64.exe";
const ENGINE_NAME: &str = "translatelocally-0.0.2-8e31cff-windows-x64.exe";
const ENGINE_SIZE: u64 = 59_515_392;
const ENGINE_SHA256: &str = "b7cb0f58369cc508812f049af8c07ed59f2340e8007d31ee672dcef450e53aa4";
const GITHUB_HOSTS: &[&str] = &["github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"];
/// The most text handed to the program at once (it takes 10 MB).
pub const MAX_TEXT: usize = 2 * 1024 * 1024;
/// The longest answer read.
const MAX_ANSWER: u32 = 16 * 1024 * 1024;
/// How long one translation may take, packs loaded.
const PATIENCE: Duration = Duration::from_secs(120);

/// One file of a pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackFile {
    pub kind: String,
    pub name: String,
    pub size: u64,
    pub sha256: [u8; 32],
    pub location: String,
}

/// The pack that translates `from` into `to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack {
    pub from: String,
    pub to: String,
    pub version: String,
    pub files: Vec<PackFile>,
}

impl Pack {
    /// Its folder's name in `packs/`.
    pub fn folder(&self) -> String {
        format!("{}-{}-{}", self.from, self.to, self.version)
    }
}

/// A language code as the list writes them (`ru`, `zh-Hans`).
fn is_code(s: &str) -> bool {
    (2..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// A file name of a pack's: letters, digits, dots, dashes and underscores.
fn is_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub fn hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The packs of `text` (the pinned list); one that isn't as it should be is left out.
pub fn parse_packs(text: &str) -> Vec<Pack> {
    let Ok(list) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let mut packs = Vec::new();
    for pair in list.get("pairs").and_then(Value::as_array).into_iter().flatten() {
        let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let (from, to, version) = (s(pair, "from"), s(pair, "to"), s(pair, "version"));
        if !is_code(&from) || !is_code(&to) || from == to || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.') || version.is_empty() {
            continue;
        }
        let mut files = Vec::new();
        for f in pair.get("files").and_then(Value::as_array).into_iter().flatten() {
            let (kind, name, location) = (s(f, "kind"), s(f, "name"), s(f, "location"));
            let size = f.get("size").and_then(Value::as_u64).unwrap_or(0);
            let ok_kind = matches!(kind.as_str(), "model" | "lex" | "vocab" | "srcvocab" | "trgvocab");
            let ok_location =
                !location.is_empty() && location.len() <= 300 && !location.contains("..") && is_name(location.rsplit('/').next().unwrap_or_default());
            match hex32(&s(f, "sha256")) {
                Some(sha256) if ok_kind && is_name(&name) && ok_location && size > 0 => files.push(PackFile { kind, name, size, sha256, location }),
                _ => {}
            }
        }
        let has = |k: &str| files.iter().any(|f| f.kind == k);
        if has("model") && has("lex") && (has("vocab") || (has("srcvocab") && has("trgvocab"))) {
            packs.push(Pack { from, to, version, files });
        }
    }
    packs
}

fn packs() -> &'static [Pack] {
    static PACKS_PARSED: std::sync::OnceLock<Vec<Pack>> = std::sync::OnceLock::new();
    PACKS_PARSED.get_or_init(|| parse_packs(PACKS))
}

/// The packs that take `from` to `to`: straight, or through English.
pub fn chain<'a>(list: &'a [Pack], from: &str, to: &str) -> Option<Vec<&'a Pack>> {
    let find = |a: &str, b: &str| list.iter().find(|p| p.from == a && p.to == b);
    if from == to {
        return None;
    }
    if let Some(p) = find(from, to) {
        return Some(vec![p]);
    }
    if from == "en" || to == "en" {
        return None;
    }
    Some(vec![find(from, "en")?, find("en", to)?])
}

/// The program's settings for a pack (its `config.intgemm8bitalpha.yml`).
pub fn config(pack: &Pack) -> String {
    let name = |k: &str| pack.files.iter().find(|f| f.kind == k).map(|f| f.name.as_str());
    let vocab = name("vocab");
    let (src, trg) = (name("srcvocab").or(vocab).unwrap_or_default(), name("trgvocab").or(vocab).unwrap_or_default());
    format!(
        "relative-paths: true\nmodels:\n  - {}\nvocabs:\n  - {src}\n  - {trg}\nshortlist:\n  - {}\n  - false\nbeam-size: 1\nnormalize: 1.0\nword-penalty: 0\nmax-length-break: 128\nmini-batch-words: 1024\nworkspace: 128\nmax-length-factor: 2.0\nskip-cost: true\ncpu-threads: 0\nquiet: true\nquiet-translation: true\ngemm-precision: int8shiftAlphaAll\nalignment: soft\n",
        name("model").unwrap_or_default(),
        name("lex").unwrap_or_default(),
    )
}

/// What the program reads a pack as (its `model_info.json`).
pub fn model_info(pack: &Pack) -> String {
    json!({
        "modelName": format!("{} to {} (Firefox Translations {})", pack.from, pack.to, pack.version),
        "shortName": format!("{}-{}-mc", pack.from, pack.to),
        "type": "tiny",
        "src": pack.from,
        "trg": pack.to,
        "srcTags": {pack.from.clone(): pack.from},
        "trgTag": pack.to,
        "repository": "MailCraft",
        "version": 1.0,
        "API": 1.0,
    })
    .to_string()
}

/// The folder translation keeps its files in.
pub fn folder(mailbox: Option<&Path>) -> Option<PathBuf> {
    match mailbox {
        Some(m) => {
            let mut name = m.file_name()?.to_os_string();
            name.push(".translation");
            Some(m.with_file_name(name))
        }
        None => Some(mailcraft_control_key::settings_dir()?.join("translation")),
    }
}

fn said(e: &DownloadError) -> String {
    match e {
        DownloadError::Refused(why) | DownloadError::Failed(why) => why.clone(),
    }
}

/// Make sure `pack` is in `packs`: its files downloaded and checked, and the two files the
/// program reads written last, so that a pack half there is never taken for one.
fn ensure_pack(packs: &Path, pack: &Pack, offline: bool, progress: &Progress) -> Result<(), String> {
    let dir = packs.join(pack.folder());
    if dir.join("model_info.json").is_file() {
        return Ok(());
    }
    if offline {
        return Err("you're working offline, and a language pack it needs isn't downloaded yet".into());
    }
    // An older version of the same pair would be a second model for it: gone.
    if let Ok(entries) = std::fs::read_dir(packs) {
        let prefix = format!("{}-{}-", pack.from, pack.to);
        for entry in entries.flatten().take(1_000) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&prefix) && name != pack.folder() {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("its folder couldn't be made: {}", e.kind()))?;
    for f in &pack.files {
        download_pinned(&format!("{CDN}{}", f.location), f.size, f.sha256, &dir.join(&f.name), CDN_HOSTS, progress).map_err(|e| said(&e))?;
    }
    std::fs::write(dir.join("config.intgemm8bitalpha.yml"), config(pack)).map_err(|e| format!("the pack couldn't be written: {}", e.kind()))?;
    std::fs::write(dir.join("model_info.json"), model_info(pack)).map_err(|e| format!("the pack couldn't be written: {}", e.kind()))
}

fn ensure_engine(root: &Path, offline: bool, progress: &Progress) -> Result<PathBuf, String> {
    let exe = root.join("engine").join(ENGINE_NAME);
    let digest = hex32(ENGINE_SHA256).ok_or("the program's checksum isn't one")?;
    if exe.is_file() && std::fs::metadata(&exe).is_ok_and(|m| m.len() == ENGINE_SIZE) {
        return Ok(exe);
    }
    if offline {
        return Err("you're working offline, and the translation program isn't downloaded yet".into());
    }
    std::fs::create_dir_all(root.join("engine")).map_err(|e| format!("its folder couldn't be made: {}", e.kind()))?;
    download_pinned(ENGINE_URL, ENGINE_SIZE, digest, &exe, GITHUB_HOSTS, progress).map_err(|e| said(&e))?;
    Ok(exe)
}

fn frame(message: &Value) -> Vec<u8> {
    let body = message.to_string().into_bytes();
    let mut out = (body.len() as u32).to_le_bytes().to_vec();
    out.extend(body);
    out
}

/// The answer to request 1, read from the program's output; progress notes are skipped.
fn read_answer(out: &mut dyn Read) -> Result<String, String> {
    for _ in 0..10_000 {
        let mut size = [0u8; 4];
        out.read_exact(&mut size).map_err(|_| "the translation program stopped without an answer".to_string())?;
        let size = u32::from_le_bytes(size);
        if size > MAX_ANSWER {
            return Err("the translation program's answer is too long".into());
        }
        let mut body = vec![0u8; size as usize];
        out.read_exact(&mut body).map_err(|_| "the translation program stopped in the middle of its answer".to_string())?;
        let answer: Value = serde_json::from_slice(&body).map_err(|_| "the translation program's answer isn't one".to_string())?;
        if answer.get("update").and_then(Value::as_bool) == Some(true) || answer.get("id").and_then(Value::as_u64) != Some(1) {
            continue;
        }
        if answer.get("success").and_then(Value::as_bool) != Some(true) {
            let why = answer.get("error").and_then(Value::as_str).unwrap_or("it failed");
            return Err(format!("the translation program said: {}", why.chars().take(200).collect::<String>()));
        }
        return answer
            .pointer("/data/target/text")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| "the translation program's answer has no text".to_string());
    }
    Err("the translation program sent no answer".into())
}

/// One translation by a program of its own, ended when it answered or took too long.
fn run_engine(exe: &Path, packs: &Path, root: &Path, request: &Request) -> Result<String, String> {
    let mut command = Command::new(exe);
    command.arg("-p").current_dir(packs).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    // What it would keep of its own goes into the folder, not the owner's profile.
    for name in ["APPDATA", "LOCALAPPDATA", "TEMP", "TMP"] {
        command.env(name, root);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|e| format!("the translation program couldn't start: {}", e.kind()))?;
    let (Some(mut input), Some(mut output)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("the translation program couldn't be spoken to".into());
    };
    let child: Arc<Mutex<Child>> = Arc::new(Mutex::new(child));
    let (done, finished) = mpsc::channel::<()>();
    let watched = child.clone();
    let watch = std::thread::Builder::new().name("translate watch".into()).spawn(move || {
        if finished.recv_timeout(PATIENCE).is_err()
            && let Ok(mut c) = watched.lock()
        {
            let _ = c.kill();
        }
    });
    let message =
        json!({"id": 1, "command": "Translate", "data": {"src": request.from, "trg": request.to, "text": request.text, "html": request.html}});
    let answer =
        input.write_all(&frame(&message)).and_then(|()| input.flush()).map_err(|_| "the translation program couldn't be given the text".to_string());
    let answer = answer.and_then(|()| read_answer(&mut output));
    let _ = done.send(());
    drop(input);
    if let Ok(mut c) = child.lock() {
        let _ = c.kill();
        let _ = c.wait();
    }
    if let Ok(watch) = watch {
        let _ = watch.join();
    }
    answer
}

/// The whole of one translation: what is missing downloaded, then translated.
fn translate(request: &Request, progress: &Progress) -> Result<String, String> {
    if request.text.len() > MAX_TEXT {
        return Err("the message is too long to translate".into());
    }
    let root = folder(request.mailbox.as_deref()).ok_or("there is no folder to keep the language packs in")?;
    let packs_dir = root.join("packs");
    let chain = chain(packs(), &request.from, &request.to).ok_or("there is no language pack for that")?;
    std::fs::create_dir_all(&packs_dir).map_err(|e| format!("the folder for language packs couldn't be made: {}", e.kind()))?;
    let exe = ensure_engine(&root, request.offline, progress)?;
    for pack in chain {
        ensure_pack(&packs_dir, pack, request.offline, progress)?;
    }
    run_engine(&exe, &packs_dir, &root, request)
}

/// How many packs are kept, and how many bytes the folder takes.
fn kept(mailbox: Option<&Path>) -> (usize, u64) {
    let Some(root) = folder(mailbox) else { return (0, 0) };
    let count =
        std::fs::read_dir(root.join("packs")).map(|e| e.flatten().filter(|e| e.path().join("model_info.json").is_file()).count()).unwrap_or(0);
    fn size(p: &Path, depth: u8) -> u64 {
        let Ok(entries) = std::fs::read_dir(p) else { return 0 };
        entries
            .flatten()
            .take(10_000)
            .map(|e| match e.file_type() {
                Ok(t) if t.is_dir() && depth < 4 => size(&e.path(), depth + 1),
                Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => 0,
            })
            .sum()
    }
    (count, size(&root, 0))
}

/// The packs and the program let go of (they come again when next asked for).
fn remove(mailbox: Option<&Path>) -> Result<(), String> {
    let root = folder(mailbox).ok_or("there is no folder")?;
    if !root.exists() {
        return Ok(());
    }
    std::fs::remove_dir_all(&root).map_err(|e| format!("the language packs couldn't be removed: {}", e.kind()))
}

/// The host's side of translation, for `Services::translate`.
pub fn host(ctx: &egui::Context) -> Host {
    let list = packs();
    let into_english = list.iter().filter(|p| p.to == "en").map(|p| p.from.clone()).collect();
    let from_english = list.iter().filter(|p| p.from == "en").map(|p| p.to.clone()).collect();
    let wake = ctx.clone();
    Host {
        into_english,
        from_english,
        start: Box::new(move |request: Request| {
            let progress = Arc::new(Progress::default());
            let (tx, answer): (_, Receiver<Result<String, String>>) = mpsc::channel();
            let told = progress.clone();
            let wake = wake.clone();
            let spawned = std::thread::Builder::new().name("translate".into()).spawn(move || {
                let _ = tx.send(translate(&request, &told));
                wake.request_repaint();
            });
            if let Err(e) = spawned {
                log::error!("couldn't start translating: {e}");
            }
            mailcraft_ui_egui::translate::Job { progress, answer }
        }),
        kept: Box::new(|mailbox: Option<PathBuf>| kept(mailbox.as_deref())),
        remove: Box::new(|mailbox: Option<PathBuf>| remove(mailbox.as_deref())),
    }
}

#[cfg(test)]
#[path = "translate_tests.rs"]
mod tests;
