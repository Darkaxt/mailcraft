// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Writing styles: a way of laying out a new message, such as a traditional letter (a serif
//! body, `Dear {first_name},`, a closing, a handwritten-looking signature and the typed name).
//!
//! A style is data. [`letter`] is built in; more come from `styles/*.toml` files in MailCraft's
//! own settings folder ([`load_all`]). Applying one is the engine's (`compose.style`); what an
//! account prefers ([`AccountWriting`]) is kept with the account.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::Address;
use crate::rich::{Font, clamp_size};

/// The closing an account uses when it has not chosen one.
pub const DEFAULT_CLOSING: &str = "Kind regards,";
/// Handwriting fonts tried in order when an account has not chosen one.
pub const HAND_FONTS: [&str; 3] = ["Segoe Script", "Ink Free", "Gabriola"];
/// The longest closing an account may have, in characters.
pub const MAX_CLOSING: usize = 60;
/// The built-in style's key.
pub const LETTER: &str = "letter";

/// A way of laying out a new message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WritingStyle {
    /// What names it in commands and settings (the file's stem; `letter` for the built-in one).
    pub key: String,
    /// What menus call it.
    pub name: String,
    /// The body's font list, as `Font::parse` reads it.
    pub body_font: String,
    /// The body's size in points.
    pub body_size: u8,
    /// The first line, with fields (`Dear {first_name},`).
    pub greeting: String,
    /// The closing; `None` takes the account's.
    pub closing: Option<String>,
    /// Signed with the account's handwritten picture when it has one.
    pub handwritten: bool,
    /// The owner's name typed under the closing. (The fork: Letter signs by hand alone; the
    /// typed name stands in only while the account has no handwritten picture yet.)
    pub typed_name: bool,
    /// (The fork, owner 2026-12-15.) The message goes out as a letter sheet: paper with a
    /// letterhead (the account's name and address) and the date, the body spaced as a letter.
    #[serde(default)]
    pub sheet: bool,
}

/// The built-in Letter style.
pub fn letter() -> WritingStyle {
    WritingStyle {
        key: LETTER.to_string(),
        name: "Letter".to_string(),
        body_font: "Georgia, \"Times New Roman\", serif".to_string(),
        body_size: 12,
        greeting: "Dear {first_name},".to_string(),
        closing: None,
        handwritten: true,
        typed_name: false,
        sheet: true,
    }
}

/// A style file as it is written.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StyleFile {
    name: String,
    #[serde(default)]
    body_font: Option<String>,
    #[serde(default)]
    body_size: Option<u8>,
    #[serde(default)]
    greeting: Option<String>,
    #[serde(default)]
    closing: Option<String>,
    #[serde(default)]
    handwritten: Option<bool>,
    #[serde(default)]
    typed_name: Option<bool>,
    #[serde(default)]
    sheet: Option<bool>,
}

/// One style file: its key is the file's stem. An unknown field, an empty name or a body font
/// that is not a usable list is an error to say so about.
pub fn parse(key: &str, toml: &str) -> Result<WritingStyle, String> {
    let key = key.trim().to_lowercase();
    if key.is_empty() || key.len() > 64 || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("a style file's name is letters, digits, - and _".to_string());
    }
    let file: StyleFile = toml::from_str(toml).map_err(|e| e.message().to_string())?;
    let name = file.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("a style needs a name of at most 60 characters".to_string());
    }
    let base = letter();
    let body_font = file.body_font.map(|f| f.trim().to_string()).unwrap_or(base.body_font);
    if Font::parse(&body_font).is_none() {
        return Err("the body font is not a font family".to_string());
    }
    let one_line = |text: String| -> Result<String, String> {
        let text = text.trim().to_string();
        if text.contains(['\n', '\r']) || text.chars().count() > 200 {
            return Err("a greeting or closing is one line of at most 200 characters".to_string());
        }
        Ok(text)
    };
    Ok(WritingStyle {
        key,
        name,
        body_font,
        body_size: clamp_size(file.body_size.unwrap_or(base.body_size)),
        greeting: one_line(file.greeting.unwrap_or(base.greeting))?,
        closing: file.closing.map(one_line).transpose()?.filter(|c| !c.is_empty()),
        handwritten: file.handwritten.unwrap_or(true),
        typed_name: file.typed_name.unwrap_or(true),
        sheet: file.sheet.unwrap_or(false),
    })
}

/// Letter first, then every file (stem, text) that parses, by name. A file keyed `letter` or a
/// key already taken is skipped, as is a file that doesn't parse.
pub fn load_all(files: &[(String, String)]) -> Vec<WritingStyle> {
    let mut found: Vec<WritingStyle> = Vec::new();
    for (key, text) in files {
        let Ok(style) = parse(key, text) else { continue };
        if style.key == LETTER || found.iter().any(|s| s.key == style.key) {
            continue;
        }
        found.push(style);
    }
    found.sort_by_key(|s| s.name.to_lowercase());
    let mut all = vec![letter()];
    all.extend(found);
    all
}

/// (The fork, owner 2026-12-15.) The letter sheet's head: whose letter it is and when.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Sheet {
    /// The account's display name (its address when it has none).
    pub name: String,
    /// The address it is sent from.
    pub email: String,
    /// The long local date it is dated.
    pub date: String,
}

/// What a greeting or closing's fields stand for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fields {
    pub first_name: String,
    pub name: String,
    pub my_name: String,
    pub date: String,
}

/// `template` with its fields filled. An unknown `{...}` is left as typed; an empty
/// `{first_name}` takes the space before it with it (`Dear,`).
pub fn fill(template: &str, f: &Fields) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open..];
        let Some(close) = after.find('}') else {
            out.push_str(after);
            return out;
        };
        let value = match &after[1..close] {
            "first_name" => Some(&f.first_name),
            "name" => Some(&f.name),
            "my_name" => Some(&f.my_name),
            "date" => Some(&f.date),
            _ => None,
        };
        match value {
            Some(v) if v.is_empty() => {
                while out.ends_with(' ') {
                    out.pop();
                }
            }
            Some(v) => out.push_str(v),
            None => out.push_str(&after[..=close]),
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// One person's first name: the contact's own (`first_of`), else from the display name
/// (`Doe, Jane` gives `Jane`, otherwise its first word), else the address before `@`.
pub fn first_name(to: &Address, first_of: &impl Fn(&str) -> Option<String>) -> String {
    if let Some(first) = first_of(&to.email).map(|f| f.trim().to_string()).filter(|f| !f.is_empty()) {
        return first;
    }
    let display = to.name.trim().trim_matches(['"', '\'']).trim();
    let part = match display.split_once(',') {
        Some((_, given)) if !given.trim().is_empty() => given.trim(),
        _ => display,
    };
    if let Some(word) = part.split_whitespace().next().filter(|w| !w.contains('@')) {
        return word.to_string();
    }
    // (The fork, owner 2026-12-15.) From the address alone, its first piece as a name:
    // `laurent.gude@…` is Laurent, never "laurent.gude".
    let local = to.email.split('@').next().unwrap_or("").trim();
    let piece = local.split(['.', '_', '-', '+']).find(|p| !p.is_empty()).unwrap_or(local);
    let mut chars = piece.chars();
    match chars.next() {
        Some(first) if piece.chars().any(char::is_alphabetic) => first.to_uppercase().chain(chars.flat_map(char::to_lowercase)).collect(),
        _ => piece.to_string(),
    }
}

/// (The fork, owner 2026-12-15: "detect if I already have a header and tail in place and adapt
/// them instead of repeating them".) Whether a line he typed is a greeting: `Hi Laurent,`,
/// `Dear all,`, `Good morning!` and the like, short and ending in `,` or `!`.
pub fn typed_greeting(line: &str) -> bool {
    let line = line.trim();
    if line.is_empty() || line.chars().count() > 60 || !line.ends_with([',', '!']) {
        return false;
    }
    let lower = line.to_lowercase();
    const OPENERS: [&str; 12] =
        ["dear", "hi", "hello", "hey", "good morning", "good afternoon", "good evening", "greetings", "morning", "afternoon", "evening", "hallo"];
    OPENERS.iter().any(|o| lower.strip_prefix(o).is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', ',', '!'])))
}

/// Whether a line he typed is a sign-off: `Best,`, `Kind regards,`, `Thanks!`, `Cheers` and the
/// like (alone on its line, at most 40 characters).
pub fn typed_sign_off(line: &str) -> bool {
    let line = line.trim();
    if line.is_empty() || line.chars().count() > 40 {
        return false;
    }
    let lower = line.trim_end_matches([',', '!', '.']).trim().to_lowercase();
    const CLOSINGS: [&str; 22] = [
        "best",
        "best regards",
        "best wishes",
        "kind regards",
        "kindest regards",
        "warm regards",
        "warmest regards",
        "regards",
        "many thanks",
        "thanks",
        "thank you",
        "thanks again",
        "thanks in advance",
        "cheers",
        "sincerely",
        "yours sincerely",
        "yours faithfully",
        "yours truly",
        "yours",
        "all the best",
        "take care",
        "with thanks",
    ];
    CLOSINGS.contains(&lower.as_str())
}

/// Whether a line under a sign-off is his name `me`: one to four words of letters, at most 40
/// characters, with no sentence punctuation, that are the first words of his name (his first
/// name, or more of it), in any case. (The fork, audit 2026-12-16: any short line counted, so a
/// last line such as "Call me tomorrow" under "Thanks," was taken for his name and left out.)
pub fn name_line(line: &str, me: &str) -> bool {
    let line = line.trim();
    let words: Vec<String> = line.split_whitespace().map(str::to_lowercase).collect();
    let mine: Vec<String> = me.split_whitespace().map(str::to_lowercase).collect();
    (1..=4).contains(&words.len())
        && mine.starts_with(&words)
        && line.chars().count() <= 40
        && !line.ends_with(['.', '?', ':', ',', '!'])
        && line.chars().all(|c| c.is_alphabetic() || c.is_whitespace() || matches!(c, '.' | '-' | '\'' | '’'))
}

/// Whom a greeting names: nobody (empty), one person's first name, `A and B`, or `all`.
pub fn greeting_name(to: &[Address], first_of: impl Fn(&str) -> Option<String>) -> String {
    match to {
        [] => String::new(),
        [one] => first_name(one, &first_of),
        [a, b] => format!("{} and {}", first_name(a, &first_of), first_name(b, &first_of)),
        _ => "all".to_string(),
    }
}

/// What an account prefers for writing styles. All empty by default: no style for new mail.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AccountWriting {
    /// The style new mail starts with (a key; empty for none).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub new_mail: String,
    /// The handwriting font (empty for the first installed of [`HAND_FONTS`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub font: String,
    /// The closing (empty for [`DEFAULT_CLOSING`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub closing: String,
    /// The handwritten signature picture, drawn on this computer from the account's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<HandPicture>,
}

impl AccountWriting {
    pub fn is_default(&self) -> bool {
        *self == AccountWriting::default()
    }

    /// The closing to sign with.
    pub fn closing(&self) -> &str {
        if self.closing.trim().is_empty() { DEFAULT_CLOSING } else { self.closing.trim() }
    }
}

/// A handwritten signature picture (PNG) and what it was drawn from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HandPicture {
    #[serde(with = "crate::b64")]
    pub data: Arc<Vec<u8>>,
    /// `"{font}\n{name}"` it was drawn from: a change of either draws it again.
    pub drawn: String,
}

/// What a picture is drawn from: the font and the name.
pub fn drawn_key(font: &str, name: &str) -> String {
    format!("{font}\n{name}")
}
