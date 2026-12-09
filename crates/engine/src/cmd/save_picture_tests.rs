// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Save Picture As (#1420): a `cid:` part, a picture the window hands over, and what is refused.

use mailcraft_model::{Address, Attachment, Body, FolderKind, Id, Message};
use mailcraft_time::{Date, DateTime};
use serde_json::json;

use crate::cmd::base64_encode;
use crate::cmd::mail::save_picture::suggested_name;
use crate::{Session, sample};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nbytes of a picture";

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn message(s: &mut Session, files: Vec<Attachment>) -> Id {
    let account = s.mailbox.accounts[0].id;
    let folder = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let m = Message {
        account,
        folder,
        message_id: "picture.1@example.org".into(),
        from: Address::new("Avery Quinn", "avery@example.org"),
        to: vec![Address::new("Kit", "kit@example.org")],
        subject: "Logo".into(),
        date: 1_791_000_000,
        body: Body { text: "The logo.".into(), html: Some("<img src=\"cid:logo@example.org\">".into()) },
        attachments: files,
        ..Default::default()
    };
    s.mailbox.add_message(m).unwrap()
}

fn inline(name: &str, bytes: &[u8]) -> Attachment {
    let mut a = Attachment::new(name.to_string(), "image/png", bytes.to_vec());
    a.content_id = "logo@example.org".into();
    a.inline = true;
    a
}

fn out(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("mailcraft-save-picture-{}-{name}", std::process::id()))
}

#[test]
fn a_cid_picture_is_saved_under_its_own_name() {
    let mut s = session();
    let id = message(&mut s, vec![inline("../logo.png", PNG)]);
    let path = out("cid.png");
    let _ = std::fs::remove_file(&path);
    let r = s.run("mail.savePicture", &json!({"id": id, "src": "cid:logo@example.org", "path": path})).unwrap();
    assert_eq!(r["bytes"], PNG.len());
    assert_eq!(std::fs::read(&path).unwrap(), PNG);
    std::fs::remove_file(&path).unwrap();
    // Without a path the bytes come back, named safely.
    let r = s.run("mail.savePicture", &json!({"id": id, "src": "cid:<LOGO@example.org>"})).unwrap();
    assert_eq!((r["name"].as_str(), r["data"].as_str()), (Some("logo.png"), Some(base64_encode(PNG).as_str())));
    assert_eq!(suggested_name(&s, &json!({"id": id, "src": "cid:logo@example.org"})).as_deref(), Some("logo.png"));
}

#[test]
fn a_picture_the_window_holds_is_saved_from_its_bytes() {
    let mut s = session();
    let path = out("held.jpg");
    let _ = std::fs::remove_file(&path);
    let jpeg = b"\xff\xd8\xff\xe0 a photo";
    // A `data:` picture, and one downloaded from the web (its address is only said).
    s.run("mail.savePicture", &json!({"data": base64_encode(jpeg), "path": path})).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), jpeg);
    std::fs::remove_file(&path).unwrap();
    let r = s.run("mail.savePicture", &json!({"src": "https://example.org/a.png", "data": base64_encode(PNG)})).unwrap();
    assert_eq!(r["name"], "picture.png");
    assert_eq!(suggested_name(&s, &json!({"data": base64_encode(b"GIF89a....")})).as_deref(), Some("picture.gif"));
    assert_eq!(suggested_name(&s, &json!({"data": base64_encode(b"RIFF\0\0\0\0WEBPVP8 ")})).as_deref(), Some("picture.webp"));
}
