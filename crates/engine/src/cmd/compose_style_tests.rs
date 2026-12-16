// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Laying a new message out in a writing style (`compose.style`).

use mailcraft_model::rich::Font;
use serde_json::{Value, json};

use crate::{BodyFormat, Session};

fn session() -> Session {
    Session::new(crate::sample::mailbox(1_791_993_600, 0))
}

fn account(s: &Session) -> u64 {
    s.mailbox.default_account().unwrap().id
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn plain(s: &Session) -> String {
    s.compose.as_ref().unwrap().body.plain()
}

fn letter_font() -> Option<Font> {
    Font::parse("Georgia, \"Times New Roman\", serif")
}

fn png() -> String {
    mailcraft_charset::base64::STANDARD.encode(b"\x89PNG\r\n\x1a\nIHDR....")
}

/// A new message to Maria, in Letter.
fn letter_to_maria(s: &mut Session) {
    let a = account(s);
    run(s, "mail.new", json!({"account": a, "to": "Maria Lopez <m@x.test>"}));
    run(s, "compose.style", json!({"value": "letter"}));
}

#[test]
fn letter_lays_out_a_new_message() {
    let mut s = session();
    letter_to_maria(&mut s);
    let text = plain(&s);
    assert!(text.starts_with("Dear Maria,\n\n"), "{text:?}");
    assert!(text.ends_with("\n\nKind regards,\nAvery Quinn"), "{text:?}");
    assert!(!text.contains("Lumen Studio"), "the account's signature gave way to the style's: {text:?}");
    let c = s.compose.as_ref().unwrap();
    assert_eq!(c.format, BodyFormat::Html);
    assert_eq!(c.style.as_ref().map(|st| st.key.as_str()), Some("letter"));
    let owner = c.body.text().paragraphs().iter().filter(|p| !p.signature).flat_map(|p| &p.runs).collect::<Vec<_>>();
    assert!(owner.iter().all(|r| r.style.font == letter_font() && r.style.size == Some(12)), "{owner:?}");
}

#[test]
fn none_takes_back_only_what_the_style_set() {
    let mut s = session();
    let a = account(&s);
    run(&mut s, "mail.new", json!({"account": a, "to": "Maria Lopez <m@x.test>"}));
    run(&mut s, "compose.type", json!({"text": "Mine "}));
    run(&mut s, "compose.select", json!({"from": 0, "to": 4}));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "compose.select", json!({"from": 5, "to": 5}));
    run(&mut s, "format.font", json!({"value": "Arial"}));
    run(&mut s, "compose.type", json!({"text": "words"}));
    let before = plain(&s);
    run(&mut s, "compose.style", json!({"value": "letter"}));
    run(&mut s, "compose.style", json!({"value": ""}));
    assert_eq!(plain(&s), before);
    let c = s.compose.as_ref().unwrap();
    assert!(c.style.is_none());
    let runs: Vec<_> = c.body.text().paragraphs().iter().filter(|p| !p.signature).flat_map(|p| p.runs.clone()).collect();
    assert!(runs.iter().any(|r| r.text.contains("Mine") && r.style.bold), "{runs:?}");
    assert!(runs.iter().any(|r| r.text.contains("words") && r.style.font == Font::parse("Arial")), "{runs:?}");
    assert!(runs.iter().all(|r| r.style.font != letter_font() && r.style.size.is_none()), "{runs:?}");
    assert!(before.ends_with("Avery Quinn\nLumen Studio"));
}

#[test]
fn the_greeting_follows_to_until_edited() {
    let mut s = session();
    letter_to_maria(&mut s);
    run(&mut s, "compose.set", json!({"to": "Maria Lopez <m@x.test>; John Smith <j@x.test>"}));
    assert!(plain(&s).starts_with("Dear Maria and John,\n"), "{:?}", plain(&s));
    run(&mut s, "compose.set", json!({"to": "a@x.test; b@x.test; c@x.test"}));
    assert!(plain(&s).starts_with("Dear all,\n"), "{:?}", plain(&s));
}

#[test]
fn an_edited_greeting_stops_following_to() {
    let mut s = session();
    letter_to_maria(&mut s);
    run(&mut s, "compose.select", json!({"from": 5, "to": 10}));
    run(&mut s, "compose.type", json!({"text": "Ms Lopez"}));
    assert!(plain(&s).starts_with("Dear Ms Lopez,\n"), "{:?}", plain(&s));
    run(&mut s, "compose.set", json!({"to": "John Smith <j@x.test>"}));
    assert!(plain(&s).starts_with("Dear Ms Lopez,\n"), "{:?}", plain(&s));
    // None leaves the owner's greeting too.
    run(&mut s, "compose.style", json!({"value": ""}));
    assert!(plain(&s).starts_with("Dear Ms Lopez,\n"), "{:?}", plain(&s));
}

#[test]
fn a_style_without_a_picture_still_signs() {
    let mut s = session();
    letter_to_maria(&mut s);
    let c = s.compose.as_ref().unwrap();
    assert!(c.body.text().pictures().is_empty());
    assert!(c.signature.as_ref().is_some_and(|sig| sig.pictures.is_empty()));
    assert!(plain(&s).ends_with("Kind regards,\nAvery Quinn"));
}

#[test]
fn the_handwritten_picture_signs_between_closing_and_name() {
    let mut s = session();
    let a = account(&s);
    run(&mut s, "account.handwriting", json!({"account": a, "data": png(), "drawn": "Ink Free\nAvery Quinn"}));
    run(&mut s, "account.writingStyle", json!({"account": a, "closing": "Yours sincerely,"}));
    letter_to_maria(&mut s);
    let c = s.compose.as_ref().unwrap();
    let sig = c.signature.as_ref().unwrap();
    assert_eq!(sig.pictures.len(), 1);
    assert_eq!(sig.pictures[0].width, Some(200));
    let texts: Vec<String> = c.body.text().paragraphs().iter().filter(|p| p.signature).map(|p| p.text()).collect();
    assert_eq!(texts.first().map(String::as_str), Some("Yours sincerely,"));
    // (The fork, owner 2026-12-15: "I don't think the signature should write my name twice".)
    // Signed by hand once; the name is the picture's text, not a line under it.
    assert!(!texts.iter().any(|t| t == "Avery Quinn"), "{texts:?}");
    assert_eq!(sig.pictures[0].alt, "Avery Quinn");
    assert_eq!(c.body.text().pictures().len(), 1);
}

/// (The fork, owner 2026-12-15: "detect if I already have a header and tail in place and adapt
/// them instead of repeating them".)
#[test]
fn his_own_greeting_and_sign_off_are_used_not_repeated() {
    let mut s = session();
    let a = account(&s);
    run(&mut s, "mail.new", json!({"account": a, "to": "Maria Lopez <m@x.test>"}));
    run(&mut s, "compose.type", json!({"text": "Hi Maria,\n\nThe plans are attached.\n\nBest,\nAvery"}));
    let before = plain(&s);
    run(&mut s, "compose.style", json!({"value": "letter"}));
    let text = plain(&s);
    assert!(text.starts_with("Hi Maria,\n\nThe plans are attached."), "{text:?}");
    assert!(!text.contains("Dear") && !text.contains("Kind regards") && !text.contains("Avery\n"), "{text:?}");
    assert_eq!(text.matches("Best,").count(), 1, "{text:?}");
    assert!(text.ends_with("Best,\nAvery Quinn"), "{text:?}");
    // None puts back exactly what he typed.
    run(&mut s, "compose.style", json!({"value": ""}));
    assert_eq!(plain(&s), before);
}

#[test]
fn a_last_line_under_his_sign_off_that_is_not_his_name_stays() {
    // (The fork, audit 2026-12-16.)
    let mut s = session();
    let a = account(&s);
    run(&mut s, "mail.new", json!({"account": a, "to": "Maria Lopez <m@x.test>"}));
    run(&mut s, "compose.type", json!({"text": "Please confirm\n\nThanks,\nCall me tomorrow"}));
    run(&mut s, "compose.style", json!({"value": "letter"}));
    assert!(plain(&s).contains("Call me tomorrow"), "{:?}", plain(&s));
}

#[test]
fn the_picture_drawn_later_takes_the_typed_names_place() {
    let mut s = session();
    let a = account(&s);
    letter_to_maria(&mut s);
    assert!(plain(&s).ends_with("Kind regards,\nAvery Quinn"));
    run(&mut s, "account.handwriting", json!({"account": a, "data": png(), "drawn": "Ink Free\nAvery Quinn"}));
    let c = s.compose.as_ref().unwrap();
    assert_eq!(c.signature.as_ref().map(|sig| sig.pictures.len()), Some(1));
    let texts: Vec<String> = c.body.text().paragraphs().iter().filter(|p| p.signature).map(|p| p.text()).collect();
    assert!(!texts.iter().any(|t| t == "Avery Quinn"), "{texts:?}");
}

#[test]
fn a_letter_goes_out_on_its_sheet_and_its_draft_opens_without_it() {
    let mut s = session();
    let a = account(&s);
    let email = s.mailbox.account(a).unwrap().email.clone();
    letter_to_maria(&mut s);
    run(&mut s, "compose.type", json!({"text": "Hello"}));
    let m = crate::cmd::compose::preview(&s).unwrap();
    let html = m.body.html.as_deref().unwrap();
    for part in ["max-width:640px", "#FFFDF8", "line-height:1.5", email.as_str(), mailcraft_mime_model::rich::LETTER_BODY_START] {
        assert!(html.contains(part), "{part} in {html}");
    }
    let draft = run(&mut s, "compose.saveDraft", json!({}))["draft"].as_u64().unwrap();
    run(&mut s, "compose.close", json!({}));
    run(&mut s, "mail.editDraft", json!({"id": draft}));
    let text = plain(&s);
    assert!(text.starts_with("Dear Maria,") && !text.contains(&email), "{text:?}");
    assert!(s.compose.as_ref().unwrap().style.as_ref().is_some_and(|st| st.sheet.is_some()));
}

#[test]
fn replies_and_forwards_start_with_none_and_refuse_a_style() {
    let mut s = session();
    let a = account(&s);
    run(&mut s, "account.writingStyle", json!({"account": a, "newMail": "letter"}));
    let id = s.mailbox.messages.values().find(|m| m.account == a).unwrap().id;
    for cmd in ["mail.reply", "mail.forward"] {
        run(&mut s, cmd, json!({"id": id}));
        assert!(s.compose.as_ref().unwrap().style.is_none(), "{cmd}");
        assert!(s.run("compose.style", &json!({"value": "letter"})).is_err(), "{cmd}");
        run(&mut s, "compose.discard", json!({}));
    }
}

#[test]
fn the_accounts_default_style_starts_new_mail() {
    let mut s = session();
    let a = account(&s);
    run(&mut s, "mail.new", json!({"account": a}));
    assert!(s.compose.as_ref().unwrap().style.is_none(), "off by default");
    run(&mut s, "compose.discard", json!({}));
    run(&mut s, "account.writingStyle", json!({"account": a, "newMail": "letter"}));
    run(&mut s, "mail.new", json!({"account": a, "to": "Ann Lee <ann@x.test>"}));
    let c = s.compose.as_ref().unwrap();
    assert_eq!(c.style.as_ref().map(|st| st.key.as_str()), Some("letter"));
    assert!(plain(&s).starts_with("Dear Ann,\n"));
    assert!(!c.body.can_undo(), "how it starts is not a step to undo");
}

#[test]
fn a_reopened_draft_keeps_its_style_and_none_still_works() {
    let mut s = session();
    letter_to_maria(&mut s);
    run(&mut s, "compose.type", json!({"text": "Hello"}));
    let draft = run(&mut s, "compose.saveDraft", json!({}))["draft"].as_u64().unwrap();
    assert_eq!(s.mailbox.message(draft).unwrap().writing_style, "letter");
    run(&mut s, "compose.close", json!({}));
    run(&mut s, "mail.editDraft", json!({"id": draft}));
    let c = s.compose.as_ref().unwrap();
    assert_eq!(c.style.as_ref().map(|st| (st.key.as_str(), st.follows_to)), Some(("letter", false)));
    run(&mut s, "compose.style", json!({"value": ""}));
    let text = plain(&s);
    assert!(!text.contains("Kind regards,"), "{text:?}");
    assert!(!text.starts_with("Dear Maria,"), "{text:?}");
    assert!(text.contains("Hello"), "{text:?}");
}

#[test]
fn none_on_a_reopened_draft_keeps_a_first_line_he_wrote_instead_of_the_greeting() {
    let mut s = session();
    letter_to_maria(&mut s);
    run(&mut s, "compose.select", json!({"from": 0, "to": "Dear Maria,".len()}));
    run(&mut s, "compose.type", json!({"text": "Hi Maria!"}));
    assert!(
        plain(&s).starts_with(
            "Hi Maria!
"
        ),
        "{:?}",
        plain(&s)
    );
    let draft = run(&mut s, "compose.saveDraft", json!({}))["draft"].as_u64().unwrap();
    run(&mut s, "compose.close", json!({}));
    run(&mut s, "mail.editDraft", json!({"id": draft}));
    run(&mut s, "compose.style", json!({"value": ""}));
    let text = plain(&s);
    assert!(text.starts_with("Hi Maria!"), "{text:?}");
    assert!(!text.contains("Kind regards,"), "{text:?}");
}

#[test]
fn what_is_typed_after_a_style_goes_under_the_greeting() {
    let mut s = session();
    letter_to_maria(&mut s);
    run(&mut s, "compose.type", json!({"text": "Hi"}));
    assert!(
        plain(&s).starts_with(
            "Dear Maria,

Hi"
        ),
        "{:?}",
        plain(&s)
    );
    run(&mut s, "compose.set", json!({"to": "Maria Lopez <m@x.test>; John Smith <j@x.test>"}));
    run(&mut s, "compose.type", json!({"text": " there"}));
    assert!(
        plain(&s).starts_with(
            "Dear Maria and John,

Hi there"
        ),
        "{:?}",
        plain(&s)
    );
}

#[test]
fn applying_twice_is_one_application() {
    let mut s = session();
    letter_to_maria(&mut s);
    let once = plain(&s);
    run(&mut s, "compose.style", json!({"value": "letter"}));
    assert_eq!(plain(&s), once);
    assert_eq!(once.matches("Dear Maria,").count(), 1);
    assert_eq!(once.matches("Kind regards,").count(), 1);
}

#[test]
fn what_is_sent_is_what_the_editor_holds() {
    let mut s = session();
    let a = account(&s);
    run(&mut s, "account.handwriting", json!({"account": a, "data": png(), "drawn": "Ink Free\nAvery Quinn"}));
    letter_to_maria(&mut s);
    let m = crate::cmd::compose::preview(&s).unwrap();
    let html = m.body.html.as_deref().unwrap();
    for part in ["Dear Maria,", "Georgia", "Kind regards,", "<img", "Avery Quinn"] {
        assert!(html.contains(part), "{part} in {html}");
    }
    assert!(m.body.text.contains("Kind regards,\nAvery Quinn") || m.body.text.contains("Kind regards,\n\nAvery Quinn"), "{:?}", m.body.text);
    assert!(!m.body.text.contains('['), "no picture alt in plain text: {:?}", m.body.text);
    assert_eq!(m.writing_style, "letter");
}

#[test]
fn a_style_file_lays_out_as_letter_does() {
    let mut s = session();
    s.set_styles(&[(
        "memo".into(),
        "name = \"Memo\"\nbodyFont = \"Arial\"\nbodySize = 11\ngreeting = \"Hi {first_name},\"\nhandwritten = false".into(),
    )]);
    let a = account(&s);
    run(&mut s, "mail.new", json!({"account": a, "to": "Maria Lopez <m@x.test>"}));
    run(&mut s, "compose.style", json!({"value": "memo"}));
    assert!(plain(&s).starts_with("Hi Maria,\n"));
    // Switching styles takes the first off.
    run(&mut s, "compose.style", json!({"value": "letter"}));
    assert!(plain(&s).starts_with("Dear Maria,\n") && !plain(&s).contains("Hi Maria,"), "{:?}", plain(&s));
}
