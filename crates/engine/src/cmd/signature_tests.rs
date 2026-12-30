// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Signatures through commands (R4.5.1): rich text, pictures, the two defaults, and mailboxes
//! from before there were any of these.

use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::{Session, sample};

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn png() -> String {
    mailcraft_charset::base64::STANDARD.encode(b"\x89PNG\r\n\x1a\nIHDR....")
}

#[test]
fn embedded_html_signature_keeps_its_style_and_picture_in_drafts_and_sent_mail() {
    let mut s = session();
    let html = format!(
        "<p style=\"line-height:1.2;margin-top:0pt\"><span style=\"font-family:Verdana;color:#35559A;font-size:11.333333px;font-weight:700\">Avery Quinn</span></p>\
         <p><img src=\"data:image/png;base64,{}\" width=\"179\" height=\"38\"></p>\
         <p><a href=\"https://lumen.example\">Lumen Studio</a></p>",
        png()
    );
    run(&mut s, "signature.html", json!({"name": "Standard", "html": html}));
    run(&mut s, "mail.new", json!({"to": "maya@lumen.example", "body": "Hello"}));
    run(&mut s, "compose.formatHtml", json!({}));
    run(&mut s, "compose.saveDraft", json!({}));
    let draft = s.compose.as_ref().unwrap().draft.unwrap();
    let m = s.mailbox.message(draft).unwrap();
    let draft_html = m.body.html.as_ref().unwrap();
    for kept in [
        "font-family:Verdana",
        "color:#35559A",
        "font-size:11.333333px",
        "font-weight:700",
        "line-height:1.2",
        "https://lumen.example",
        "width=\"179\"",
        "height=\"38\"",
    ] {
        assert!(draft_html.contains(kept), "{kept} missing from {draft_html}");
    }
    assert!(!draft_html.contains("data:"));
    assert_eq!(m.attachments.len(), 1);
    let picture = &m.attachments[0];
    assert!(picture.inline && picture.mime == "image/png");
    assert_eq!(picture.data.as_slice(), b"\x89PNG\r\n\x1a\nIHDR....");
    assert!(draft_html.contains(&format!("src=\"cid:{}\"", picture.content_id)));
    let draft_cid = picture.content_id.clone();
    let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
    let m = s.mailbox.message(id).unwrap();
    assert_eq!(m.attachments.len(), 1);
    assert!(m.body.html.as_ref().unwrap().contains(&format!("src=\"cid:{}\"", m.attachments[0].content_id)));
    assert_ne!(m.attachments[0].content_id, draft_cid);
    assert!(m.body.text.contains("Avery Quinn"));
    let wire = mailcraft_mime_model::write(m, &mailcraft_mime_model::WriteOptions::default());
    assert!(String::from_utf8_lossy(&wire).contains("Content-Type: multipart/related;"));
    let received = mailcraft_mime::parse(&wire);
    assert_eq!(received.attachments.len(), 1);
    assert_eq!(received.attachments[0].data, m.attachments[0].data);
    assert!(received.attachments[0].inline);
    assert!(received.body.html.as_ref().unwrap().contains(&format!("src=\"cid:{}\"", received.attachments[0].content_id)));
}

#[test]
fn embedded_html_signature_adds_no_picture_to_plain_text_or_an_edited_copy() {
    for plain in [true, false] {
        let mut s = session();
        run(
            &mut s,
            "signature.html",
            json!({"name": "Standard", "html": format!("<p>Avery Quinn</p><img src=\"data:image/png;base64,{}\">", png())}),
        );
        run(&mut s, "mail.new", json!({"to": "maya@lumen.example", "body": "Hello"}));
        run(&mut s, if plain { "compose.formatPlain" } else { "compose.formatHtml" }, json!({}));
        if !plain {
            run(&mut s, "compose.signatureAsText", json!({"value": true}));
        }
        let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
        let m = s.mailbox.message(id).unwrap();
        assert!(m.attachments.is_empty());
        assert!(m.body.text.contains("Avery Quinn"));
    }
}

#[test]
fn image_only_signature_alt_survives_plain_draft_reopening_and_sending() {
    let mut s = session();
    run(
        &mut s,
        "signature.html",
        json!({"name": "Standard", "html": format!("<html><body><img src=\"data:image/png;base64,{}\" alt=\"Synthetic studio logo\"></body></html>", png())}),
    );
    let fallback = s.mailbox.signature("Standard").unwrap().plain();
    assert_eq!(fallback, "[Synthetic studio logo]");
    run(&mut s, "mail.new", json!({"to": "recipient@example.org", "body": "Hello"}));
    run(&mut s, "compose.formatPlain", json!({}));
    run(&mut s, "compose.saveDraft", json!({}));
    let draft = s.compose.as_ref().unwrap().draft.unwrap();
    for _ in 0..2 {
        run(&mut s, "compose.close", json!({}));
        run(&mut s, "mail.editDraft", json!({"id": draft}));
        let c = s.compose.as_ref().unwrap();
        assert_eq!(c.format, crate::BodyFormat::Plain);
        assert_eq!(c.signature.as_ref().unwrap().text.to_plain(), fallback);
        assert!(c.body.plain().contains(&fallback));
        run(&mut s, "compose.saveDraft", json!({}));
        let m = s.mailbox.message(draft).unwrap();
        assert!(m.body.text.contains(&fallback));
        assert_eq!(m.attachments.len(), 1);
        assert!(m.body.html.as_ref().unwrap().contains("alt=\"Synthetic studio logo\""));
    }
    let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
    let m = s.mailbox.message(id).unwrap();
    assert!(m.body.text.contains(&fallback));
    assert!(m.body.html.is_none() && m.attachments.is_empty());
}

#[test]
fn draft_signature_markers_cannot_expose_hidden_content() {
    for (open, close) in [("<div hidden>", "</div>"), ("<template>", "</template>"), ("<script>", "</script>")] {
        let mut s = session();
        run(&mut s, "mail.new", json!({"to": "recipient@example.org", "body": "Visible message"}));
        run(&mut s, "compose.saveDraft", json!({}));
        let id = s.compose.as_ref().unwrap().draft.unwrap();
        run(&mut s, "compose.close", json!({}));
        let m = s.mailbox.message_mut(id).unwrap();
        m.body.html = Some(format!(
            "<html><body><p>Visible message</p>{open}<!--mailcraft-signature--><p>Hidden signature</p><!--/mailcraft-signature-->{close}</body></html>"
        ));
        // Known as the signature, so that only its being hidden speaks against it.
        m.signature = Some(Box::new(mailcraft_model::KeptSignature { html: "<p>Hidden signature</p>".into(), at: 0 }));
        run(&mut s, "mail.editDraft", json!({"id": id}));
        assert!(s.compose.as_ref().unwrap().body.plain().contains("Visible message"));
        assert!(!s.compose.as_ref().unwrap().body.plain().contains("Hidden signature"));
        run(&mut s, "compose.saveDraft", json!({}));
        assert!(!s.mailbox.message(id).unwrap().body.html.as_ref().unwrap().contains("Hidden signature"));
    }
}

#[test]
fn truncated_draft_signature_keeps_its_picture_as_a_file() {
    for remaining in [1, 4] {
        let part = signature_part("logo@draft.example", b"one");
        let before = format!("<p>{}</p>", "x".repeat(mailcraft_model::rich::MAX_CHARS - remaining));
        let (mut s, draft) = marked_signature_draft(&before, "<p>Bounded signature</p><img src=\"cid:logo@draft.example\">", vec![part.clone()]);
        run(&mut s, "mail.editDraft", json!({"id": draft}));
        let c = s.compose.as_ref().unwrap();
        assert!(c.signature.is_none());
        assert_eq!(c.attachments, vec![part.clone()]);
        run(&mut s, "compose.saveDraft", json!({}));
        assert_eq!(s.mailbox.message(draft).unwrap().attachments, vec![part]);
    }
}

#[test]
fn signature_cid_renaming_keeps_exact_and_encoded_matches_distinct() {
    let first = signature_part("Logo@draft.example", b"one");
    let second = signature_part("logo@draft.example", b"two");
    let html = "<p>Signature</p><img src=\"cid:Logo@draft.example\"><img src=\"cid:logo@draft.example\">\
                <img src=\"cid:%4Cogo@draft.example\"><img src=\"CID:LOGO@draft.example\">";
    let (mut s, draft) = marked_signature_draft("<p>Message</p>", html, vec![first.clone(), second.clone()]);
    for _ in 0..2 {
        run(&mut s, "mail.editDraft", json!({"id": draft}));
        run(&mut s, "compose.saveDraft", json!({}));
        let m = s.mailbox.message(draft).unwrap();
        assert_eq!(m.attachments.len(), 2);
        assert_ne!(m.attachments[0].content_id.to_ascii_lowercase(), m.attachments[1].content_id.to_ascii_lowercase());
        let blocks = mailcraft_html::parse_text(m.body.html.as_ref().unwrap());
        let parts = mailcraft_model::shown::PartIndex::new(&m.attachments);
        let drawn: Vec<_> = mailcraft_html::images(&blocks)
            .into_iter()
            .filter_map(|b| match &b.kind {
                mailcraft_html::BlockKind::Image { src, .. } => Some(parts.find(src).unwrap().1.data.as_slice()),
                _ => None,
            })
            .collect();
        assert_eq!(drawn, vec![first.data.as_slice(), second.data.as_slice(), first.data.as_slice(), first.data.as_slice()]);
        run(&mut s, "compose.close", json!({}));
    }
}

#[test]
fn repeated_signature_sources_are_remapped_together_on_a_collision() {
    let part = signature_part("logo@draft.example", b"one");
    // Separate storage with the same CID leaves a second file outside the restored snapshot.
    let other = signature_part("logo@draft.example", b"two");
    let count = 10_000;
    let html = format!("<p>Signature</p>{}", "<img src=\"cid:logo@draft.example\">".repeat(count));
    let (mut s, draft) = marked_signature_draft("<p>Message</p>", &html, vec![part.clone(), other.clone()]);
    run(&mut s, "mail.editDraft", json!({"id": draft}));
    run(&mut s, "compose.saveDraft", json!({}));
    let m = s.mailbox.message(draft).unwrap();
    assert_eq!(m.attachments.len(), 2);
    assert!(m.attachments.contains(&other));
    let remapped = m.attachments.iter().find(|p| p.data == part.data).unwrap();
    assert_ne!(remapped.content_id, part.content_id);
    let html = m.body.html.as_ref().unwrap();
    assert_eq!(html.matches(&format!("src=\"cid:{}\"", remapped.content_id)).count(), count);
    assert!(!html.contains("src=\"cid:logo@draft.example\""));
}

#[test]
fn many_signature_cid_spellings_are_remapped_in_one_save_and_send() {
    let part = signature_part("picture@draft.example", b"one");
    let other = signature_part("picture@draft.example", b"two");
    let count = 10_000;
    let mut html = String::from("<p>Signature</p>");
    let mut spellings = std::collections::HashSet::new();
    for n in 0..count {
        let mut src = String::from("cid:");
        for (i, c) in "picture".bytes().enumerate() {
            let c = if n & (1 << (i * 2)) == 0 { c } else { c.to_ascii_uppercase() };
            if n & (2 << (i * 2)) == 0 {
                src.push(char::from(c));
            } else {
                src.push_str(&format!("%{c:02X}"));
            }
        }
        src.push_str("@draft.example");
        html.push_str(&format!("<img alt=\"Synthetic logo\" src=\"{src}\" width=\"16\">"));
        spellings.insert(src);
    }
    assert_eq!(spellings.len(), count);
    let (mut s, draft) = marked_signature_draft("<p>Message</p>", &html, vec![part.clone(), other.clone()]);
    run(&mut s, "mail.editDraft", json!({"id": draft}));
    assert_eq!(s.compose.as_ref().unwrap().signature.as_ref().unwrap().parts.len(), 1);
    for send in [false, true] {
        let result = run(&mut s, if send { "compose.send" } else { "compose.saveDraft" }, json!({}));
        let id = if send { result["id"].as_u64().unwrap() } else { draft };
        let m = s.mailbox.message(id).unwrap();
        assert_eq!(m.attachments.len(), 2);
        assert!(m.attachments.contains(&other));
        let remapped = m.attachments.iter().find(|p| p.data == part.data).unwrap();
        assert_ne!(remapped.content_id, part.content_id);
        let html = m.body.html.as_ref().unwrap();
        assert_eq!(html.matches(&format!("src=\"cid:{}\"", remapped.content_id)).count(), count);
        assert_eq!(html.matches("alt=\"Synthetic logo\"").count(), count);
        assert_eq!(html.matches("width=\"16\"").count(), count);
    }
}

#[test]
fn signature_source_rewrite_preserves_other_attributes_and_text() {
    let source = "cid:logo&amp;mark@draft.example";
    let html = format!(
        "<p>src=\"{source}\" &lt;img src=\"{source}\"&gt;</p>\
         <a href=\"{source}\">Link</a><img alt=\"src=&quot;{source}&quot;\" src=\"{source}\" width=\"16\">\
         <img src=\"cid:other@draft.example\" alt=\"Other\">"
    );
    let replacements = std::collections::HashMap::from([(source.to_string(), "cid:new@draft.example".to_string())]);
    let result = super::compose::remap_signature_sources(&html, &replacements);
    assert_eq!(result, html.replace(&format!(" src=\"{source}\" width"), " src=\"cid:new@draft.example\" width"));
}

fn signature_part(cid: &str, suffix: &[u8]) -> mailcraft_model::Attachment {
    let mut bytes = b"\x89PNG\r\n\x1a\nIHDR....".to_vec();
    bytes.extend_from_slice(suffix);
    mailcraft_model::Attachment { content_id: cid.to_string(), inline: true, ..mailcraft_model::Attachment::new("synthetic.png", "image/png", bytes) }
}

fn marked_signature_draft(before: &str, signature: &str, parts: Vec<mailcraft_model::Attachment>) -> (Session, u64) {
    let mut s = session();
    run(&mut s, "mail.new", json!({"to": "recipient@example.org", "body": "Message"}));
    run(&mut s, "compose.formatHtml", json!({}));
    run(&mut s, "compose.saveDraft", json!({}));
    let draft = s.compose.as_ref().unwrap().draft.unwrap();
    run(&mut s, "compose.close", json!({}));
    let m = s.mailbox.message_mut(draft).unwrap();
    m.body.html = Some(format!("<html><body>{before}<!--mailcraft-signature-->{signature}<!--/mailcraft-signature--></body></html>"));
    m.attachments = parts;
    // The signature it was written with, so that what stands there is known for it.
    m.signature = Some(Box::new(mailcraft_model::KeptSignature { html: signature.into(), at: 0 }));
    (s, draft)
}

#[test]
fn reopened_draft_signature_parts_over_the_caps_fall_back_without_a_big_part() {
    let small = b"\x89PNG\r\n\x1a\nIHDR....".to_vec();
    let mut big = small.clone();
    big.resize(mailcraft_html::MAX_DATA_PICTURE_BYTES.saturating_add(1), 0);
    let too_many = mailcraft_html::MAX_DATA_PICTURES.saturating_add(1);
    // (parts, whether they are restored as the signature's own): two small ones are, as a control.
    for (parts, restored) in [(vec![small.clone(); 2], true), (vec![small; too_many], false), (vec![big], false)] {
        let mut s = session();
        run(&mut s, "mail.new", json!({"to": "recipient@example.org", "body": "Visible message"}));
        run(&mut s, "compose.formatHtml", json!({}));
        run(&mut s, "compose.saveDraft", json!({}));
        let id = s.compose.as_ref().unwrap().draft.unwrap();
        run(&mut s, "compose.close", json!({}));
        let m = s.mailbox.message_mut(id).unwrap();
        let mut imgs = String::new();
        let count = parts.len();
        for (n, data) in parts.into_iter().enumerate() {
            let cid = format!("sig-{}@draft.example", n + 1);
            imgs.push_str(&format!("<img src=\"cid:{cid}\">"));
            m.attachments.push(mailcraft_model::Attachment {
                content_id: cid,
                inline: true,
                ..mailcraft_model::Attachment::new(format!("signature-{n}.png"), "image/png", data)
            });
        }
        m.body.html = Some(format!(
            "<html><body><p>Visible message</p><!--mailcraft-signature--><p>Avery Quinn</p>{imgs}<!--/mailcraft-signature--></body></html>"
        ));
        m.signature = Some(Box::new(mailcraft_model::KeptSignature { html: format!("<p>Avery Quinn</p>{imgs}"), at: 0 }));
        run(&mut s, "mail.editDraft", json!({"id": id}));
        let c = s.compose.as_ref().unwrap();
        let kept = c.signature.as_ref().map_or(0, |sig| sig.parts.len());
        assert_eq!(kept, if restored { count } else { 0 });
        assert!(c.signature.iter().flat_map(|sig| &sig.parts).all(|p| p.data.len() <= mailcraft_html::MAX_DATA_PICTURE_BYTES));
        assert!(c.pictures.iter().all(|p| p.data.len() <= mailcraft_model::pictures::MAX_PICTURE_BYTES));
        // Refused as the signature's own, they stay the draft's files or, as any part the text
        // shows (#2579), come back as pictures of the text: nothing is lost.
        assert_eq!(c.attachments.len() + c.pictures.len(), if restored { 0 } else { count });
        assert!(c.body.plain().contains("Visible message"));
        run(&mut s, "compose.saveDraft", json!({}));
    }
}

fn account(s: &Session) -> u64 {
    s.mailbox.default_account().unwrap().id
}

#[test]
fn an_account_has_one_signature_for_new_mail_and_one_for_replies() {
    let mut s = session();
    let a = account(&s);
    // The sample's account is from before there were two: it has "Standard" for both.
    let acct = s.mailbox.account(a).unwrap();
    assert_eq!((acct.signature.as_str(), acct.reply_signature()), ("Standard", "Standard"));
    run(&mut s, "signature.set", json!({"name": "Short", "text": "Avery"}));
    let r = run(&mut s, "signature.defaults", json!({"account": a, "reply": "short"}));
    assert_eq!((r["new"].as_str(), r["reply"].as_str()), (Some("Standard"), Some("Short")));
    // New gets the long one, a reply the short one.
    run(&mut s, "mail.new", json!({"account": a}));
    assert!(s.compose.as_ref().unwrap().body.plain().ends_with("Avery Quinn\nLumen Studio"));
    run(&mut s, "compose.discard", json!({}));
    let id = s.mailbox.messages.values().find(|m| m.account == a).unwrap().id;
    run(&mut s, "mail.select", json!({"id": id}));
    run(&mut s, "mail.reply", json!({}));
    let body = s.compose.as_ref().unwrap().body.plain();
    assert!(body.starts_with("\n\nAvery") && !body.contains("Lumen Studio\n\n"), "{body:?}");
    run(&mut s, "compose.discard", json!({}));
    // None for replies; changing the new one leaves replies alone.
    run(&mut s, "signature.defaults", json!({"account": a, "reply": ""}));
    run(&mut s, "signature.defaults", json!({"account": a, "new": "Short"}));
    let acct = s.mailbox.account(a).unwrap();
    assert_eq!((acct.signature.as_str(), acct.reply_signature()), ("Short", ""));
    assert!(s.run("signature.defaults", &json!({"account": a, "new": "Nope"})).is_err());
    // Renaming follows into the accounts; removing leaves them none.
    run(&mut s, "signature.rename", json!({"name": "short", "to": "Brief"}));
    assert_eq!(s.mailbox.account(a).unwrap().signature, "Brief");
    assert!(s.run("signature.rename", &json!({"name": "Brief", "to": "standard"})).is_err());
    run(&mut s, "signature.remove", json!({"name": "Brief"}));
    let acct = s.mailbox.account(a).unwrap();
    assert_eq!((acct.signature.as_str(), acct.reply_signature()), ("", ""));
}

#[test]
fn a_signature_takes_rich_text_pasted_html_and_pictures_within_the_caps() {
    let mut s = session();
    run(
        &mut s,
        "signature.set",
        json!({"name": "Work", "html": "<p><b style=\"color:#1F6FEB\">Avery Quinn</b><br><img src=\"https://example.org/logo.png\">Lumen</p>"}),
    );
    let sig = s.mailbox.signature("work").unwrap();
    // The web picture in the paste is not taken; the colour and the bold are.
    assert_eq!((sig.plain().as_str(), sig.pictures().len()), ("Avery Quinn\nLumen", 0));
    assert_eq!(sig.body().style_at(2).color.as_deref(), Some("#1f6feb"));
    let r = run(&mut s, "signature.picture.add", json!({"name": "Work", "data": png(), "file": "lumen-logo.png"}));
    let id = r["id"].as_u64().unwrap();
    assert_eq!(r["heavy"], false);
    run(&mut s, "signature.picture.set", json!({"name": "Work", "id": id, "width": 120, "alt": "Lumen Studio"}));
    run(&mut s, "signature.layout", json!({"name": "Work", "value": "pictureLeft"}));
    let sig = s.mailbox.signature("Work").unwrap();
    assert_eq!(sig.plain(), "[Lumen Studio]Avery Quinn\nLumen");
    assert_eq!(sig.picture(u32::try_from(id).unwrap()).unwrap().width, Some(120));
    // Not a picture, a web address, and a picture that isn't there.
    let junk = { mailcraft_charset::base64::STANDARD.encode(b"<html>") };
    assert!(s.run("signature.picture.add", &json!({"name": "Work", "data": junk})).unwrap_err().to_string().contains("PNG, JPEG or GIF"));
    assert!(
        s.run("signature.picture.add", &json!({"name": "Work", "path": "https://example.org/logo.png"}))
            .unwrap_err()
            .to_string()
            .contains("not downloaded")
    );
    assert!(s.run("signature.picture.set", &json!({"name": "Work", "id": 99, "width": 10})).is_err());
    run(&mut s, "signature.picture.remove", json!({"name": "Work", "id": id}));
    assert!(s.mailbox.signature("Work").unwrap().pictures().is_empty());
    // A save and an open keep all of it.
    run(&mut s, "signature.picture.add", json!({"name": "Work", "data": png()}));
    let json = serde_json::to_string(&s.mailbox).unwrap();
    let back: mailcraft_model::Mailbox = serde_json::from_str(&json).unwrap();
    assert_eq!(back.signatures, s.mailbox.signatures);
}

#[test]
fn colour_and_font_are_formats_of_the_message() {
    let mut s = session();
    run(&mut s, "mail.new", json!({}));
    run(&mut s, "compose.set", json!({"format": "html"}));
    run(&mut s, "compose.type", json!({"text": "Hello"}));
    run(&mut s, "format.color", json!({"value": "#C00", "from": 0, "to": 5}));
    run(&mut s, "format.font", json!({"value": "georgia", "from": 0, "to": 5}));
    let body = &s.compose.as_ref().unwrap().body;
    let style = body.text().style_at(3);
    assert_eq!((style.color.as_deref(), style.font.as_ref().map(|f| f.label().to_string())), (Some("#cc0000"), Some("Georgia".to_string())));
    assert!(s.run("format.color", &json!({"value": "red"})).is_err());
    // Any family can be asked for (#1493): the engine neither has the fonts of this computer nor
    // guesses at them. What isn't a name at all is refused, and the message is left as it was.
    run(&mut s, "format.font", json!({"value": "Comic Sans", "from": 0, "to": 5}));
    assert_eq!(s.compose.as_ref().unwrap().body.text().style_at(3).font.as_ref().map(|f| f.label()), Some("comic sans"));
    assert!(s.run("format.font", &json!({"value": "!!!"})).is_err());
    assert!(s.run("format.font", &json!({"value": ""})).is_err());
    assert!(s.run("format.font", &json!({"value": "z".repeat(5000)})).is_err());
    assert_eq!(s.compose.as_ref().unwrap().body.text().style_at(3).font.as_ref().map(|f| f.label()), Some("comic sans"));
    run(&mut s, "format.color", json!({"value": null, "from": 0, "to": 5}));
    assert_eq!(s.compose.as_ref().unwrap().body.text().style_at(3).color, None);
}

#[test]
fn a_mailbox_from_before_has_its_signatures_and_defaults_as_they_were() {
    let json = r#"{"accounts": [{"id": 1, "email": "avery@lumen.example", "signature": "Standard"}],
        "signatures": [{"name": "Standard", "text": "Avery Quinn\nLumen Studio"}]}"#;
    let mb: mailcraft_model::Mailbox = serde_json::from_str(json).unwrap();
    let a = mb.account(1).unwrap();
    assert_eq!((a.signature.as_str(), a.reply_signature()), ("Standard", "Standard"));
    assert_eq!(mb.signature("standard").unwrap().plain(), "Avery Quinn\nLumen Studio");
}
