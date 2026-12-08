// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Writing styles an account prefers (`account.writingStyle`, `account.handwriting`) and the
//! styles there are (`styles.list`).

use mailcraft_model::signature::MAX_PICTURE_BYTES;
use serde_json::{Value, json};

use crate::Session;
use crate::agent::{self, Verdict};

fn session() -> Session {
    Session::new(crate::sample::mailbox(1_791_993_600, 0))
}

fn account(s: &Session) -> u64 {
    s.mailbox.default_account().unwrap().id
}

fn png(len: usize) -> String {
    let mut bytes = b"\x89PNG\r\n\x1a\nIHDR".to_vec();
    bytes.resize(len.max(bytes.len()), 0);
    mailcraft_charset::base64::STANDARD.encode(bytes)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

#[test]
fn writing_style_is_set_and_checked() {
    let mut s = session();
    let a = account(&s);
    let set = run(&mut s, "account.writingStyle", json!({"account": a, "newMail": "letter", "font": "Ink Free", "closing": "Yours sincerely,"}));
    assert_eq!(
        (set["newMail"].as_str(), set["font"].as_str(), set["closing"].as_str()),
        (Some("letter"), Some("Ink Free"), Some("Yours sincerely,"))
    );
    assert_eq!(s.mailbox.account(a).unwrap().writing.closing(), "Yours sincerely,");
    // Unknown style, a closing too long or on two lines: refused, nothing changes.
    assert!(s.run("account.writingStyle", &json!({"account": a, "newMail": "memo"})).is_err());
    assert!(s.run("account.writingStyle", &json!({"account": a, "closing": "x".repeat(61)})).is_err());
    assert!(s.run("account.writingStyle", &json!({"account": a, "closing": "Yours,\nMe"})).is_err());
    assert_eq!(s.mailbox.account(a).unwrap().writing.new_mail, "letter");
    // "" resets.
    run(&mut s, "account.writingStyle", json!({"account": a, "newMail": "", "font": "", "closing": ""}));
    assert!(s.mailbox.account(a).unwrap().writing.is_default());
}

#[test]
fn a_handwriting_picture_must_be_a_small_png() {
    let mut s = session();
    let a = account(&s);
    let jpeg = mailcraft_charset::base64::STANDARD.encode(b"\xff\xd8\xff\xe0rest");
    assert!(s.run("account.handwriting", &json!({"account": a, "data": jpeg, "drawn": "Ink Free\nA"})).is_err());
    assert!(s.run("account.handwriting", &json!({"account": a, "data": png(MAX_PICTURE_BYTES + 1), "drawn": "Ink Free\nA"})).is_err());
    assert!(s.mailbox.account(a).unwrap().writing.picture.is_none());
    let set = run(&mut s, "account.handwriting", json!({"account": a, "data": png(64), "drawn": "Ink Free\nA"}));
    assert_eq!(set["drawn"], json!("Ink Free\nA"));
    assert_eq!(s.mailbox.account(a).unwrap().writing.picture.as_ref().unwrap().data.len(), 64);
    run(&mut s, "account.handwriting", json!({"account": a, "data": null, "drawn": ""}));
    assert!(s.mailbox.account(a).unwrap().writing.picture.is_none());
}

#[test]
fn styles_list_has_letter_and_files() {
    let mut s = session();
    assert_eq!(run(&mut s, "styles.list", json!({})), json!([{"key": "letter", "name": "Letter"}]));
    s.set_styles(&[("memo".into(), "name = \"Memo\"".into()), ("broken".into(), "name =".into())]);
    assert_eq!(run(&mut s, "styles.list", json!({})), json!([{"key": "letter", "name": "Letter"}, {"key": "memo", "name": "Memo"}]));
    let a = account(&s);
    run(&mut s, "account.writingStyle", json!({"account": a, "newMail": "memo"}));
}

#[test]
fn an_agent_may_set_writing_preferences_without_asking() {
    let s = session();
    let a = account(&s);
    for (id, params) in [
        ("account.writingStyle", json!({"account": a, "newMail": "letter"})),
        ("account.handwriting", json!({"account": a, "data": null, "drawn": ""})),
        ("styles.list", json!({})),
    ] {
        assert_eq!(agent::check(&s, id, &params, &[]), Verdict::Run, "{id}");
    }
}
