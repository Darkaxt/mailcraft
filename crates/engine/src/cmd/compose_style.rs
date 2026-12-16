// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Laying a new message out in a writing style (`compose.style`): a preset over the rich-text
//! editor. Applying one gives the owner's unstyled text the style's font and size, puts the
//! greeting first, and signs with a block (closing, handwritten picture, typed name) put in where
//! the signature goes, so what is sent is what the editor shows. None takes back only what the
//! style set: the owner's words, and the formatting he chose himself, stay.

use mailcraft_model::rich::{Font, ListKind, Paragraph, RichText, Run, Style};
use mailcraft_model::signature::{Layout, Picture, Signature};
use mailcraft_model::writing_style::{Fields, Sheet, WritingStyle, fill, greeting_name, name_line, typed_greeting, typed_sign_off};
use mailcraft_model::{Address, Id};
use serde_json::{Value, json};

use super::compose::{chosen_signature, compose_mut, put_signature, signature_file_warning};
use super::{fail, needs_compose};
use crate::{AppliedStyle, BodyFormat, CmdError, CmdResult, CommandSpec, Compose, ComposeMode, Session, p};

/// What the style block is called as the message's signature.
const BLOCK_NAME: &str = "Writing style";
/// The width the handwritten signature is shown at, in pixels (it is drawn at twice that).
pub const HAND_WIDTH: u16 = 200;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("compose.style", "Style", "Message › Include", style)
            .pure()
            .params(r#"{"value": string (a style key from styles.list, or "" for None)} — lays the new message out in a writing style: the style's font and size on text that has none of its own, the greeting first (Dear {first_name},), and the closing, the handwritten signature and the typed name in place of the signature. "" takes back what the style set; the words stay. New mail only. Answers {"value"}"#)
            .when_writing(needs_compose),
    ]
}

fn style(s: &mut Session, v: &Value) -> CmdResult {
    let value = p::req_str(v, "value")?.trim().to_string();
    let (new_mail, current) = {
        let c = s.compose.as_ref().ok_or_else(|| fail("no message is being written"))?;
        (styleable(c), c.style.as_ref().map(|st| st.key.clone()))
    };
    if current.as_deref() == Some(value.as_str()) || (value.is_empty() && current.is_none()) {
        return Ok(json!({"value": value}));
    }
    if !value.is_empty() {
        if !new_mail {
            return Err(fail("a writing style is for new mail; replies and forwards are written as they are"));
        }
        if !s.styles.iter().any(|st| st.key == value) {
            return Err(fail(format!("there is no writing style \"{value}\" (styles.list)")));
        }
    }
    if current.is_some() {
        take_off(s)?;
    }
    if let Some(st) = s.styles.iter().find(|st| st.key == value).cloned() {
        apply(s, &st)?;
    }
    compose_mut(s)?.dirty = true;
    Ok(json!({"value": value}))
}

/// Whether the message being written is new mail, which a writing style lays out: a new message,
/// or a draft of one (not of a reply or a forward).
pub fn styleable(c: &Compose) -> bool {
    match c.mode {
        ComposeMode::New => true,
        ComposeMode::Draft => c.quote.is_none() && c.in_reply_to.is_empty(),
        _ => false,
    }
}

/// The style named `key`, among those there are.
fn find(s: &Session, key: &str) -> Option<WritingStyle> {
    s.styles.iter().find(|st| st.key == key).cloned()
}

/// The style's font and size, as a run's style has them.
fn look(style: &WritingStyle) -> Style {
    Style { font: Font::parse(&style.body_font), size: Some(style.body_size), ..Style::default() }
}

/// The owner's name as recipients see it: the account's display name, else its address.
fn my_name(s: &Session, account: Id) -> String {
    s.mailbox
        .account(account)
        .map(|a| if a.display_name.trim().is_empty() { a.email.clone() } else { a.display_name.trim().to_string() })
        .unwrap_or_default()
}

/// What the fields stand for in the message being written to `to` from `account`.
fn fields(s: &Session, account: Id, to: &str) -> Fields {
    let to = Address::parse_list(to);
    let first = |email: &str| s.mailbox.contact_by_email(email).map(|c| c.first.clone());
    Fields {
        first_name: greeting_name(&to, first),
        name: match to.as_slice() {
            [one] if !one.name.trim().is_empty() => one.name.trim().to_string(),
            [one] => one.email.clone(),
            _ => String::new(),
        },
        my_name: my_name(s, account),
        date: s.today().long(),
    }
}

/// The greeting for the message being written to `to` from `account`.
fn greeting(s: &Session, style: &WritingStyle, account: Id, to: &str) -> String {
    fill(&style.greeting, &fields(s, account, to))
}

/// The block a style signs with, for `account`: the closing (`own_closing` when he wrote his own,
/// else the style's or the account's), the handwritten picture (when the style signs by hand and
/// the account has one) and the typed name. (The fork, owner 2026-12-15: "I don't think the
/// signature should write my name twice": the name is typed only when the style asks for it, or
/// stands in while the handwritten picture isn't drawn yet. The picture's text is the name, for a
/// reader who doesn't show pictures.)
pub(crate) fn style_block(s: &Session, account: Id, style: &WritingStyle, own_closing: &str) -> Signature {
    let a = s.mailbox.account(account);
    let f = fields(s, account, "");
    let closing = if own_closing.trim().is_empty() {
        let template =
            style.closing.clone().unwrap_or_else(|| a.map_or(mailcraft_model::writing_style::DEFAULT_CLOSING, |a| a.writing.closing()).to_string());
        fill(&template, &f)
    } else {
        own_closing.trim().to_string()
    };
    let st = look(style);
    let line = |text: String| Paragraph::new(vec![Run::new(text, st.clone())], ListKind::None);
    let mut paragraphs = vec![line(closing)];
    let mut pictures = Vec::new();
    let hand = a.and_then(|a| a.writing.picture.as_ref()).filter(|_| style.handwritten);
    if let Some(hand) = hand {
        paragraphs.push(Paragraph::new(vec![Run::picture(1, Style::default())], ListKind::None));
        pictures.push(Picture {
            id: 1,
            name: "signature.png".to_string(),
            mime: "image/png".to_string(),
            data: hand.data.clone(),
            width: Some(HAND_WIDTH),
            alt: f.my_name.clone(),
        });
    }
    if (style.typed_name || (style.handwritten && hand.is_none())) && !f.my_name.is_empty() {
        paragraphs.push(line(f.my_name));
    }
    Signature::assemble(BLOCK_NAME, RichText::from_paragraphs(paragraphs), &pictures, Layout::Inline)
}

/// (The fork, owner 2026-12-15.) The letterhead and date of a letter from `account`, sent from
/// `from`.
pub(crate) fn sheet_for(s: &Session, account: Id, from: &str) -> Sheet {
    let email = s.mailbox.account(account).map(|a| a.from_address(from).email).unwrap_or_default();
    Sheet { name: my_name(s, account), email, date: s.today().long() }
}

/// (The fork, owner 2026-12-15: "detect if I already have a header and tail in place and adapt
/// them instead of repeating them".) Where his own sign-off starts in his text (`own` paragraphs,
/// before any signature): a sign-off line last, or one with his name `me` under it, after
/// something else he wrote.
fn own_sign_off(own: &[Paragraph], me: &str) -> Option<usize> {
    let last = own.iter().rposition(|p| !p.text().trim().is_empty())?;
    let at = if typed_sign_off(&own[last].text()) {
        last
    } else if last > 0 && name_line(&own[last].text(), me) && typed_sign_off(&own[last - 1].text()) {
        last - 1
    } else {
        return None;
    };
    own[..at].iter().any(|p| !p.text().trim().is_empty()).then_some(at)
}

/// Lay the message being written out in `style`. A greeting he typed first stays as the letter's
/// greeting, and a sign-off he typed last becomes its closing in his words (his name under it
/// gives way to the handwritten one): nothing is said twice, and None puts them back.
pub(crate) fn apply(s: &mut Session, style: &WritingStyle) -> Result<(), CmdError> {
    let (account, to, from) =
        s.compose.as_ref().map(|c| (c.account, c.to.clone(), c.from.clone())).ok_or_else(|| fail("no message is being written"))?;
    let greeting = greeting(s, style, account, &to);
    let sheet = style.sheet.then(|| sheet_for(s, account, &from));
    let mut paragraphs = s.compose.as_ref().map(|c| c.body.text().paragraphs().to_vec()).unwrap_or_default();
    let own_end = paragraphs.iter().position(|para| para.signature).unwrap_or(paragraphs.len());
    let me = my_name(s, account);
    let (sign_off, closing) = match own_sign_off(&paragraphs[..own_end], &me) {
        Some(at) => {
            let closing = paragraphs[at].text().trim().to_string();
            (paragraphs.drain(at..own_end).collect::<Vec<_>>(), closing)
        }
        None => (Vec::new(), String::new()),
    };
    let block = style_block(s, account, style, &closing);
    let st = look(style);
    let c = compose_mut(s)?;
    c.format = BodyFormat::Html;
    // The caret stays where it was in the owner's text, after the greeting put before it.
    let sel = c.body.selection();
    let mut shift = 0;
    for para in paragraphs.iter_mut().filter(|para| !para.signature) {
        for run in para.runs.iter_mut().filter(|r| r.table.is_none()) {
            if run.style.font.is_none() {
                run.style.font = st.font.clone();
            }
            if run.style.size.is_none() {
                run.style.size = st.size;
            }
        }
    }
    let first_own = paragraphs.iter().take_while(|para| !para.signature).find(|para| !para.text().trim().is_empty()).map(Paragraph::text);
    let (applied_greeting, follows_to) = if first_own.as_deref().is_some_and(typed_greeting) {
        // His own greeting is the letter's; it is his text, and never follows the To line.
        ("\n".to_string(), false)
    } else {
        if paragraphs.first().map(Paragraph::text).as_deref() != Some(greeting.as_str()) {
            shift = greeting.chars().count() + 2;
            let mut with =
                vec![Paragraph::new(vec![Run::new(greeting.clone(), st.clone())], ListKind::None), Paragraph::new(Vec::new(), ListKind::None)];
            with.append(&mut paragraphs);
            paragraphs = with;
        }
        (greeting, true)
    };
    // A blank line between the owner's text and the closing.
    let mut blank_added = false;
    if !paragraphs.iter().any(|para| para.signature) && paragraphs.last().is_some_and(|para| !para.text().is_empty()) {
        paragraphs.push(Paragraph::new(Vec::new(), ListKind::None));
        blank_added = true;
    }
    c.body.replace(RichText::from_paragraphs(paragraphs)).map_err(|e| fail(e.to_string()))?;
    let len = c.body.text().len();
    c.body.select((sel.anchor + shift).min(len), (sel.head + shift).min(len)).map_err(|e| fail(e.to_string()))?;
    c.note_body_edit();
    let end = c.body.text().len();
    put_signature(c, Some(&block), end)?;
    c.style = Some(AppliedStyle { key: style.key.clone(), greeting: applied_greeting, follows_to, sheet, sign_off, closing, blank_added });
    Ok(())
}

/// Take the style off the message being written: what it set goes, the owner's words stay, and
/// the account's own signature comes back.
fn take_off(s: &mut Session) -> Result<(), CmdError> {
    let (account, from, applied) = {
        let c = s.compose.as_ref().ok_or_else(|| fail("no message is being written"))?;
        (c.account, c.from.clone(), c.style.clone())
    };
    let Some(applied) = applied else { return Ok(()) };
    let st = find(s, &applied.key).map(|style| look(&style));
    let sig = chosen_signature(s, account, &from, None, false);
    let warning = signature_file_warning(s);
    let c = compose_mut(s)?;
    let sel = c.body.selection();
    let mut removed = 0;
    let mut paragraphs = c.body.text().paragraphs().to_vec();
    if let Some(st) = &st {
        for para in paragraphs.iter_mut().filter(|para| !para.signature) {
            for run in para.runs.iter_mut() {
                if st.font.is_some() && run.style.font == st.font {
                    run.style.font = None;
                }
                if run.style.size == st.size {
                    run.style.size = None;
                }
            }
        }
    }
    if paragraphs.first().is_some_and(|para| !para.signature && para.text() == applied.greeting) {
        paragraphs.remove(0);
        removed = applied.greeting.chars().count() + 1;
        if paragraphs.first().is_some_and(|para| !para.signature && para.text().is_empty()) && paragraphs.len() > 1 {
            paragraphs.remove(0);
            removed += 1;
        }
    }
    // (The fork.) His sign-off back where it was, without the blank line the style put before
    // the closing.
    let mut own_end = paragraphs.iter().position(|para| para.signature).unwrap_or(paragraphs.len());
    if applied.blank_added && own_end > 1 && paragraphs.get(own_end - 1).is_some_and(|para| para.text().is_empty()) {
        paragraphs.remove(own_end - 1);
        own_end -= 1;
    }
    paragraphs.splice(own_end..own_end, applied.sign_off.iter().cloned()).for_each(drop);
    c.body.replace(RichText::from_paragraphs(paragraphs)).map_err(|e| fail(e.to_string()))?;
    let len = c.body.text().len();
    c.body.select(sel.anchor.saturating_sub(removed).min(len), sel.head.saturating_sub(removed).min(len)).map_err(|e| fail(e.to_string()))?;
    c.note_body_edit();
    let end = c.body.text().len();
    put_signature(c, sig.as_ref(), end)?;
    c.signature_file_warning = warning;
    c.style = None;
    Ok(())
}

/// The recipients changed: a greeting the owner hasn't touched names the new ones, until the
/// draft is first saved. One he edited stays his, and stops following.
pub(crate) fn follow_to(s: &mut Session) -> Result<(), CmdError> {
    let Some((account, to, applied, draft)) = s.compose.as_ref().and_then(|c| Some((c.account, c.to.clone(), c.style.clone()?, c.draft))) else {
        return Ok(());
    };
    let Some(style) = find(s, &applied.key) else { return Ok(()) };
    let c = compose_mut(s)?;
    let first = c.body.text().paragraphs().first().map(Paragraph::text);
    if !applied.follows_to || draft.is_some() || first.as_deref() != Some(applied.greeting.as_str()) {
        if let Some(st) = c.style.as_mut() {
            st.follows_to = false;
        }
        return Ok(());
    }
    let new = greeting(s, &style, account, &to);
    if new == applied.greeting {
        return Ok(());
    }
    let c = compose_mut(s)?;
    let sel = c.body.selection();
    let (old_len, new_len) = (applied.greeting.chars().count(), new.chars().count());
    // A place after the greeting moves with the text; one inside it stays inside it.
    let moved = |at: usize| if at > old_len { at - old_len + new_len } else { at.min(new_len) };
    let mut paragraphs = c.body.text().paragraphs().to_vec();
    if let Some(para) = paragraphs.first_mut() {
        let look = para.runs.first().map(|r| r.style.clone()).unwrap_or_default();
        para.runs = vec![Run::new(new.clone(), look)];
    }
    c.body.replace(RichText::from_paragraphs(paragraphs)).map_err(|e| fail(e.to_string()))?;
    c.body.select(moved(sel.anchor), moved(sel.head)).map_err(|e| fail(e.to_string()))?;
    c.note_body_edit();
    if let Some(st) = c.style.as_mut() {
        st.greeting = new;
    }
    Ok(())
}

/// The From account changed in a styled message: the new account's block, not its signature.
/// (The fork, owner 2026-12-15.) A signature's words for the plain-text part. In a style's
/// block the handwritten picture stands for the name, so the plain text signs with the name
/// itself, not its description in brackets.
pub(crate) fn signed_plain(sig: &Signature) -> String {
    let plain = sig.plain();
    if sig.name != BLOCK_NAME {
        return plain;
    }
    plain
        .split('\n')
        .map(|line| {
            line.strip_prefix('[').and_then(|l| l.strip_suffix(']')).filter(|name| sig.pictures().iter().any(|p| p.alt == *name)).unwrap_or(line)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn block_for(s: &Session, account: Id) -> Option<Signature> {
    let key = s.compose.as_ref()?.style.as_ref()?.key.clone();
    let closing = s.compose.as_ref()?.style.as_ref()?.closing.clone();
    Some(style_block(s, account, &find(s, &key)?, &closing))
}

/// (The fork.) The account's handwritten picture was drawn (or drawn again): a letter from it
/// being written, its signature as the style put it, signs with the new one, in place of the
/// typed name that stood in for it.
pub(crate) fn hand_drawn(s: &mut Session, account: Id) -> Result<(), CmdError> {
    if !s.compose.as_ref().is_some_and(|c| c.account == account && c.style.is_some() && c.signature_unedited()) {
        return Ok(());
    }
    let Some(block) = block_for(s, account) else { return Ok(()) };
    let c = compose_mut(s)?;
    put_signature(c, Some(&block), 0)
}

/// A new message from `account` starts in the account's style for new mail, when it has one. How
/// it starts is not a step to undo.
pub(crate) fn start_in_default(s: &mut Session) -> Result<(), CmdError> {
    let Some(account) = s.compose.as_ref().filter(|c| c.mode == ComposeMode::New && c.style.is_none()).map(|c| c.account) else { return Ok(()) };
    let key = s.mailbox.account(account).map(|a| a.writing.new_mail.clone()).unwrap_or_default();
    let Some(style) = find(s, &key) else { return Ok(()) };
    apply(s, &style)?;
    let c = compose_mut(s)?;
    let sel = c.body.selection();
    c.body = mailcraft_model::rich::RichBody::new(c.body.text().clone());
    c.body.select(sel.anchor, sel.head).map_err(|e| fail(e.to_string()))?;
    Ok(())
}

/// Whether `line` reads as `template` filled in: the text before its first field and after its last.
fn shaped_like(line: &str, template: &str) -> bool {
    match (template.find('{'), template.rfind('}')) {
        (Some(open), Some(close)) if open < close => {
            let (head, tail) = (&template[..open], &template[close + 1..]);
            line.len() >= head.len() + tail.len() && line.starts_with(head) && line.ends_with(tail)
        }
        _ => !line.is_empty() && line == template,
    }
}

/// A draft laid out in a style opens with it: the greeting is the first line as it stands (no
/// longer following the recipients), and the block from its closing on is the signature again,
/// so that None still takes it off.
pub(crate) fn reopened(s: &Session, written: &str, c: &mut Compose) {
    let Some(style) = find(s, written) else { return };
    let closing = style
        .closing
        .clone()
        .unwrap_or_else(|| s.mailbox.account(c.account).map_or(mailcraft_model::writing_style::DEFAULT_CLOSING, |a| a.writing.closing()).to_string());
    let closing = fill(&closing, &fields(s, c.account, ""));
    let mut paragraphs = c.body.text().paragraphs().to_vec();
    // (The fork.) The closing is the style's, or a sign-off of his own that closed the letter.
    let Some(at) = paragraphs
        .iter()
        .rposition(|para| para.text().trim() == closing.trim())
        .or_else(|| paragraphs.iter().rposition(|para| typed_sign_off(&para.text())))
    else {
        return;
    };
    let own = paragraphs[at].text().trim().to_string();
    let (sign_off, own_closing) =
        if own == closing.trim() { (Vec::new(), String::new()) } else { (vec![Paragraph { signature: false, ..paragraphs[at].clone() }], own) };
    for para in paragraphs.iter_mut().skip(at) {
        para.signature = true;
    }
    // The first line is the style's greeting only while it still has the template's shape; a
    // line he wrote instead is his, and a line break (never inside a paragraph) matches nothing.
    let greeting = paragraphs.first().map(Paragraph::text).filter(|first| shaped_like(first, &style.greeting)).unwrap_or_else(|| {
        "
"
        .to_string()
    });
    c.body = mailcraft_model::rich::RichBody::new(RichText::from_paragraphs(paragraphs));
    let sheet = style.sheet.then(|| sheet_for(s, c.account, &c.from));
    c.style = Some(AppliedStyle { key: style.key, greeting, follows_to: false, sheet, sign_off, closing: own_closing, blank_added: false });
}
