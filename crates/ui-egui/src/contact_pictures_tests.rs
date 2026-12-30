// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Contacts' own pictures: decoded once within the caps, shown in People and on the contact form,
//! and beside mail: from a contact only when the server vouches for them, to one only when the owner sent it,
//! never in Junk E-mail, and never for a contact an agent made or gave the address to.

use mailcraft_engine::Session;
use mailcraft_model::{AccountKind, Contact, ContactPicture, FolderKind, Labeled, Mailbox, Security, Server};
use serde_json::json;

use super::*;
use crate::Services;

const NOW: i64 = 1_791_993_600;
/// The hop at which the account's server took the mail in: what it wrote of it lies above.
const INTAKE: &str = "from mail.sender.example (mail.sender.example [198.51.100.7]) by mx.example.org with ESMTPS id 1";

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(w, h, image::Rgba([30, 120, 200, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn pictured(name: &str, email: &str, bytes: Vec<u8>) -> Contact {
    Contact { display_name: name.into(), emails: vec![Labeled::new("work", email)], picture: ContactPicture::new(bytes), ..Default::default() }
}

/// A mailbox on a mail server (which vouches for senders), with its Inbox and Junk E-mail.
fn mailbox() -> (Mailbox, Id, Id) {
    let mut mailbox = Mailbox::with_local_account("Avery Quinn", "avery@lumen-works.example");
    mailbox.accounts[0].kind = AccountKind::Imap;
    mailbox.accounts[0].incoming = Some(Server { host: "imap.example.org".into(), port: 993, security: Security::Tls });
    let account = mailbox.accounts[0].id;
    let [inbox, junk] = [FolderKind::Inbox, FolderKind::Junk].map(|kind| mailbox.folder_of_kind(account, kind).unwrap());
    (mailbox, inbox, junk)
}

/// Mail in `folder` from `from` to the owner; vouched for by the server when `vouched`.
fn mail(folder: Id, from: &str, vouched: bool) -> Message {
    let verdict = if vouched { "pass" } else { "fail" };
    Message {
        folder,
        from: Address::new("", from),
        to: vec![Address::new("", "avery@lumen-works.example")],
        date: NOW,
        uid: 1,
        headers: vec![
            ("Authentication-Results".into(), format!("mx.example.org; dmarc={verdict} header.from={}", from.rsplit('@').next().unwrap_or(""))),
            ("Received".into(), INTAKE.into()),
        ],
        hops_kept: true,
        ..Default::default()
    }
}

/// The owner's own copy of mail sent from `from`: no server took it in, so none says anything of it.
fn own_mail(folder: Id, from: &str) -> Message {
    Message { headers: Vec::new(), ..mail(folder, from, false) }
}

fn app(mailbox: Mailbox) -> MailApp {
    MailApp::new(Session::at(mailbox, NOW, 0), Services::default())
}

/// `look` once a frame for `frames` frames; what the last frame gave.
fn frames<T>(app: &mut MailApp, ctx: &egui::Context, frames: usize, mut look: impl FnMut(&mut MailApp, &egui::Context) -> T) -> Option<T> {
    let mut got = None;
    for _ in 0..frames {
        ctx.run_ui(egui::RawInput::default(), |ui| got = Some(look(app, ui.ctx()))).drop_without_applying_deltas();
    }
    got
}

#[test]
fn beside_mail_from_them_only_when_vouched_for_and_never_in_junk() {
    let (mut mailbox, inbox, junk) = mailbox();
    let account = mailbox.accounts[0].id;
    let under_junk = mailbox.add_folder(account, Some(junk), "Later").unwrap();
    mailbox.add_contact(pictured("Ada", " Ada@Example.org ", png(4, 4)));
    // (In the mailbox, as mail on the server is.)
    let shown: Vec<Message> = [
        mail(inbox, "ada@example.org", true),
        mail(inbox, "ADA@example.org", false),
        mail(junk, "ada@example.org", true),
        mail(under_junk, "ada@example.org", true),
        mail(inbox, "stranger@example.net", true),
    ]
    .into_iter()
    .map(|m| {
        let id = mailbox.add_message(m).unwrap();
        (**mailbox.messages.get(&id).unwrap()).clone()
    })
    .collect();
    let mut app = app(mailbox);
    let ctx = egui::Context::default();
    let looked =
        |app: &mut MailApp, ctx: &egui::Context| shown.iter().map(|m| on_mail(app, ctx, m, &m.from, Role::Sender).is_some()).collect::<Vec<_>>();
    // Only mail the server vouches for as theirs: a forged `From:` (the server says it failed
    // DMARC) keeps the initials, whatever its case. In Junk E-mail or a folder under it, and for
    // a stranger: initials. There is no switch to show it anyway.
    assert_eq!(frames(&mut app, &ctx, 3, looked), Some(vec![true, false, false, false, false]));
    assert!(app.run("ui.contactPicturesConfirmed", json!({"value": false})).is_err());
    // Whoever the owner's mail went to has theirs, with no server's word needed (the owner's own
    // mail isn't vouched for: it was never taken in).
    let mut sent = own_mail(inbox, "avery@lumen-works.example");
    sent.to = vec![Address::new("Ada", "ada@example.org")];
    let to = sent.to[0].clone();
    assert_eq!(frames(&mut app, &ctx, 1, |app, ctx| on_mail(app, ctx, &sent, &to, Role::Recipient).is_some()), Some(true));
}

/// A vCard of `name` at `email` with a picture, as a file to import.
fn vcard(name: &str, email: &str) -> serde_json::Value {
    let card = format!(
        "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:{name}\r\nEMAIL:{email}\r\nPHOTO;ENCODING=b;TYPE=PNG:{}\r\nEND:VCARD\r\n",
        mailcraft_engine::cmd::base64_encode(&png(4, 4))
    );
    json!({"name": "contact.vcf", "data": mailcraft_engine::cmd::base64_encode(card.as_bytes())})
}

/// Run `id` as an agent's command runs, allowed nothing in advance.
fn as_agent(app: &mut MailApp, id: &str, params: serde_json::Value) {
    app.session.agent = Some(Vec::new());
    let done = app.session.run(id, &params);
    app.session.agent = None;
    done.unwrap();
}

/// Mail from `from` the server vouches for, in the Inbox.
fn vouched_mail(app: &mut MailApp, inbox: Id, from: &str) -> Message {
    let id = app.session.mailbox.add_message(mail(inbox, from, true)).unwrap();
    (**app.session.mailbox.messages.get(&id).unwrap()).clone()
}

#[test]
fn a_contact_an_agent_made_has_no_picture_beside_mail_until_the_owner_edits_it() {
    // A message could talk an agent into importing a card that puts a face to a stranger's
    // address; the stranger's own mail passes the check for their own domain.
    let (mailbox, inbox, _) = mailbox();
    let mut app = app(mailbox);
    as_agent(&mut app, "file.import", vcard("Cy", "cy@stranger.example"));
    let cy = *app.session.mailbox.contacts.keys().next().unwrap();
    assert!(app.session.mailbox.contact(cy).unwrap().by_agent && app.session.mailbox.contact(cy).unwrap().picture.is_some());
    let m = vouched_mail(&mut app, inbox, "cy@stranger.example");
    let ctx = egui::Context::default();
    let beside = |app: &mut MailApp, ctx: &egui::Context| on_mail(app, ctx, &m, &m.from, Role::Sender).is_some();
    assert_eq!(frames(&mut app, &ctx, 3, beside), Some(false));
    // In People it is the contact's own picture, as the card has it.
    assert_eq!(frames(&mut app, &ctx, 2, |app, ctx| of_contact(app, ctx, cy).is_some()), Some(true));
    // The owner's edit confirms it.
    app.session.run("people.edit", &json!({"id": cy, "notes": "met at the fair"})).unwrap();
    assert!(!app.session.mailbox.contact(cy).unwrap().by_agent);
    assert_eq!(frames(&mut app, &ctx, 3, beside), Some(true));
}

#[test]
fn a_lookalike_letter_is_not_the_address_it_looks_like() {
    // The Kelvin sign lower-cases (as Unicode does it) to an ASCII k.
    let (mut mailbox, inbox, _) = mailbox();
    mailbox.add_contact(pictured("Kim", "kim@example.org", png(4, 4)));
    let mut app = app(mailbox);
    let ctx = egui::Context::default();
    let m = vouched_mail(&mut app, inbox, "\u{212A}im@example.org");
    assert_eq!("\u{212A}im@example.org".to_lowercase(), "kim@example.org");
    assert_eq!(frames(&mut app, &ctx, 3, |app, ctx| contact_of(app, ctx, &m.from.email)), Some(None));
    assert_eq!(frames(&mut app, &ctx, 1, |app, ctx| contact_of(app, ctx, "KIM@example.org").is_some()), Some(true));
}

/// A failed check that Exchange puts down to the route says nothing of a stranger, and all of mail
/// at the owner's own domains: also at that of another account than the one it came to.
#[test]
fn a_forgery_of_the_owners_other_domain_shows_no_recipients_picture() {
    const RESULTS: &str = "mx.microsoft.com 1; spf=fail (sender IP is 198.51.100.30) smtp.mailfrom=corvid.example; dkim=fail (body hash did not verify) \
                           header.d=corvid.example;dmarc=fail action=none header.from=corvid.example;compauth=none reason=905";
    const EDGE: &str = "from mx1.gateway.example.net (198.51.100.30) by AM3PEPF0000A001.mail.protection.outlook.com (10.167.16.1) \
                        with Microsoft SMTP Server; Tue, 3 Nov 2026 10:00:01 +0000";
    let (mut mailbox, inbox, _) = mailbox();
    mailbox.accounts[0].incoming = Some(Server { host: "outlook.office365.com".into(), port: 993, security: Security::Tls });
    let account = mailbox.accounts[0].id;
    mailbox.add_contact(pictured("Ada", "ada@example.org", png(4, 4)));
    let forged = Message {
        account,
        to: vec![Address::new("Ada", "ada@example.org")],
        headers: vec![("Authentication-Results".into(), RESULTS.into()), ("Received".into(), EDGE.into())],
        fresh_stamps: true,
        ..mail(inbox, "avery@corvid.example", false)
    };
    let mut app = app(mailbox);
    app.session.run("account.add", &json!({"email": "avery@corvid.example", "name": "Avery"})).unwrap();
    let id = app.session.mailbox.add_message(forged).unwrap();
    let m = (**app.session.mailbox.messages.get(&id).unwrap()).clone();
    assert!(mailcraft_engine::cmd::compose::is_from_owner(&app.session, &m), "it says it is the owner's");
    let alone = mailcraft_model::auth_results::failed_check(app.session.mailbox.account(account), &m);
    assert_eq!(alone, None, "the account it came to doesn't know the other one's domain");
    let ctx = egui::Context::default();
    assert_eq!(frames(&mut app, &ctx, 3, |app, ctx| on_mail(app, ctx, &m, &m.to[0], Role::Recipient).is_some()), Some(false));
}
