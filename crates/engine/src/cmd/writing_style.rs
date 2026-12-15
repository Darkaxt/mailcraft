// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Writing styles an account prefers: the style its new mail starts with, its closing and its
//! handwriting font (`account.writingStyle`), the handwritten signature picture the window draws
//! from its name (`account.handwriting`), and the styles there are (`styles.list`). Laying a
//! message out in a style is `compose.style` ([`super::compose_style`]).

use std::sync::Arc;

use mailcraft_model::signature::{MAX_PICTURE_BYTES, picture_mime};
use mailcraft_model::writing_style::{AccountWriting, HandPicture, MAX_CLOSING};
use mailcraft_model::{Account, AccountKind};
use serde_json::{Value, json};

use super::{bad, base64_decode};
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("account.writingStyle", "Writing Style for New Mail", "File › Info", writing_style).params(
            r#"{"account": number, "newMail"?: string (a style key from styles.list; "" for none, the default), "font"?: string (the handwriting font; "" for the first installed of Segoe Script, Ink Free, Gabriola), "closing"?: string (one line of at most 60 characters; "" for "Kind regards,")} — what the account's writing style is. Nothing leaves this computer. Answers {"account", "newMail", "font", "closing", "picture": bool}"#,
        ),
        CommandSpec::new("account.handwriting", "Handwritten Signature", "File › Info", handwriting).params(
            r#"{"account": number, "data": base64 PNG | null (null takes it off), "drawn": string (the font and name it was drawn from)} — the handwritten signature picture a writing style signs with, drawn on this computer. Answers {"account", "drawn"}"#,
        ),
        CommandSpec::new("styles.list", "Writing Styles", "Message", list)
            .pure()
            .params(r#"{} — the writing styles there are: Letter, then those in the styles folder. Answers [{"key", "name"}]"#),
    ]
}

fn account_mut<'a>(s: &'a mut Session, v: &Value) -> Result<&'a mut Account, CmdError> {
    let id = p::req_id(v, "account")?;
    let account = s.mailbox.account_mut(id)?;
    if account.kind == AccountKind::Unknown {
        return Err(bad("this account was added by a newer MailCraft, which keeps its settings"));
    }
    Ok(account)
}

fn shown(a: &Account) -> Value {
    let w = &a.writing;
    json!({"account": a.id, "newMail": w.new_mail, "font": w.font, "closing": w.closing, "picture": w.picture.is_some()})
}

fn writing_style(s: &mut Session, v: &Value) -> CmdResult {
    p::only(v, &["account", "newMail", "font", "closing"])?;
    let new_mail = match v.get("newMail") {
        None => None,
        Some(Value::String(key)) => {
            let key = key.trim().to_string();
            if !key.is_empty() && !s.styles.iter().any(|st| st.key == key) {
                return Err(bad(format!("there is no writing style \"{key}\" (styles.list)")));
            }
            Some(key)
        }
        Some(_) => return Err(bad("`newMail` is a style key, or \"\" for none")),
    };
    let font = match v.get("font") {
        None => None,
        Some(Value::String(font)) if font.trim().chars().count() <= 100 && !font.contains(['\n', '\r', ',']) => Some(font.trim().to_string()),
        Some(_) => return Err(bad("`font` is one font family's name")),
    };
    let closing = match v.get("closing") {
        None => None,
        Some(Value::String(text)) if text.trim().chars().count() <= MAX_CLOSING && !text.contains(['\n', '\r']) => Some(text.trim().to_string()),
        Some(_) => return Err(bad(format!("`closing` is one line of at most {MAX_CLOSING} characters"))),
    };
    let account = account_mut(s, v)?;
    let w: &mut AccountWriting = &mut account.writing;
    if let Some(key) = new_mail {
        w.new_mail = key;
    }
    if let Some(font) = font {
        w.font = font;
    }
    if let Some(closing) = closing {
        w.closing = closing;
    }
    Ok(shown(account))
}

fn handwriting(s: &mut Session, v: &Value) -> CmdResult {
    p::only(v, &["account", "data", "drawn"])?;
    let drawn = p::str(v, "drawn").unwrap_or("").to_string();
    if drawn.chars().count() > 400 {
        return Err(bad("`drawn` is at most 400 characters"));
    }
    let picture = match v.get("data") {
        Some(Value::Null) => None,
        Some(Value::String(text)) => {
            let data = base64_decode(text)?;
            if picture_mime(&data) != Some("image/png") {
                return Err(bad("a handwritten signature is a PNG picture"));
            }
            if data.len() > MAX_PICTURE_BYTES {
                return Err(bad(format!("a handwritten signature is at most {} KB", MAX_PICTURE_BYTES / 1024)));
            }
            Some(HandPicture { data: Arc::new(data), drawn: drawn.clone() })
        }
        _ => return Err(bad("`data` is a base64 PNG, or null")),
    };
    let account = account_mut(s, v)?;
    account.writing.picture = picture;
    let (id, drawn) = (account.id, account.writing.picture.as_ref().map(|p| p.drawn.clone()));
    // (The fork.) A letter being written from it signs with the picture now drawn.
    super::compose_style::hand_drawn(s, id)?;
    Ok(json!({"account": id, "drawn": drawn}))
}

fn list(s: &mut Session, _: &Value) -> CmdResult {
    Ok(json!(s.styles.iter().map(|st| json!({"key": st.key, "name": st.name})).collect::<Vec<_>>()))
}
