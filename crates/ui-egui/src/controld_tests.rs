// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! ControlD in the window: which domains are handed to the host, the labels on rows, the icons
//! after links, and the switch.

use std::sync::{Arc, Mutex, mpsc};

use mailcraft_engine::Session;
use mailcraft_model::controld::Category;
use mailcraft_model::{Address, Body, FolderKind, Mailbox};

use super::*;
use crate::Services;

const NOW: i64 = 1_791_993_600;
/// The hop at which the account's server took the mail in: what it wrote of it lies above.
const INTAKE: &str = "from mail.sender.example (mail.sender.example [198.51.100.7]) by mx.example.org with ESMTPS id 1";

fn category(name: &str, group: &str, dangerous: bool) -> Category {
    Category {
        id: 1005,
        name: name.into(),
        confidence: 0.95,
        confidence_label: "high".into(),
        dangerous,
        sensitive: false,
        reasoning: format!("{name}, it says."),
        group: Some(group.into()),
    }
}

/// What the stand-in ControlD says: a shop, a social network its resolvers block on p3, and
/// malware.
fn answer(domain: &str) -> Result<Verdict, String> {
    Ok(match domain {
        "shop.example" => Verdict { categories: vec![category("Shopping", "commerce", false)], ..Default::default() },
        "facebook.com" => {
            Verdict { blocked: Some(Security::Social), categories: vec![category("Social Networks", "social", false)], ..Default::default() }
        }
        "evil.example" => Verdict { blocked: Some(Security::Malware), ..Default::default() },
        _ => Verdict::default(),
    })
}

/// A window whose host answers with [`answer`] and notes each domain it is handed; and its mail:
/// a shop's (vouched for) with a link to the shop and to its Facebook page by the signature, mail
/// nobody vouches for with a link to malware, and the shop's mail in Junk E-mail with a link of its
/// own.
fn window() -> (MailApp, Arc<Mutex<Vec<String>>>, Vec<Message>) {
    let mut mailbox = Mailbox::with_local_account("Avery Quinn", "avery@lumen-works.example");
    // An account on a mail server, which vouches for senders.
    mailbox.accounts[0].kind = mailcraft_model::AccountKind::Imap;
    mailbox.accounts[0].incoming =
        Some(mailcraft_model::Server { host: "imap.example.org".into(), port: 993, security: mailcraft_model::Security::Tls });
    let account = mailbox.accounts[0].id;
    let [inbox, junk] = [FolderKind::Inbox, FolderKind::Junk].map(|kind| mailbox.folder_of_kind(account, kind).unwrap());
    let mail = |folder, from: &str, vouched: bool, html: &str| Message {
        folder,
        from: Address::new("", from),
        to: vec![Address::new("", "avery@lumen-works.example")],
        subject: "News".into(),
        date: NOW,
        // On the server (mail from a file is never vouched for).
        uid: 1,
        headers: if vouched {
            vec![
                ("Authentication-Results".into(), format!("mx.example.org; dmarc=pass header.from={}", from.rsplit('@').next().unwrap_or(""))),
                ("Received".into(), INTAKE.into()),
            ]
        } else {
            vec![("Received".into(), INTAKE.into())]
        },
        hops_kept: true,
        body: Body { text: String::new(), html: Some(html.into()) },
        ..Default::default()
    };
    let ids: Vec<Id> = [
        mail(
            inbox,
            "grace@shop.example",
            true,
            r#"<p>Our <a href="https://shop.example/sale">sale</a> is on.</p><p>Grace · <a href="https://www.facebook.com/shop">Facebook</a></p>"#,
        ),
        mail(inbox, "bob@news.example", false, r#"<p><a href="https://login.evil.example/x">Sign in</a></p>"#),
        mail(junk, "grace@shop.example", true, r#"<p><a href="https://junk-link.example/">Win</a></p>"#),
    ]
    .into_iter()
    .map(|m| mailbox.add_message(m).unwrap())
    .collect();
    let shown = ids.iter().map(|id| (**mailbox.messages.get(id).unwrap()).clone()).collect();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let noted = asked.clone();
    let services = Services {
        controld: Some(Box::new(move |domain: String, _| {
            let (tx, rx) = mpsc::channel();
            tx.send(answer(&domain)).unwrap();
            noted.lock().unwrap().push(domain);
            rx
        })),
        ..Default::default()
    };
    let app = MailApp::new(Session::at(mailbox, NOW, 0), services);
    (app, asked, shown)
}

/// One frame of the list: each row's label.
fn frame(app: &mut MailApp, ctx: &egui::Context, shown: &[Message]) -> Vec<Option<String>> {
    let mut got = Vec::new();
    ctx.run_ui(egui::RawInput::default(), |ui| got = shown.iter().map(|m| row_label(app, ui.ctx(), m).map(|l| label_text(&l))).collect())
        .drop_without_applying_deltas();
    got
}

fn asked(noted: &Mutex<Vec<String>>) -> Vec<String> {
    let mut asked = noted.lock().unwrap().clone();
    asked.sort();
    asked
}

#[test]
fn off_by_default_nothing_is_asked_or_shown() {
    let (mut app, noted, shown) = window();
    assert!(!app.ui.controld);
    let ctx = egui::Context::default();
    for _ in 0..4 {
        assert_eq!(frame(&mut app, &ctx, &shown), [None, None, None]);
    }
    assert!(noted.lock().unwrap().is_empty());
}

#[test]
fn a_rows_label_is_its_senders_raised_only_by_a_dangerous_link() {
    let (mut app, noted, shown) = window();
    app.ui.controld = true;
    let ctx = egui::Context::default();
    let mut labels = Vec::new();
    for _ in 0..6 {
        labels = frame(&mut app, &ctx, &shown);
    }
    // The shop's sender, its links, and the malware link; not the sender nobody vouches for, and
    // nothing of the mail in Junk E-mail. Each once.
    assert_eq!(asked(&noted), ["evil.example", "facebook.com", "shop.example"]);
    // The Facebook button by the signature doesn't make the shop's mail Social; the malware link
    // does make the other mail Malware.
    assert_eq!(labels, [Some("Shopping".to_string()), Some(security_name(Security::Malware).to_string()), None]);
}

#[test]
fn working_offline_nothing_is_asked() {
    let (mut app, noted, shown) = window();
    app.ui.controld = true;
    app.session.prefs.offline = true;
    let ctx = egui::Context::default();
    for _ in 0..4 {
        assert_eq!(frame(&mut app, &ctx, &shown), [None, None, None]);
    }
    assert!(noted.lock().unwrap().is_empty());
    // Back online, what is on screen is asked about.
    app.session.prefs.offline = false;
    for _ in 0..4 {
        frame(&mut app, &ctx, &shown);
    }
    assert_eq!(noted.lock().unwrap().len(), 3);
}

#[test]
fn a_link_being_read_wears_its_domains_icon_and_tip() {
    let (mut app, noted, shown) = window();
    app.ui.controld = true;
    let ctx = egui::Context::default();
    let blocks = mailcraft_html::parse_text(shown[0].body.html.as_deref().unwrap());
    let mut seen = Seen::default();
    for _ in 0..4 {
        ctx.run_ui(egui::RawInput::default(), |ui| seen = reader(&mut app, ui.ctx(), &shown[0], &blocks)).drop_without_applying_deltas();
    }
    assert_eq!(asked(&noted), ["facebook.com", "shop.example"]);
    assert_eq!(seen.icon("https://www.facebook.com/shop"), Some(Icon::Social));
    assert_eq!(seen.icon("https://shop.example/sale"), Some(Icon::Group("commerce".into())));
    assert_eq!(seen.icon("https://elsewhere.example/"), None);
    let tip = seen.tip("https://www.facebook.com/shop");
    assert!(tip.iter().any(|l| l.contains("Social Networks")), "{tip:?}");
    assert!(tip.iter().any(|l| l.contains("p3")), "{tip:?}");
    // Mail in Junk E-mail: nothing.
    let junk = mailcraft_html::parse_text(shown[2].body.html.as_deref().unwrap());
    ctx.run_ui(egui::RawInput::default(), |ui| seen = reader(&mut app, ui.ctx(), &shown[2], &junk)).drop_without_applying_deltas();
    assert_eq!(seen.icon("https://junk-link.example/"), None);
}

#[test]
fn the_switch_turns_it_on_and_off_and_off_forgets() {
    let (mut app, noted, shown) = window();
    assert_eq!(app.run("ui.controld", json!({})).unwrap(), json!({"value": true}));
    assert!(app.ui.controld);
    let ctx = egui::Context::default();
    for _ in 0..4 {
        frame(&mut app, &ctx, &shown);
    }
    assert_eq!(noted.lock().unwrap().len(), 3);
    // What the host was handed lets go at once, so a look-up in flight asks nothing more.
    let token = Arc::downgrade(&app.controld.alive);
    assert_eq!(app.run("ui.controld", json!({"value": false})).unwrap(), json!({"value": false}));
    assert!(app.controld.looks.is_empty());
    assert_eq!(token.strong_count(), 0);
    assert_eq!(frame(&mut app, &ctx, &shown), [None, None, None]);
}

/// Whether the shop's row wears its label once the host has answered, in the list `with_columns`
/// or without.
fn labelled_in_the_list(with_columns: bool) -> bool {
    let (mut app, _, shown) = window();
    app.ui.controld = true;
    if with_columns {
        app.execute("view.readingPane", json!({"value": "off"})).unwrap();
        app.execute("view.columns", json!({"enabled": true})).unwrap();
    }
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let list = |app: &mut MailApp| {
        app.hit.clear();
        let input =
            egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 800.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| crate::mail_view::show(app, ui));
        out.textures_delta.clear();
        app.hit.rect("messageControlD", shown[0].id).is_some()
    };
    (0..8).any(|_| list(&mut app))
}

#[test]
fn the_list_shows_the_label_on_the_row() {
    assert!(labelled_in_the_list(false), "the shop's row wears its label");
}

#[test]
fn the_list_with_columns_shows_the_label_after_the_subject() {
    assert!(labelled_in_the_list(true), "the shop's row wears its label in the Subject column");
}

/// One frame in which nothing is shown: only what the window does every frame for new mail.
fn idle(app: &mut MailApp, ctx: &egui::Context) {
    ctx.run_ui(egui::RawInput::default(), |ui| arrivals(app, ui.ctx())).drop_without_applying_deltas();
}

#[test]
fn new_mail_is_asked_about_as_it_arrives_without_its_row_being_shown() {
    let (mut app, noted, shown) = window();
    app.ui.controld = true;
    let ctx = egui::Context::default();
    for _ in 0..4 {
        idle(&mut app, &ctx);
    }
    // The mail that was there waits for its row.
    assert!(noted.lock().unwrap().is_empty());
    // New mail comes: a vouched sender with a link, and mail in Junk E-mail.
    let account = app.session.mailbox.accounts[0].id;
    let junk = app.session.mailbox.folder_of_kind(account, FolderKind::Junk).unwrap();
    let new = Message {
        id: 0,
        from: Address::new("", "ann@arrived.example"),
        headers: vec![
            ("Authentication-Results".into(), "mx.example.org; dmarc=pass header.from=arrived.example".into()),
            ("Received".into(), INTAKE.into()),
        ],
        body: Body { text: String::new(), html: Some(r#"<p><a href="https://deals.example/x">Deals</a></p>"#.into()) },
        ..shown[0].clone()
    };
    let spam = Message {
        id: 0,
        folder: junk,
        body: Body { text: String::new(), html: Some(r#"<a href="https://spam-link.example/">x</a>"#.into()) },
        ..new.clone()
    };
    app.session.mailbox.add_message(new).unwrap();
    app.session.mailbox.add_message(spam).unwrap();
    // Asked off line: nothing; back on line, the new mail's domains.
    app.session.prefs.offline = true;
    for _ in 0..3 {
        idle(&mut app, &ctx);
    }
    assert!(noted.lock().unwrap().is_empty());
    app.session.prefs.offline = false;
    for _ in 0..4 {
        idle(&mut app, &ctx);
    }
    assert_eq!(asked(&noted), ["arrived.example", "deals.example"]);
}
