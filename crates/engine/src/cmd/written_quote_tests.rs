// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #602: the pictures written into a message (`data:`) go with a reply or forward of it, as
//! Outlook sends them: each one the reading pane shows is a part of its own beside the HTML, which
//! refers to it by its Content-ID, in the original quoted below; every way a message goes (SMTP,
//! a Microsoft account, an Exchange server account) carries them. The people, addresses and
//! pictures are invented.

use mailcraft_model::{Address, Attachment, Id, Message};
use serde_json::json;

use super::quote_tests::{compose, run, session};
use crate::{Compose, Session};

/// A PNG's signature and header, then `extra` bytes: a picture by its own bytes.
fn png(extra: usize, fill: u8) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    v.resize(v.len() + extra, fill);
    v
}

fn data(bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", mailcraft_charset::base64::STANDARD.encode(bytes))
}

/// A message in `folder` written by another program: a chart and a logo written into its HTML,
/// a logo attached and shown (`cid:`), and a file.
fn report(s: &mut Session, account: Id, folder: Id, html: String) -> Id {
    let logo = Attachment { content_id: "logo@rowan.example".into(), inline: true, ..Attachment::new("logo.png", "image/png", png(10, 1)) };
    let file = Attachment::new("figures.pdf", "application/pdf", b"%PDF-1.4".to_vec());
    let m = Message {
        account,
        folder,
        message_id: "q3@rowan.example".into(),
        from: Address::new("Rowan Ash", "rowan@rowan.example"),
        to: vec![Address::new("Avery Quinn", "avery@lumen.example"), Address::new("Kit", "kit@lumen.example")],
        subject: "Quarter figures".into(),
        date: 1_791_000_000,
        body: mailcraft_model::Body { text: "The figures.".into(), html: Some(html) },
        attachments: vec![logo, file],
        ..Default::default()
    };
    s.mailbox.add_message(m).unwrap()
}

fn chart_html() -> String {
    format!(
        "<html><body><p>The figures:</p><img src=\"{}\" alt=\"Chart\" width=\"64\"><img src=\"cid:logo@rowan.example\">\
         <p>Regards, Rowan</p></body></html>",
        data(&png(40, 2))
    )
}

fn in_inbox(s: &mut Session, html: String) -> Id {
    let (account, inbox) = (s.mailbox.accounts[0].id, s.mailbox.inbox().unwrap());
    report(s, account, inbox, html)
}

/// The written pictures a compose carries with its quote: those that aren't the original's.
fn written(c: &Compose) -> Vec<Attachment> {
    c.quote.as_ref().map(|q| q.pictures.iter().filter(|a| a.content_id.starts_with("quote-")).cloned().collect()).unwrap_or_default()
}

fn wire(m: &Message) -> String {
    String::from_utf8_lossy(&mailcraft_mime_model::write(m, &mailcraft_mime_model::WriteOptions::default())).to_string()
}

#[test]
fn reply_reply_all_and_forward_carry_the_pictures_written_into_the_original() {
    for command in ["mail.reply", "mail.replyAll", "mail.forward"] {
        let mut s = session();
        let id = in_inbox(&mut s, chart_html());
        run(&mut s, command, json!({"id": id}));
        let c = compose(&s).clone();
        let q = c.quote.clone().unwrap();
        // The quote refers to the picture by a Content-ID of its own; nothing of the data: is left.
        let pics = written(&c);
        assert_eq!(pics.len(), 1, "{command}: {:?}", q.pictures);
        let pic = &pics[0];
        assert!(pic.inline && pic.mime == "image/png" && pic.data.as_slice() == png(40, 2).as_slice(), "{command}: {pic:?}");
        assert!(pic.content_id.ends_with("@mailcraft.invalid") && !pic.content_id.contains("lumen") && !pic.content_id.contains("avery"), "{pic:?}");
        assert!(pic.name.ends_with(".png") && !pic.name.is_empty());
        assert!(q.html.contains(&format!("<img src=\"cid:{}\" width=\"64\">", pic.content_id)), "{command}: {}", q.html);
        assert!(!q.html.contains("data:") && q.html.contains("<p>Regards, Rowan</p>"), "{command}: {}", q.html);
        assert!(q.pictures.iter().any(|a| a.content_id == "logo@rowan.example"), "{command}");
        assert!(!c.attachments.iter().any(|a| a.content_id == "logo@rowan.example"), "{command}");

        if command == "mail.forward" {
            run(&mut s, "compose.set", json!({"to": "maya@lumen.example"}));
        }
        let sent = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
        let m = s.mailbox.message(sent).unwrap().clone();
        let html = m.body.html.clone().unwrap();
        assert!(html.contains(&format!("cid:{}", pic.content_id)) && !html.contains("data:image"), "{command}");
        let part = m.attachments.iter().find(|a| a.content_id == pic.content_id).expect("the picture goes with the message");
        assert!(part.inline && part.data == pic.data, "{command}");
        // Each once.
        assert_eq!(m.attachments.iter().filter(|a| a.content_id == pic.content_id).count(), 1, "{command}");
        assert_eq!(m.attachments.iter().filter(|a| a.content_id == "logo@rowan.example").count(), 1, "{command}");
        // On the wire (SMTP, and an IMAP account's Sent Items), the picture is beside the HTML.
        let wire = wire(&m);
        assert!(wire.contains("multipart/related") && wire.contains(&format!("Content-ID: <{}>", pic.content_id)), "{command}");
        // The plain-text part is as before: words, no pictures.
        assert!(m.body.text.contains("The figures:") && !m.body.text.contains("data:"), "{command}");
    }
}

#[test]
fn the_same_picture_twice_is_one_part() {
    let mut s = session();
    let dot = data(&png(8, 3));
    let id = in_inbox(&mut s, format!("<p>a</p><img src=\"{dot}\"><p>b</p><img src=\"{dot}\" alt=\"again\">"));
    run(&mut s, "mail.reply", json!({"id": id}));
    let c = compose(&s).clone();
    let pics = written(&c);
    assert_eq!(pics.len(), 1, "{pics:?}");
    assert_eq!(c.quote.unwrap().html.matches(&format!("cid:{}", pics[0].content_id)).count(), 2);
}

#[test]
fn a_content_id_the_original_uses_already_is_never_taken() {
    let mut s = session();
    let id = in_inbox(&mut s, format!("<img src=\"{}\"><img src=\"cid:logo@rowan.example\">", data(&png(8, 4))));
    run(&mut s, "mail.reply", json!({"id": id}));
    let first = written(compose(&s))[0].content_id.clone();
    run(&mut s, "compose.close", json!({"discard": true}));
    // A sender who knows which Content-ID would be given plants it on a part of his own.
    let planted = Attachment { content_id: first.clone(), inline: true, ..Attachment::new("planted.png", "image/png", png(8, 9)) };
    s.mailbox.message_mut(id).unwrap().attachments.push(planted);
    let html = format!("<img src=\"{}\"><img src=\"cid:{first}\">", data(&png(8, 4)));
    s.mailbox.message_mut(id).unwrap().body.html = Some(html);
    run(&mut s, "mail.reply", json!({"id": id}));
    let c = compose(&s).clone();
    let q = c.quote.unwrap();
    let ids: Vec<&str> = q.pictures.iter().map(|a| a.content_id.as_str()).collect();
    let unique: std::collections::HashSet<&str> = ids.iter().copied().collect();
    assert_eq!(ids.len(), unique.len(), "{ids:?}");
    assert_eq!(q.pictures.len(), 2);
    let mine = q.pictures.iter().find(|a| a.data.as_slice() == png(8, 4).as_slice()).unwrap();
    assert_ne!(mine.content_id, first);
}
