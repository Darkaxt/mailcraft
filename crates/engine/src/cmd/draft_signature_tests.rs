// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A draft opened again has the HTML signature it was written with (#1652). Invented people and
//! servers.

use mailcraft_model::{FolderKind, Id, Mailbox};
use serde_json::{Value, json};

use crate::cmd::account::{apply_sync, sync_request};
use crate::{Compose, Session};

const T0: i64 = 1_800_000_000;

/// The issue's own signature.
const TABLE: &str = r#"<table><tr><td style="border-right:2px solid #1f4e79;padding-right:12px"><b>Priya Raman</b></td><td style="padding-left:12px;color:#555555">Northwind Studio</td></tr></table>"#;
const OTHER: &str = "<p>Priya, <i>Harbour Desk</i></p>";
const WORDS: &str = "Priya Raman\nNorthwind Studio";

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn account(s: &mut Session, name: &str, html: &str) -> Id {
    let a = run(
        s,
        "account.add",
        json!({"email": format!("{}@mail.example", name.to_lowercase()), "incoming": {"host": "imap.mail.example"}, "outgoing": {"host": "smtp.mail.example", "port": 587, "security": "starttls"}}),
    )["id"]
        .as_u64()
        .unwrap();
    run(s, "signature.set", json!({"name": name, "text": ""}));
    run(s, "signature.html", json!({"name": name, "html": html}));
    run(s, "signature.defaults", json!({"account": a, "new": name, "reply": name}));
    a
}

fn session() -> (Session, Id) {
    let mut s = Session::at(Mailbox::with_local_account("", ""), T0, 0);
    let a = account(&mut s, "Card", TABLE);
    (s, a)
}

fn write(s: &mut Session, a: Id, format: &str) {
    run(s, "mail.new", json!({"to": "maya@lumen.example", "subject": "Plan", "body": "Hello Maya", "account": a}));
    run(s, format, json!({}));
}

fn draft_of(s: &mut Session, a: Id, format: &str) -> Id {
    write(s, a, format);
    let id = run(s, "compose.saveDraft", json!({}))["draft"].as_u64().unwrap();
    run(s, "compose.close", json!({}));
    id
}

fn open(s: &mut Session, id: Id) -> &Compose {
    run(s, "mail.editDraft", json!({"id": id}));
    s.compose.as_ref().unwrap()
}

fn html(s: &Session, id: Id) -> String {
    s.mailbox.message(id).unwrap().body.html.clone().unwrap()
}

fn change(s: &mut Session, id: Id, f: impl Fn(String) -> String) {
    let m = s.mailbox.message_mut(id).unwrap();
    m.body.html = m.body.html.take().map(f);
}

/// Without the element round the signature, as 0.19 wrote a draft.
fn unboxed(html: String) -> String {
    let Some((before, rest)) = html.split_once("<div id=\"mailcraft-signature") else { return html };
    let (inner, after) = rest.split_once('>').unwrap().1.split_once("</div><!--/mailcraft-signature-->").unwrap();
    format!("{before}{inner}<!--/mailcraft-signature-->{after}")
}

/// Without the comments, as a server may keep it.
fn uncommented(html: String) -> String {
    html.replace("<!--mailcraft-signature-->", "").replace("<!--/mailcraft-signature-->", "")
}

/// Whether the mailbox keeps a copy of the signature beside the message.
fn keeps_a_copy(s: &Session, id: Id) -> bool {
    let m = serde_json::to_value(s.mailbox.message(id).unwrap()).unwrap();
    m.get("signature").or(m.get("signatureHtml")).is_some()
}

fn has_the_table(c: &Compose) {
    assert_eq!(c.signature_html(), Some(TABLE));
    assert_eq!(c.body.plain(), format!("Hello Maya\n\n{WORDS}"));
}

#[test]
fn text_round_the_signature_is_kept() {
    let (mut s, a) = session();
    let id = draft_of(&mut s, a, "compose.formatHtml");
    change(&mut s, id, |h| {
        h.replace("Hello Maya", "Hello <b>Maya</b>")
            .replace("</div><!--/mailcraft-signature-->", "</div><!--/mailcraft-signature--><p>PS: Friday</p>")
    });
    let c = open(&mut s, id);
    assert_eq!(c.body.plain(), format!("Hello Maya\n\n{WORDS}\nPS: Friday"));
    assert_eq!(c.signature_html(), Some(TABLE));
}

/// Words another program put inside the boundaries are the owner's: they are text, and stay when the
/// signature is changed.
#[test]
fn words_typed_into_the_signature_elsewhere_are_never_taken_for_it() {
    let boundaries: [fn(String) -> String; 3] = [|h| h, uncommented, unboxed];
    for boundary in boundaries {
        let (mut s, a) = session();
        let b = account(&mut s, "Desk", OTHER);
        let id = draft_of(&mut s, a, "compose.formatHtml");
        change(&mut s, id, |h| boundary(h).replace("Northwind Studio", "Northwind Studio, back on Monday"));
        let c = open(&mut s, id);
        assert!(c.signature.is_none(), "it opens as text");
        run(&mut s, "compose.set", json!({"account": b}));
        run(&mut s, "compose.signature", json!({"name": "Desk"}));
        assert!(s.compose.as_ref().unwrap().body.plain().contains("back on Monday"));
        run(&mut s, "compose.saveDraft", json!({}));
        assert!(html(&s, id).contains("back on Monday"));
    }
    // Nobody wrote in it: a draft of 0.19 has its signature.
    let (mut s, a) = session();
    let id = draft_of(&mut s, a, "compose.formatHtml");
    change(&mut s, id, unboxed);
    has_the_table(open(&mut s, id));
}

/// A draft let go from the Outbox (before #1747) goes without what says where its signature stands.
#[test]
fn a_draft_sent_from_the_outbox_goes_without_the_marks() {
    for format in ["compose.formatHtml", "compose.formatPlain"] {
        let (mut s, a) = session();
        let id = draft_of(&mut s, a, format);
        s.mailbox.message_mut(id).unwrap().folder = s.mailbox.folder_of_kind(a, FolderKind::Outbox).unwrap();
        let request = sync_request(&s, a).unwrap();
        assert_eq!(request.outbox.len(), 1);
        let goes = &request.outbox[0].body;
        assert!(!goes.html.as_ref().is_some_and(|h| h.contains("mailcraft-signature") || !h.contains(TABLE)), "{goes:?}");
        let result = mailcraft_model::sync::SyncResult { account: a, sent: vec![id], ..Default::default() };
        apply_sync(&mut s, result).unwrap();
        assert!(!s.mailbox.message(id).unwrap().draft && !keeps_a_copy(&s, id), "{format}");
    }
}
