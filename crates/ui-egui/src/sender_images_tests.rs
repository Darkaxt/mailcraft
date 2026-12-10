// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sender images: who is looked up, what comes of it, and the switch.

use std::sync::{Arc, Mutex, mpsc};

use mailcraft_engine::Session;
use mailcraft_model::{Contact, FolderKind, Id, Labeled, Mailbox};

use super::*;
use crate::Services;

const NOW: i64 = 1_791_993_600;
/// The hop at which the account's server took the mail in: what it wrote of it lies above.
const INTAKE: &str = "from mail.sender.example (mail.sender.example [198.51.100.7]) by mx.example.org with ESMTPS id 1";

fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 30, 30, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// A window with sender images on, whose host answers each address with what `answer` makes of
/// it and notes it; and the mail in its list: from a contact, from somebody the owner wrote to,
/// from a stranger, and from the contact again in Junk E-mail.
fn window(answer: impl Fn(&str) -> Result<Vec<u8>, String> + 'static) -> (MailApp, Arc<Mutex<Vec<String>>>, Vec<Message>) {
    let mut mailbox = Mailbox::with_local_account("Avery Quinn", "avery@lumen-works.example");
    // An account on a mail server, which vouches for every sender (a remembered domain needs it).
    mailbox.accounts[0].kind = mailcraft_model::AccountKind::Imap;
    mailbox.accounts[0].incoming =
        Some(mailcraft_model::Server { host: "imap.example.org".into(), port: 993, security: mailcraft_model::Security::Tls });
    let account = mailbox.accounts[0].id;
    let [inbox, sent, junk] = [FolderKind::Inbox, FolderKind::Sent, FolderKind::Junk].map(|kind| mailbox.folder_of_kind(account, kind).unwrap());
    mailbox.add_contact(Contact { display_name: "Ada".into(), emails: vec![Labeled::new("work", " Ada@Example.org ")], ..Default::default() });
    let mail = |folder, from: &str, to: &str| Message {
        folder,
        from: Address::new("", from),
        to: vec![Address::new("", to)],
        date: NOW,
        // On the server (mail from a file is never vouched for).
        uid: 1,
        headers: vec![
            ("Authentication-Results".into(), format!("mx.example.org; dmarc=pass header.from={}", from.rsplit('@').next().unwrap_or(""))),
            ("Received".into(), INTAKE.into()),
        ],
        // Split as a message read by this version is.
        hops_kept: true,
        ..Default::default()
    };
    mailbox.add_message(mail(sent, "avery@lumen-works.example", "Grace@Shop.example")).unwrap();
    let ids: Vec<Id> = [
        mail(inbox, "ada@example.org", "avery@lumen-works.example"),
        mail(inbox, "grace@shop.example", "avery@lumen-works.example"),
        mail(inbox, "stranger@spam.example", "avery@lumen-works.example"),
        mail(junk, "ada@example.org", "avery@lumen-works.example"),
    ]
    .into_iter()
    .map(|m| mailbox.add_message(m).unwrap())
    .collect();
    let shown = ids.iter().map(|id| (**mailbox.messages.get(id).unwrap()).clone()).collect();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let noted = asked.clone();
    let services = Services {
        // A host that could download a message's pictures (it is never asked to here).
        pictures: Some(Box::new(|_, _| mpsc::channel().1)),
        sender_images: Some(Box::new(move |address: String, _| {
            let (tx, rx) = mpsc::channel();
            tx.send(answer(&address)).unwrap();
            noted.lock().unwrap().push(address);
            rx
        })),
        ..Default::default()
    };
    let mut app = MailApp::new(Session::at(mailbox, NOW, 0), services);
    app.ui.sender_images = true;
    // Pictures in all mail are on by default since 0.11.4; these tests turn them on where they mean to.
    app.ui.download_pictures = false;
    (app, asked, shown)
}

/// One frame of the list: which of `shown` have a picture.
fn frame(app: &mut MailApp, ctx: &egui::Context, shown: &[Message]) -> Vec<bool> {
    let mut got = Vec::new();
    ctx.run_ui(egui::RawInput::default(), |ui| got = shown.iter().map(|m| picture(app, ui.ctx(), m, &m.from).is_some()).collect())
        .drop_without_applying_deltas();
    got
}

#[test]
fn only_known_senders_are_looked_up_and_never_for_junk() {
    let (mut app, asked, shown) = window(|_| Ok(png()));
    let ctx = egui::Context::default();
    for _ in 0..4 {
        frame(&mut app, &ctx, &shown);
    }
    assert_eq!(*asked.lock().unwrap(), ["ada@example.org", "grace@shop.example"]);
    // The contact and the one written to have their pictures; the stranger and Junk keep initials.
    assert_eq!(frame(&mut app, &ctx, &shown), [true, true, false, false]);
}

#[test]
fn off_asks_nobody_and_turning_it_off_forgets() {
    let (mut app, asked, shown) = window(|_| Ok(png()));
    let ctx = egui::Context::default();
    app.run("ui.senderImages", json!({"value": false})).unwrap();
    for _ in 0..4 {
        assert_eq!(frame(&mut app, &ctx, &shown), [false; 4]);
    }
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(app.run("ui.senderImages", json!({})).unwrap(), json!({"value": true}));
    for _ in 0..4 {
        frame(&mut app, &ctx, &shown);
    }
    assert_eq!(asked.lock().unwrap().len(), 2);
    // What the host was handed lets go at once, so a look-up in flight asks nothing more.
    let token = Arc::downgrade(&app.sender_images.alive);
    app.run("ui.senderImages", json!({"value": false})).unwrap();
    assert!(app.sender_images.looks.is_empty());
    assert_eq!(token.strong_count(), 0);
}

#[test]
fn a_draft_to_a_stranger_is_not_looked_up() {
    let (mut app, asked, shown) = window(|_| Ok(png()));
    app.ui.download_pictures = true;
    let account = app.session.mailbox.accounts[0].id;
    let drafts = app.session.mailbox.folder_of_kind(account, FolderKind::Drafts).unwrap();
    let draft = Message { folder: drafts, from: shown[0].to[0].clone(), to: vec![Address::new("", "stranger@spam.example")], ..shown[0].clone() };
    let ctx = egui::Context::default();
    for _ in 0..4 {
        ctx.run_ui(egui::RawInput::default(), |ui| {
            picture(&mut app, ui.ctx(), &draft, &draft.to[0]);
        })
        .drop_without_applying_deltas();
    }
    assert!(asked.lock().unwrap().is_empty());
}

#[test]
fn a_sites_icon_is_shown_for_a_sender_but_never_in_a_message() {
    let mut ico = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(16, 16, image::Rgba([0, 90, 200, 255])).write_to(&mut ico, image::ImageFormat::Ico).unwrap();
    let ico = ico.into_inner();
    assert!(images::probe(&ico).is_none() && images::decode(&ico, 64, 64).is_none());
    let (mut app, _, shown) = window(move |_| Ok(ico.clone()));
    let ctx = egui::Context::default();
    for _ in 0..4 {
        frame(&mut app, &ctx, &shown);
    }
    assert_eq!(frame(&mut app, &ctx, &shown), [true, true, false, false]);
}

#[test]
fn a_senders_picture_needs_the_servers_word() {
    // Anybody can write a contact's address in `From:`: with no word from the server, or a
    // failed one, the contact keeps their initials and nobody is asked.
    for said in [None, Some("mx.example.org; dmarc=fail header.from=example.org")] {
        let (mut app, asked, mut shown) = window(|_| Ok(png()));
        shown[0].headers = said.map(|value| vec![("Authentication-Results".to_string(), value.to_string())]).unwrap_or_default();
        let ctx = egui::Context::default();
        for _ in 0..4 {
            frame(&mut app, &ctx, &shown);
        }
        assert_eq!(*asked.lock().unwrap(), ["grace@shop.example"], "{said:?}");
        assert_eq!(frame(&mut app, &ctx, &shown), [false, true, false, false], "{said:?}");
    }
}

/// One frame of People: which of `shown` have a picture.
fn people(app: &mut MailApp, ctx: &egui::Context, shown: &[Address]) -> Vec<bool> {
    let mut got = Vec::new();
    ctx.run_ui(egui::RawInput::default(), |ui| got = shown.iter().map(|who| contact_picture(app, ui.ctx(), who).is_some()).collect())
        .drop_without_applying_deltas();
    got
}

#[test]
fn a_contacts_picture_in_people_lends_nothing_to_mail_the_server_doesnt_vouch_for() {
    let (mut app, asked, mut shown) = window(|_| Ok(png()));
    shown[0].headers.clear();
    let ctx = egui::Context::default();
    for _ in 0..4 {
        people(&mut app, &ctx, &[Address::new("Ada", "ada@example.org")]);
    }
    assert_eq!(people(&mut app, &ctx, &[Address::new("Ada", "ada@example.org")]), [true]);
    // Her picture is in hand, and still a `From:` with her address and no word from the server
    // keeps her initials in the list.
    for _ in 0..4 {
        frame(&mut app, &ctx, &shown);
    }
    assert_eq!(frame(&mut app, &ctx, &shown), [false, true, false, false]);
    assert_eq!(*asked.lock().unwrap(), ["ada@example.org", "grace@shop.example"]);
}

#[test]
fn a_picture_too_large_to_decode_on_the_window_keeps_the_initials() {
    // Small as a file (one colour), large once decoded.
    let mut big = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(MAX_SIDE + 1, 8, image::Rgba([200, 30, 30, 255])).write_to(&mut big, image::ImageFormat::Png).unwrap();
    let big = big.into_inner();
    let (mut app, _, shown) = window(move |_| Ok(big.clone()));
    let ctx = egui::Context::default();
    for _ in 0..4 {
        assert_eq!(frame(&mut app, &ctx, &shown), [false; 4]);
    }
}

#[test]
fn a_folder_of_one_companys_mail_wears_its_sites_icon_unless_turned_off() {
    let (mut app, asked, _) = window(|_| Ok(png()));
    let account = app.session.mailbox.accounts[0].id;
    let folder = app.session.mailbox.add_folder(account, None, "Coinbase").unwrap();
    let inbox = app.session.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    for from in ["a@coinbase.com", "b@info.coinbase.com", "c@coinbase.com"] {
        app.session.mailbox.add_message(Message { folder, from: Address::new("", from), date: NOW, ..Default::default() }).unwrap();
    }
    let ctx = egui::Context::default();
    let icon = |app: &mut MailApp, id: Id| {
        let mut got = false;
        ctx.run_ui(egui::RawInput::default(), |ui| got = folder_icon(app, ui.ctx(), id).is_some()).drop_without_applying_deltas();
        got
    };
    // Off: nobody is asked.
    app.run("ui.folderIcons", json!({"value": false})).unwrap();
    for _ in 0..4 {
        assert!(!icon(&mut app, folder));
    }
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(app.run("ui.folderIcons", json!({})).unwrap(), json!({"value": true}));
    for _ in 0..4 {
        icon(&mut app, folder);
        icon(&mut app, inbox);
    }
    assert!(icon(&mut app, folder));
    assert!(!icon(&mut app, inbox));
    assert_eq!(*asked.lock().unwrap(), ["site:coinbase.com"]);
}

/// The site's icon takes the place of the folder's emoji (0.12.35); the emoji shows while there is
/// no icon.
#[test]
fn a_folders_site_icon_takes_the_place_of_its_emoji() {
    let (mut app, _, _) = window(|_| Ok(png()));
    let account = app.session.mailbox.accounts[0].id;
    let folder = app.session.mailbox.add_folder(account, None, "Coinbase").unwrap();
    for from in ["a@coinbase.com", "b@info.coinbase.com", "c@coinbase.com"] {
        app.session.mailbox.add_message(Message { folder, from: Address::new("", from), date: NOW, ..Default::default() }).unwrap();
    }
    app.execute("folder.tag", json!({"id": folder, "tag": "📌"})).unwrap();
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let pane = |app: &mut MailApp| {
        app.hit.clear();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| crate::nav::folder_pane(app, ui));
        out.textures_delta.clear();
        (app.hit.rect("folderIcon", folder).is_some(), app.hit.rect("folderTag", folder).is_some())
    };
    assert_eq!(pane(&mut app), (false, true), "no icon yet: the emoji");
    let mut shown = (false, true);
    for _ in 0..20 {
        shown = pane(&mut app);
        if shown.0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(shown, (true, false), "the icon, in the emoji's place");
}

/// And so does a message row's folder, where the row names it (0.12.36): the site's icon, not
/// the folder's emoji.
#[test]
fn a_rows_folder_wears_its_sites_icon() {
    let (mut app, _, _) = window(|_| Ok(png()));
    let account = app.session.mailbox.accounts[0].id;
    let folder = app.session.mailbox.add_folder(account, None, "Coinbase").unwrap();
    let mut ids = Vec::new();
    for from in ["a@coinbase.com", "b@info.coinbase.com", "c@coinbase.com"] {
        let m = Message { folder, from: Address::new("", from), subject: "Coinbase receipt".into(), date: NOW, ..Default::default() };
        ids.push(app.session.mailbox.add_message(m).unwrap());
    }
    app.execute("folder.tag", json!({"id": folder, "tag": "📌"})).unwrap();
    app.execute("view.search", json!({"query": "receipt", "scope": "everywhere"})).unwrap();
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let list = |app: &mut MailApp| {
        app.hit.clear();
        let input =
            egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| crate::mail_view::show(app, ui));
        out.textures_delta.clear();
        ids.iter().any(|id| app.hit.rect("messageFolderIcon", *id).is_some())
    };
    let mut shown = list(&mut app);
    assert!(!shown, "no icon yet: the emoji");
    assert!(ids.iter().any(|id| app.hit.rect("messageFolder", *id).is_some()), "the rows name their folder");
    for _ in 0..20 {
        shown = list(&mut app);
        if shown {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(shown, "the site's icon, in the emoji's place");
}

/// v0.12.47: in an Inbox's Folder & subject rows, mail a server vouches for wears its site's icon
/// before its sender: a folder's of the same brand (no site asked that the folder pane doesn't
/// ask), else the site's own by the rules of a sender's picture; mail nobody vouches for, and a
/// stranger's of a brand no folder wears, wear none.
#[test]
fn an_inbox_rows_sender_wears_its_brands_folder_icon() {
    let (mut app, asked, _) = window(|_| Ok(png()));
    let account = app.session.mailbox.accounts[0].id;
    let inbox = app.session.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let folder = app.session.mailbox.add_folder(account, None, "Amazon").unwrap();
    for from in ["a@amazon.es", "b@amazon.es", "c@amazon.es"] {
        let m = Message { folder, from: Address::new("", from), subject: "Order".into(), date: NOW, read: true, ..Default::default() };
        app.session.mailbox.add_message(m).unwrap();
    }
    let vouched = |from: &str| Message {
        folder: inbox,
        from: Address::new("", from),
        subject: "News".into(),
        date: NOW,
        uid: 1,
        headers: vec![
            ("Authentication-Results".into(), format!("mx.example.org; dmarc=pass header.from={}", from.rsplit('@').next().unwrap_or(""))),
            ("Received".into(), "from mail.example.net (mail.example.net [198.51.100.7]) by mx.example.org with ESMTPS id 1".into()),
        ],
        hops_kept: true,
        ..Default::default()
    };
    let brand = app.session.mailbox.add_message(vouched("news@amazon.de")).unwrap();
    let forged = app.session.mailbox.add_message(Message { headers: Vec::new(), uid: 0, ..vouched("deals@amazon.de") }).unwrap();
    let stranger = app.session.mailbox.add_message(vouched("x@unknownbrand.example")).unwrap();
    app.execute("view.rowStyle", json!({"value": "folder"})).unwrap();
    app.execute("folder.select", json!({"id": inbox})).unwrap();
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let list = |app: &mut MailApp| {
        app.hit.clear();
        let input =
            egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| crate::mail_view::show(app, ui));
        out.textures_delta.clear();
        [brand, forged, stranger].map(|id| app.hit.rect("messageSenderIcon", id).is_some())
    };
    let mut shown = list(&mut app);
    for _ in 0..20 {
        if shown[0] {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        shown = list(&mut app);
    }
    assert_eq!(shown, [true, false, false], "the brand's folder icon, and none for the others");
    let asked = asked.lock().unwrap();
    assert!(asked.iter().any(|a| a == "site:amazon.es"), "{asked:?}");
    assert!(!asked.iter().any(|a| a == "site:amazon.de" || a == "site:unknownbrand.example"), "{asked:?}");
}

/// An icon `n` pixels square, `paint(x, y)` its colour.
fn icon_of(n: usize, paint: impl Fn(usize, usize) -> egui::Color32) -> egui::ColorImage {
    egui::ColorImage::new([n, n], (0..n * n).map(|i| paint(i % n, i / n)).collect())
}

/// A site's icon shows with no tile behind it (v0.12.38): its white margin goes, what is inside
/// it stays; a black or a white logo is of one tone, painted in the text's colour; one of two
/// tones or of colour is left as it is.
#[test]
fn a_sites_icon_loses_its_white_margin_and_a_one_tone_logo_takes_the_texts_colour() {
    let (white, black, red) = (egui::Color32::WHITE, egui::Color32::BLACK, egui::Color32::from_rgb(200, 30, 30));
    let inside = |x: usize, y: usize| (4..12).contains(&x) && (4..12).contains(&y);

    // A red square on white: the white goes, the red stays, and it is not of one tone.
    let mut boxed = icon_of(16, |x, y| if inside(x, y) { red } else { white });
    assert!(!site_look(&mut boxed));
    assert_eq!(boxed.pixels[0].a(), 0, "the margin is see-through");
    assert_eq!(boxed.pixels[8 * 16 + 8], red);

    // A black logo on nothing, and a white one: of one tone, white with their shape.
    for ink in [black, white] {
        let mut logo = icon_of(16, |x, y| if inside(x, y) { ink } else { egui::Color32::TRANSPARENT });
        assert!(site_look(&mut logo), "{ink:?}");
        assert_eq!(logo.pixels[8 * 16 + 8], white);
        assert_eq!(logo.pixels[0].a(), 0);
    }

    // A black disc with a white letter in it is two tones: left as it is.
    let mut disc = icon_of(16, |x, y| match (x, y) {
        (7..9, 6..10) => white,
        _ if inside(x, y) => black,
        _ => egui::Color32::TRANSPARENT,
    });
    assert!(!site_look(&mut disc));
    assert_eq!(disc.pixels[8 * 16 + 5], black);

    // White inside a coloured ring isn't the margin: it stays.
    let mut ring = icon_of(16, |x, y| if inside(x, y) && !((6..10).contains(&x) && (6..10).contains(&y)) { red } else { white });
    site_look(&mut ring);
    assert_eq!(ring.pixels[8 * 16 + 8].a(), 255, "the white inside the ring is kept");
}

/// (The fork: a dark icon in colour, a navy logo, vanished on the dark theme's pane.) A dark one
/// gets a light tile on the dark theme, a light one a dark tile on the light theme; a mixed one,
/// and one of one tone (painted in the text's colour), none.
#[test]
fn a_dark_sites_icon_gets_a_tile_on_the_dark_theme() {
    let navy = egui::Color32::from_rgb(20, 24, 60);
    let pale = egui::Color32::from_rgb(240, 236, 210);
    let red = egui::Color32::from_rgb(200, 30, 30);
    let of = |ink| icon_of(16, move |x, y| if (4..12).contains(&x) && (4..12).contains(&y) { ink } else { egui::Color32::TRANSPARENT });
    assert_eq!(shade(&of(navy)), Shade::Dark);
    assert_eq!(shade(&of(pale)), Shade::Light);
    assert_eq!(shade(&of(red)), Shade::Mixed);

    let ctx = egui::Context::default();
    let texture = ctx.load_texture("t", of(navy), egui::TextureOptions::LINEAR);
    let (light_text, dark_text) = (egui::Color32::from_gray(230), egui::Color32::from_gray(30));
    let icon = |mono, shade| SiteIcon { texture: texture.clone(), mono, shade };
    assert!(icon(false, Shade::Dark).backdrop(light_text).is_some());
    assert!(icon(false, Shade::Dark).backdrop(dark_text).is_none());
    assert!(icon(false, Shade::Light).backdrop(dark_text).is_some());
    assert!(icon(false, Shade::Mixed).backdrop(light_text).is_none());
    assert!(icon(true, Shade::Mixed).backdrop(light_text).is_none());
}
