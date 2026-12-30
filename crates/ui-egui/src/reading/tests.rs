// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The reading pane on the corpus of `mailcraft-html`: every message laid out in both themes and
//! at every width, what is shown of pictures and what is not, tables, contrast, and time.
//!
//! The pictures the corpus refers to are drawn here, in code.

use std::sync::{Arc, LazyLock, Mutex, mpsc};

use egui::Color32;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use mailcraft_engine::Session;
use mailcraft_html::corpus::{self, PictureKind};
use mailcraft_model::{Address, Attachment, Body, Mailbox, Message};
use serde_json::json;

use super::Place;
use super::colors::{MIN_CONTRAST, contrast};
use super::images::Pictures;
use super::layout::{Item, ItemKind, Laid};
use super::view::Doc;
use crate::theme::{Appearance, Tokens};
use crate::{MailApp, Services};

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;
/// The hop at which the account's server took the mail in: what it wrote of it lies above.
const INTAKE: &str = "from mail.sender.example (mail.sender.example [198.51.100.7]) by mx.example.org with ESMTPS id 1";

// ---- pictures, drawn in code ----

/// Something that looks like a screenshot: a window with a title bar, fields and a button.
fn drawing(w: u32, h: u32) -> image::RgbaImage {
    image::RgbaImage::from_fn(w, h, |x, y| {
        let (fx, fy) = (x as f32 / w.max(1) as f32, y as f32 / h.max(1) as f32);
        let edge = x < 2 || y < 2 || x + 2 >= w || y + 2 >= h;
        let rgb = if edge {
            [0x8a, 0x94, 0xa3]
        } else if fy < 0.12 {
            [0x1f, 0x5f, 0x8b]
        } else if (0.25..0.33).contains(&fy) && (0.08..0.6).contains(&fx) || (0.42..0.5).contains(&fy) && (0.08..0.8).contains(&fx) {
            [0xff, 0xff, 0xff]
        } else if (0.72..0.86).contains(&fy) && (0.68..0.92).contains(&fx) {
            [0x2e, 0x8b, 0x57]
        } else {
            [0xee, 0xf1, 0xf5]
        };
        image::Rgba([rgb[0], rgb[1], rgb[2], 0xff])
    })
}

/// A round mark on nothing: a picture with transparency.
fn mark(w: u32, h: u32, rgb: [u8; 3]) -> image::RgbaImage {
    image::RgbaImage::from_fn(w, h, |x, y| {
        let (dx, dy) = (x as f32 - w as f32 / 2.0, y as f32 - h as f32 / 2.0);
        let r = w.min(h) as f32 / 2.0 - 1.0;
        let inside = dx * dx + dy * dy <= r * r;
        let bar = dy.abs() < r * 0.14 && dx.abs() < r * 0.6;
        match (inside, bar) {
            (true, true) => image::Rgba([0xff, 0xff, 0xff, 0xff]),
            (true, false) => image::Rgba([rgb[0], rgb[1], rgb[2], 0xff]),
            _ => image::Rgba([0, 0, 0, 0]),
        }
    })
}

fn encode(image: image::DynamicImage, format: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}

pub(crate) fn png(w: u32, h: u32) -> Vec<u8> {
    encode(image::DynamicImage::ImageRgba8(drawing(w, h)), image::ImageFormat::Png)
}

pub(crate) fn jpeg(w: u32, h: u32) -> Vec<u8> {
    encode(image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(drawing(w, h)).into_rgb8()), image::ImageFormat::Jpeg)
}

pub(crate) fn gif(w: u32, h: u32) -> Vec<u8> {
    encode(image::DynamicImage::ImageRgba8(mark(w, h, [0x2e, 0x8b, 0x57])), image::ImageFormat::Gif)
}

pub(crate) fn webp(w: u32, h: u32) -> Vec<u8> {
    encode(image::DynamicImage::ImageRgba8(drawing(w, h)), image::ImageFormat::WebP)
}

/// The bytes of a picture the corpus refers to.
fn picture(id: &str, kind: PictureKind, w: u32, h: u32) -> (Vec<u8>, &'static str, &'static str) {
    match kind {
        PictureKind::Png if id.contains("mark") || id.contains("image001") => {
            let rgb = if id.contains("image001") { [0x1f, 0x38, 0x64] } else { [0x00, 0x78, 0x8c] };
            (encode(image::DynamicImage::ImageRgba8(mark(w, h, rgb)), image::ImageFormat::Png), "image/png", "png")
        }
        PictureKind::Png => (png(w, h), "image/png", "png"),
        PictureKind::Jpeg => (jpeg(w, h), "image/jpeg", "jpg"),
        PictureKind::Gif if id.contains("cross") => {
            (encode(image::DynamicImage::ImageRgba8(mark(w, h, [0xc4, 0x2b, 0x1c])), image::ImageFormat::Gif), "image/gif", "gif")
        }
        PictureKind::Gif => (gif(w, h), "image/gif", "gif"),
        PictureKind::Damaged => {
            (b"\x89PNG\r\n\x1a\nthis was a picture once, before the capture tool had its way with it".to_vec(), "image/png", "png")
        }
    }
}

/// Every picture of the corpus as an inline attachment.
fn pictures() -> Vec<Attachment> {
    corpus::PICTURES
        .iter()
        .map(|(id, kind, w, h)| {
            let (bytes, mime, ext) = picture(id, *kind, *w, *h);
            Attachment {
                content_id: id.to_string(),
                inline: true,
                ..Attachment::new(format!("{}.{ext}", id.split(['@', '.']).next().unwrap_or("picture")), mime, bytes)
            }
        })
        .collect()
}

// ---- the corpus as messages ----

fn message(n: usize, from: (&str, &str), subject: &str, html: Option<String>, text: String) -> Message {
    let date = NOW - 3_600 * (n as i64 + 1);
    Message {
        from: Address::new(from.0, from.1),
        to: vec![Address::new("Avery Quinn", "avery@lumen-works.example")],
        subject: subject.to_string(),
        date,
        received: date,
        read: true,
        body: Body { text, html },
        // On the server (mail from a file is never vouched for).
        uid: 1,
        // The server vouched for every sender (a test of the lists would be of nothing otherwise).
        headers: vec![
            ("Authentication-Results".into(), format!("mx.example.org; dmarc=pass header.from={}", from.1.rsplit('@').next().unwrap_or(""))),
            ("Received".into(), INTAKE.into()),
        ],
        // Split as a message read by this version is.
        hops_kept: true,
        ..Message::default()
    }
}

fn html_message(n: usize, from: (&str, &str), subject: &str, html: &str) -> Message {
    let mut m = message(n, from, subject, Some(html.to_string()), mailcraft_html::to_text(html));
    // Each message carries the pictures it refers to, and no others.
    m.attachments = pictures().into_iter().filter(|a| html.contains(&format!("cid:{}", a.content_id))).collect();
    m
}

/// The corpus as mail: the ordinary messages, the plain-text thread, then the hostile ones.
/// Built once for the whole test binary: it holds messages of a million cells, and building it
/// for every message a test asks for made one test take five minutes.
pub(crate) fn corpus_messages() -> Vec<(&'static str, Message)> {
    CORPUS.clone()
}

static CORPUS: LazyLock<Vec<(&'static str, Message)>> = LazyLock::new(build_corpus);

fn build_corpus() -> Vec<(&'static str, Message)> {
    let mut out = vec![
        (
            "outlook reply",
            html_message(
                0,
                ("Marta Lindqvist", "marta.lindqvist@tidewater-freight.example"),
                "RE: Q4 lane pricing: revised schedule",
                corpus::OUTLOOK_REPLY,
            ),
        ),
        ("gmail reply", html_message(1, ("Kofi Mensah", "kofi@juniperlabs.example"), "Re: Agenda for Friday", corpus::GMAIL_REPLY)),
        (
            "newsletter",
            html_message(
                2,
                ("Fernhollow Outfitters", "hello@news.fernhollow.example"),
                "Autumn on the ridge: new arrivals and a members' weekend",
                corpus::NEWSLETTER,
            ),
        ),
        (
            "receipt",
            html_message(3, ("Harrow & Birch Stationers", "orders@harrowbirch.example"), "Your order HB-20418 is on its way", corpus::RECEIPT),
        ),
        (
            "screenshots",
            html_message(4, ("Elias Brandt", "elias.brandt@quillon.example"), "Export dialog still wrong after the update", corpus::SCREENSHOTS),
        ),
        (
            "calendar notice",
            html_message(5, ("Samira Okonkwo", "calendar@lumen-works.example"), "Invitation: Design review: onboarding flow v3", corpus::CALENDAR),
        ),
        ("plain thread", message(6, ("Jorge Salas", "jorge@orchard-tools.example"), "Re: [dev] 4.8.1 rc2", None, corpus::PLAIN_THREAD.to_string())),
        (
            "built newsletter",
            html_message(
                30,
                ("Tallow & Wick Candle Works", "lamplight@letters.tallowwick.example"),
                "Lamplight: the evenings are drawing in",
                corpus::BUILT_NEWSLETTER,
            ),
        ),
        (
            "access digest",
            html_message(31, ("Bellweather Directory", "directory@bellweather.example"), "Your weekly access digest", corpus::ACCESS_DIGEST),
        ),
        (
            "style width table",
            html_message(32, ("Lamplight Trading", "payments@lamplight.example"), "Your weekly payments summary", corpus::STYLE_WIDTH_TABLE),
        ),
        ("style card", html_message(33, ("Lamplight Shop", "news@lamplight.example"), "New in the shop", corpus::STYLE_CARD)),
        (
            "style boxes",
            html_message(34, ("Hollowpine Rambling Club", "bulletin@hollowpine.example"), "The Hollowpine bulletin", corpus::STYLE_BOXES),
        ),
        ("style inline", html_message(35, ("Marrowby Trust", "garden@marrowby.example"), "Autumn open day at the garden", corpus::STYLE_INLINE)),
        ("parcel notice", html_message(36, ("Lumen Bay Goods", "parcels@lumenbay.example"), "Dispatched: Brass desk lamp", corpus::PARCEL_NOTICE)),
        ("bill ready", html_message(37, ("Kestrel Mobile", "bills@kestrel.example"), "Your Kestrel bill is ready to view", corpus::BILL_READY)),
        ("listing card", html_message(38, ("Homefield", "picks@homefield.example"), "New listing in Ashcombe at £315K", corpus::LISTING_CARD)),
    ];
    // A file that is really attached, next to the pictures shown in place.
    if let Some((_, m)) = out.get_mut(4) {
        m.attachments.push(Attachment::new("export.log", "text/plain", b"09:14:02 export: delimiter is empty\n".to_vec()));
    }
    for (n, (name, html)) in corpus::hostile().into_iter().enumerate() {
        out.push((name, html_message(7 + n, ("Nobody You Know", "sender@evil.example"), &format!("Hostile: {name}"), &html)));
    }
    out
}

fn large_newsletter() -> Message {
    html_message(
        40,
        ("The Long Read", "editors@longread.example"),
        "The Long Read: everything, at length",
        &corpus::large_newsletter(mailcraft_html::MAX_INPUT),
    )
}

// ---- laying out without a window ----

/// Run `f` inside a frame of a context that has the interface's fonts and theme.
fn in_frame<R>(dark: bool, f: impl FnOnce(&egui::Context) -> R) -> R {
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    crate::theme::apply(&ctx, if dark { Appearance::Dark } else { Appearance::Light }.preference(None), &crate::theme::ThemeChoice::default());
    ctx.run_ui(egui::RawInput::default(), |_| {}).drop_without_applying_deltas();
    let mut out = None;
    let mut f = Some(f);
    ctx.run_ui(egui::RawInput::default(), |ui| {
        if let Some(f) = f.take() {
            out = Some(f(ui.ctx()));
        }
    })
    .drop_without_applying_deltas();
    out.unwrap()
}

/// A message laid out to the end at `width`.
fn lay_out(ctx: &egui::Context, m: &Message, width: f32) -> Laid {
    let doc = Doc::of(m);
    let pictures = Pictures::of(ctx);
    let mut pictures = pictures.lock().unwrap();
    let mut laid = Laid::new(width).cut(doc.cuts.clone());
    laid.advance(ctx, &doc.blocks, Some(m), &mut pictures, usize::MAX);
    assert!(laid.done);
    laid
}

fn corpus_message(name: &str) -> Message {
    CORPUS.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no {name} in the corpus")).1.clone()
}

/// The text of a laid-out piece.
fn text_of(item: &Item) -> &str {
    match &item.kind {
        ItemKind::Text(text) => &text.job.text,
        _ => "",
    }
}

fn find<'a>(laid: &'a Laid, start: &str) -> &'a Item {
    laid.items.iter().find(|i| text_of(i).starts_with(start)).unwrap_or_else(|| panic!("no text starts with {start:?}"))
}

/// What every layout must be: finished, finite, inside its own size, with every text readable.
fn check(laid: &Laid, t: &Tokens, what: &str) {
    assert!(laid.done, "{what}");
    assert!(laid.size.x.is_finite() && laid.size.y.is_finite() && laid.size.x >= laid.width() && laid.size.y >= 0.0, "{what}: {:?}", laid.size);
    for item in &laid.items {
        let r = item.rect;
        assert!(r.min.x.is_finite() && r.min.y.is_finite() && r.max.x.is_finite() && r.max.y.is_finite(), "{what}: {item:?}");
        assert!(r.width() >= 0.0 && r.height() >= 0.0, "{what}: an item inside out: {item:?}");
        assert!(
            r.min.y >= -0.5 && r.max.y <= laid.size.y + 0.5 && r.max.x <= laid.size.x + 0.5,
            "{what}: an item outside the message ({:?}): {item:?}",
            laid.size
        );
        if let ItemKind::Text(text) = &item.kind {
            assert!(!text.job.text.is_empty(), "{what}: empty text");
            for section in &text.job.sections {
                let paper = if section.format.background == Color32::TRANSPARENT { text.paper } else { section.format.background };
                let ratio = contrast(section.format.color, paper);
                let shown = text.job.text.get(section.byte_range.start.0..section.byte_range.end.0).unwrap_or("");
                assert!(
                    ratio >= MIN_CONTRAST - 0.01,
                    "{what}: {:?} on {paper:?} ({ratio:.2}) in the {} theme: {shown:?}",
                    section.format.color,
                    if t.dark { "dark" } else { "light" }
                );
                assert!(
                    (9.0..=f32::from(mailcraft_html::MAX_FONT_PX)).contains(&section.format.font_id.size),
                    "{what}: text of size {}",
                    section.format.font_id.size
                );
            }
        }
    }
}

#[test]
fn the_whole_corpus_lays_out_at_every_width() {
    lay_out_the_corpus(false);
}

#[test]
fn the_whole_corpus_lays_out_at_every_width_dark() {
    lay_out_the_corpus(true);
}

fn lay_out_the_corpus(dark: bool) {
    let messages = corpus_messages();
    in_frame(dark, |ctx| {
        let t = Tokens::get(ctx);
        assert_eq!(t.dark, dark);
        for (name, m) in &messages {
            for width in [860.0, 420.0, 180.0, 1.0] {
                let laid = lay_out(ctx, m, width);
                check(&laid, &t, &format!("{name} at {width}"));
                assert!(laid.stats.texts > 0 && laid.size.y > 10.0, "{name} at {width}: nothing was laid out");
            }
        }
    });
}

// ---- the corpus in a window ----

/// Its server is the one that wrote the `mx.example.org` line the corpus carries.
fn served_by_example_org(mailbox: &mut Mailbox) {
    for account in &mut mailbox.accounts {
        account.kind = mailcraft_model::AccountKind::Imap;
        account.incoming = Some(mailcraft_model::Server { host: "imap.example.org".into(), port: 993, security: mailcraft_model::Security::Tls });
    }
}

/// A window on a mailbox that holds the corpus, and the id of each message by its name.
fn corpus_app(large: bool) -> (MailApp, Vec<(&'static str, u64)>) {
    let mut mailbox = Mailbox::with_local_account("Avery Quinn", "avery@lumen-works.example");
    served_by_example_org(&mut mailbox);
    let inbox = mailbox.inbox().unwrap();
    let mut ids = Vec::new();
    let mut messages = corpus_messages();
    if large {
        messages.push(("large newsletter", large_newsletter()));
    }
    for (name, mut m) in messages {
        m.folder = inbox;
        ids.push((name, mailbox.add_message(m).unwrap()));
    }
    let mut app = MailApp::new(Session::at(mailbox, NOW, 0), Services::default());
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    // These windows start from the owner's opt-out of pictures in all mail (on by default since
    // 0.11.4), so that what each other way of asking does can be seen on its own.
    app.ui.download_pictures = false;
    (app, ids)
}

pub(super) fn window(app: MailApp, size: (f32, f32)) -> egui_kittest::Harness<'static, MailApp> {
    let mut harness =
        egui_kittest::Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(size.0, size.1)).build_ui_state(
            |ui, app: &mut MailApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
    harness.run_steps(3);
    harness
}

fn id_of(ids: &[(&'static str, u64)], name: &str) -> u64 {
    ids.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no {name}")).1
}

fn shown_pictures(laid: &Laid) -> Vec<&Item> {
    laid.items.iter().filter(|i| matches!(i.kind, ItemKind::Picture(_))).collect()
}

fn stand_ins(laid: &Laid) -> Vec<(&str, bool)> {
    laid.items
        .iter()
        .filter_map(|i| match &i.kind {
            ItemKind::Placeholder(p) => Some((p.label.as_str(), p.remote)),
            _ => None,
        })
        .collect()
}

#[test]
fn remote_pictures_are_stand_ins_and_nothing_is_looked_at_for_them() {
    for dark in [false, true] {
        in_frame(dark, |ctx| {
            for name in ["newsletter", "built newsletter", "remote", "many pictures", "calendar notice", "receipt"] {
                let m = corpus_message(name);
                assert!(m.attachments.is_empty(), "{name}");
                let laid = lay_out(ctx, &m, 820.0);
                // (The hostile one has a picture written into it, which is shown: #533.)
                let written = usize::from(name == "remote");
                assert_eq!(laid.stats.pictures, written, "{name}");
                assert_eq!(shown_pictures(&laid).len(), written, "{name}");
            }
            let newsletter = lay_out(ctx, &corpus_message("newsletter"), 820.0);
            assert_eq!((newsletter.stats.placeholders, newsletter.stats.remote), (8, 8));
            assert!(stand_ins(&newsletter).contains(&("Two walkers on a ridge at first light", true)));
            // The one a column builder wrote: all nine of its pictures have their stand-in, and
            // its text is there around them.
            let built = lay_out(ctx, &corpus_message("built newsletter"), 820.0);
            assert_eq!((built.stats.placeholders, built.stats.remote), (9, 9));
            assert!(stand_ins(&built).contains(&("A table by a window at dusk, three candles lit", true)));
            assert!(built.stats.texts >= 8, "{:?}", built.stats);
            // Eight pictures survive the parser; one of them is `cid:` with nothing attached, and
            // the one placed off the page is a tracking picture, blocked rather than stood in for.
            let remote = lay_out(ctx, &corpus_message("remote"), 820.0);
            assert_eq!((remote.stats.placeholders, remote.stats.remote), (7, 6));
            assert!(stand_ins(&remote).contains(&("missing part", false)));
            // No picture on the web was kept, because no bytes of one were ever looked at: there
            // were none to look at. The one written into the message was looked at, and is kept
            // once though the message was read here twice.
            assert_eq!(Pictures::of(ctx).lock().unwrap().counts(), (1, 0));
            // A part that claims a web address as its Content-ID does not stand in for that address.
            let mut sneaky = corpus_message("newsletter");
            sneaky.attachments = vec![Attachment {
                content_id: "https://img.fernhollow.example/2026/10/hero-ridge-morning.jpg".into(),
                inline: true,
                ..Attachment::new("hero.png", "image/png", png(8, 8))
            }];
            let laid = lay_out(ctx, &sneaky, 820.0);
            assert_eq!((laid.stats.pictures, laid.stats.remote), (0, 8));
        });
    }
}

#[test]
fn too_many_pictures_and_too_large_ones_are_stand_ins() {
    in_frame(false, |ctx| {
        // One small picture, referred to far more often than a message may show pictures.
        let html: String = (0..super::images::MAX_PICTURES_PER_MESSAGE + 50).map(|i| format!("<p>{i}</p><img src=\"cid:p@x\">")).collect();
        let mut m = message(0, ("A", "a@example.org"), "Many", Some(html), String::new());
        m.attachments = vec![Attachment { content_id: "p@x".into(), inline: true, ..Attachment::new("p.png", "image/png", png(40, 30)) }];
        let laid = lay_out(ctx, &m, 600.0);
        assert_eq!((laid.stats.pictures, laid.stats.placeholders), (super::images::MAX_PICTURES_PER_MESSAGE, 50));
        // A picture that asks for an absurd size is shown no wider than the room and no taller than the cap.
        let mut m = message(
            0,
            ("A", "a@example.org"),
            "Huge",
            Some("<img src=\"cid:p@x\" width=8000 height=8000><img src=\"cid:p@x\" width=4 height=8192>".into()),
            String::new(),
        );
        m.attachments = vec![Attachment { content_id: "p@x".into(), inline: true, ..Attachment::new("p.png", "image/png", png(40, 30)) }];
        let laid = lay_out(ctx, &m, 600.0);
        for picture in shown_pictures(&laid) {
            assert!(picture.rect.width() <= 600.5 && picture.rect.height() <= 6000.5 && picture.rect.width() >= 1.0, "{:?}", picture.rect);
        }
    });
}

#[test]
fn html_that_shows_nothing_falls_back_to_the_text() {
    let text = |doc: &Doc| doc.blocks.iter().map(|b| b.text()).collect::<Vec<_>>().join("|");
    // Only a remote picture and a script: the text part says more.
    let hollow = message(
        0,
        ("A", "a@example.org"),
        "x",
        Some("<img src=\"https://example.org/a.png\"><script>alert(1)</script>".into()),
        "The text part.".into(),
    );
    let doc = Doc::of(&hollow);
    assert_eq!((text(&doc).as_str(), doc.remote_pictures), ("The text part.", 0));
    // Unless the picture can be had for the asking: then the message is its pictures (a
    // newsletter that is all slices of one picture), shown as stand-ins with the offer above.
    let doc = Doc::of_where(&hollow, true);
    assert_eq!((text(&doc).as_str(), doc.remote_pictures, doc.remote.len()), ("", 1, 1));
    // Not for the sake of a pixel, of what is hidden, or of what is no address on the web.
    for html in [
        "<img src=\"https://example.org/o.gif\" width=1 height=1>",
        "<div style=\"display:none\"><img src=\"https://example.org/a.png\"></div>",
        "<img src=\"cid:never-attached\"><img src=\"/a.png\"><script>alert(1)</script>",
    ] {
        let hollow = message(0, ("A", "a@example.org"), "x", Some(html.into()), "The text part.".into());
        assert_eq!(text(&Doc::of_where(&hollow, true)), "The text part.", "{html}");
    }
    // A picture of the message's own is worth showing.
    let mut own = message(0, ("A", "a@example.org"), "x", Some("<img src=\"cid:a@x\">".into()), "The text part.".into());
    own.attachments = vec![Attachment { content_id: "a@x".into(), inline: true, ..Attachment::new("a.png", "image/png", png(8, 8)) }];
    assert!(matches!(Doc::of(&own).blocks.first().map(|b| &b.kind), Some(mailcraft_html::BlockKind::Image { .. })));
    // With no text part, the HTML is all there is.
    let bare = message(0, ("A", "a@example.org"), "x", Some("<img src=\"https://example.org/a.png\" alt=\"A\">".into()), String::new());
    assert_eq!(Doc::of(&bare).remote_pictures, 1);
    // No HTML: the text, with its addresses made links.
    let plain = message(0, ("A", "a@example.org"), "x", None, "See https://example.org\n\n> quoted".into());
    let doc = Doc::of(&plain);
    assert_eq!((doc.blocks.len(), doc.blocks.last().map(|b| b.quote)), (2, Some(1)));
    assert_eq!(super::blocks_of(&plain), doc.blocks);
    assert!(Doc::of(&Message::default()).blocks.is_empty());
}

#[test]
fn a_link_shows_the_hand_and_opens_when_clicked_and_only_then() {
    let (app, ids) = corpus_app(false);
    let id = id_of(&ids, "gmail reply");
    let mut harness = window(app, (1280.0, 800.0));
    harness.state_mut().execute("mail.select", json!({"id": id})).unwrap();
    harness.run_steps(4);
    // Where the first character of the first link is on the screen, and a place in plain text.
    let ctx = harness.ctx.clone();
    let (on_link, url, off_link) = super::view::kept(&ctx, id, |laid, origin| {
        let item = laid.items.iter().find(|i| matches!(&i.kind, ItemKind::Text(t) if !t.links.is_empty())).unwrap();
        let ItemKind::Text(text) = &item.kind else { panic!() };
        let galley = ctx.fonts_mut(|f| f.layout_job((*text.job).clone()));
        let link = text.links.first().unwrap();
        let (mut index, mut at) = (0, None);
        for row in &galley.rows {
            if let Some(glyph) = link.range.start.checked_sub(index).and_then(|i| row.row.glyphs.get(i + 1)) {
                at = Some(
                    origin + item.rect.min.to_vec2() + egui::vec2(text.anchor + row.pos.x + glyph.pos.x + 1.0, row.pos.y + row.row.size.y / 2.0),
                );
                break;
            }
            index += row.row.glyphs.len() + usize::from(row.ends_with_newline);
        }
        let plain = find(laid, "Hi Priya");
        (at.unwrap(), link.url.to_string(), origin + plain.rect.min.to_vec2() + egui::vec2(4.0, 6.0))
    })
    .unwrap();
    assert_eq!(url, "https://docs.juniperlabs.example/migration/plan");
    let opened = |harness: &egui_kittest::Harness<'static, MailApp>| -> Vec<String> {
        harness
            .output()
            .platform_output
            .commands
            .iter()
            .filter_map(|c| match c {
                egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
                _ => None,
            })
            .collect()
    };
    // Over plain text: an ordinary pointer, and a click opens nothing.
    harness.event(egui::Event::PointerMoved(off_link));
    harness.step();
    assert_ne!(harness.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos: off_link, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        harness.step();
        assert!(opened(&harness).is_empty());
    }
    // Over the link: the hand, and nothing opens until it is clicked.
    harness.event(egui::Event::PointerMoved(on_link));
    harness.step();
    harness.step();
    assert_eq!(harness.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand);
    assert!(opened(&harness).is_empty());
    let mut urls = Vec::new();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos: on_link, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        harness.step();
        urls.extend(opened(&harness));
    }
    assert_eq!(urls, [url]);
}

/// The reading pane's bar stays in sight with the pointer elsewhere (owner, 0.12.5): no bar
/// that fades out and pops back.
#[test]
fn the_reading_bar_stays_with_the_pointer_away() {
    let (app, ids) = corpus_app(false);
    let id = id_of(&ids, "one paragraph");
    let mut harness = window(app, (1280.0, 800.0));
    harness.state_mut().execute("ui.lightMessages", json!({"value": true})).unwrap();
    harness.state_mut().execute("mail.select", json!({"id": id})).unwrap();
    harness.run_steps(4);
    let page = light_pages(&harness)[0];
    harness.event(egui::Event::PointerMoved(egui::pos2(2.0, 2.0)));
    harness.run_steps(60);
    let scroll = harness.ctx.global_style().spacing.scroll;
    let bar: Vec<_> =
        rects(&harness).into_iter().filter(|r| page.contains_rect(r.rect) && r.rect.width() <= scroll.bar_width && r.fill.a() > 0).collect();
    assert!(!bar.is_empty(), "no bar in sight with the pointer away");
}

/// Every rectangle painted in the last frame.
fn rects(harness: &Window) -> Vec<egui::epaint::RectShape> {
    fn walk(shape: &egui::Shape, rects: &mut Vec<egui::epaint::RectShape>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, rects)),
            egui::Shape::Rect(r) => rects.push(r.clone()),
            _ => {}
        }
    }
    let mut rects = Vec::new();
    harness.output().shapes.iter().for_each(|s| walk(&s.shape, &mut rects));
    rects
}

/// The light pages painted in the last frame: rectangles in the light theme's surface colour
/// taller and wider than a block of a message.
fn light_pages(harness: &Window) -> Vec<egui::Rect> {
    let pages = rects(harness).into_iter().filter(|r| r.fill == Tokens::light().surface && r.rect.width() > 300.0 && r.rect.height() > 300.0);
    pages.map(|r| r.rect).collect()
}

/// Nothing here can fetch anything: the reading code names no socket, no HTTP client, no file
/// and none of egui's ways of loading a picture from an address. A picture from the web comes
/// through the host's service (`Services::pictures`) or not at all.
#[test]
fn the_reading_pane_names_nothing_that_could_fetch() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![src.join("reading.rs")];
    files.extend(std::fs::read_dir(src.join("reading")).unwrap().map(|e| e.unwrap().path()));
    let mut checked = 0;
    for path in files {
        // This file names what it forbids (and its own parts are tests like it); the SVG tests
        // open a socket and write a file to prove that a drawing reaches neither (#565).
        if path.ends_with("reading/tests.rs") || path.ends_with("reading/svg_tests.rs") || path.is_dir() {
            continue;
        }
        let code = std::fs::read_to_string(&path).unwrap();
        for forbidden in [
            "std::net",
            "TcpStream",
            "UdpSocket",
            "reqwest",
            "ureq",
            "ehttp",
            "hyper::",
            "web_sys",
            "XmlHttpRequest",
            "fetch(",
            "std::process",
            "egui_extras",
            "install_image_loaders",
            "ImageSource",
            "Image::from_uri",
            "Image::new(",
            "ui.image(",
            "include_image",
            "try_load_",
            "std::fs",
            "File::",
        ] {
            assert!(!code.contains(forbidden), "{} names {forbidden}", path.display());
        }
        checked += 1;
    }
    // (The fork: 30 since the test trim deleted twelve of the test files listed here.)
    assert_eq!(
        checked, 30,
        "reading.rs and its complete local inventory (fork files included): the attachment list tests, attachment pictures (and its tests), backdrop (and its tests), colors (and its tests), copy_html (and its tests), encrypted (and its tests), the font faces test, gif, header tests, images (and its tests), picture_rgba tests, invitation, layout, remote, react (and its tests), scroll keys tests, select, sharing (and its tests), signature (and its tests), svg (and its tests), unsubscribe (and its tests), view (and its zoom tests) and warnings (and its tests)"
    );
}

// ---- pictures from the web ----

/// A stand-in for the host that downloads pictures: it notes every address it is asked for,
/// and answers at once, or holds its answers until the test lets them go.
#[derive(Clone, Default)]
struct Host {
    asked: Arc<Mutex<Vec<String>>>,
    held: Arc<Mutex<Vec<mpsc::Sender<Result<Vec<u8>, String>>>>>,
}

impl Host {
    /// A host that answers every address at once with what `answer` makes of it.
    fn answering(app: &mut MailApp, answer: impl Fn(&str) -> Result<Vec<u8>, String> + 'static) -> Host {
        let host = Host::default();
        let asked = host.asked.clone();
        app.services.pictures = Some(Box::new(move |url: String, keep: bool| {
            assert!(keep, "an ordinary message's picture was not to be kept");
            let (tx, rx) = mpsc::channel();
            tx.send(answer(&url)).unwrap();
            asked.lock().unwrap().push(url);
            rx
        }));
        host
    }

    /// A host that answers when the test says so ([`Host::release`]).
    fn holding(app: &mut MailApp) -> Host {
        let host = Host::default();
        let (asked, held) = (host.asked.clone(), host.held.clone());
        app.services.pictures = Some(Box::new(move |url: String, keep: bool| {
            assert!(keep, "an ordinary message's picture was not to be kept");
            let (tx, rx) = mpsc::channel();
            asked.lock().unwrap().push(url);
            held.lock().unwrap().push(tx);
            rx
        }));
        host
    }

    /// Every address it was asked for, in order.
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    /// Answer the `n` requests that have waited longest.
    fn release(&self, n: usize, answer: impl Fn() -> Result<Vec<u8>, String>) {
        let mut held = self.held.lock().unwrap();
        let n = n.min(held.len());
        for waiting in held.drain(..n) {
            let _ = waiting.send(answer());
        }
    }

    /// Stop answering: the requests that wait are dropped.
    fn leave(&self) {
        self.held.lock().unwrap().clear();
    }
}

/// The pictures of the corpus's newsletter, in the order it shows them.
const NEWSLETTER_PICTURES: [&str; 8] = [
    "https://img.fernhollow.example/brand/wordmark-light@2x.png",
    "https://img.fernhollow.example/2026/10/hero-ridge-morning.jpg",
    "https://img.fernhollow.example/2026/10/p-4471-merino-crew.jpg",
    "https://img.fernhollow.example/2026/10/p-5120-ridge-boot.jpg",
    "https://img.fernhollow.example/icons/hut-72.png",
    "https://img.fernhollow.example/icons/soc-photos-32.png",
    "https://img.fernhollow.example/icons/soc-video-32.png",
    "https://img.fernhollow.example/icons/soc-journal-32.png",
];

/// A drawing for each of them, the size the newsletter says it is.
fn newsletter_picture(url: &str) -> Result<Vec<u8>, String> {
    let (w, h) = match url {
        u if u.contains("wordmark") => (220, 44),
        u if u.contains("hero") => (600, 280),
        u if u.contains("/p-") => (260, 260),
        u if u.contains("hut") => (72, 72),
        _ => (32, 32),
    };
    Ok(if url.ends_with(".jpg") { jpeg(w, h) } else { png(w, h) })
}

/// A message whose body is these pictures on the web, one under the other.
pub(super) fn web_message(n: usize, from: &str, subject: &str, pictures: &[String]) -> Message {
    let html: String = pictures.iter().map(|src| format!("<p>Picture:</p><img src=\"{src}\" width=40 height=30 alt=\"A picture\">")).collect();
    message(n, ("A Sender", from), subject, Some(html), String::new())
}

fn web_pictures(host: &str, count: usize) -> Vec<String> {
    (0..count).map(|i| format!("https://{host}/p/{i}.png")).collect()
}

/// A window on a mailbox that holds `messages`, and their ids.
pub(super) fn app_with(messages: Vec<Message>) -> (MailApp, Vec<u64>) {
    let mut mailbox = Mailbox::with_local_account("Avery Quinn", "avery@lumen-works.example");
    served_by_example_org(&mut mailbox);
    let inbox = mailbox.inbox().unwrap();
    let ids = messages.into_iter().map(|m| mailbox.add_message(Message { folder: inbox, ..m }).unwrap()).collect();
    let mut app = MailApp::new(Session::at(mailbox, NOW, 0), Services::default());
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    // Pictures in all mail turned off, as for the windows above.
    app.ui.download_pictures = false;
    (app, ids)
}

type Window = egui_kittest::Harness<'static, MailApp>;

pub(super) fn click_at(harness: &mut Window, pos: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        harness.step();
    }
    harness.run_steps(2);
}

pub(super) fn select(harness: &mut Window, id: u64) {
    harness.state_mut().execute("mail.select", json!({"id": id})).unwrap();
    harness.run_steps(6);
}

/// What the reading pane shows of a message: pictures, stand-ins, and stand-ins for pictures on the web.
fn shown(harness: &Window, id: u64) -> (usize, usize, usize) {
    super::view::kept(&harness.ctx, id, |laid, _| (laid.stats.pictures, laid.stats.placeholders, laid.stats.remote)).unwrap()
}

/// Whether the window says something that has `text` in it.
fn says(harness: &Window, text: &str) -> bool {
    harness.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn pictures_on_the_web_are_placeholders_until_the_owner_asks() {
    for theme in ["light", "dark"] {
        let (mut app, ids) = corpus_app(false);
        app.execute("ui.theme", json!({"value": theme})).unwrap();
        let host = Host::answering(&mut app, newsletter_picture);
        let id = id_of(&ids, "newsletter");
        let mut harness = window(app, (1280.0, 1000.0));
        select(&mut harness, id);
        // Opened, read, scrolled: nothing was asked for. Eight stand-ins, and a line that says why.
        assert!(host.asked().is_empty());
        assert_eq!(shown(&harness, id), (0, 8, 8));
        assert!(says(&harness, "Pictures not downloaded."));
        assert!(says(&harness, "Always download pictures from hello@news.fernhollow.example"));
        let download = harness.state().hit.rect("downloadPictures", id).expect("no way to ask for the pictures");
        assert!(harness.state().hit.rect("alwaysDownloadPictures", id).is_some());

        // Asked: each picture of the message once, in its order, and they are shown where they belong.
        click_at(&mut harness, download.center());
        harness.run_steps(14);
        assert_eq!(host.asked(), NEWSLETTER_PICTURES);
        assert_eq!(shown(&harness, id), (8, 0, 0));
        assert!(!says(&harness, "Pictures not downloaded") && !says(&harness, "couldn't be downloaded"));
        assert!(harness.state().hit.rect("downloadPictures", id).is_none());
        // At the sizes the message gives them, or in that shape where the pane is narrower.
        let sizes =
            super::view::kept(&harness.ctx, id, |laid, _| shown_pictures(laid).iter().map(|i| (i.rect.width(), i.rect.height())).collect::<Vec<_>>());
        let sizes = sizes.unwrap();
        assert_eq!(sizes[0], (220.0, 44.0));
        assert!(sizes[1].0 > 300.0 && sizes[1].0 <= 600.0 && (sizes[1].0 / sizes[1].1 - 600.0 / 280.0).abs() < 0.01, "{:?}", sizes[1]);
        // They are decoded like any picture of a message, and kept by their address.
        let pictures = Pictures::of(&harness.ctx);
        assert_eq!(pictures.lock().unwrap().remote_counts().0, 8);
        assert!(pictures.lock().unwrap().counts().1 >= 2, "{:?}", pictures.lock().unwrap().counts());

        // It was asked for this message: the next one with pictures is not downloaded with it,
        // and coming back asks for nothing again.
        select(&mut harness, id_of(&ids, "remote"));
        // (Its picture written into the message is shown: #533.)
        assert_eq!(shown(&harness, id_of(&ids, "remote")), (1, 7, 6));
        select(&mut harness, id);
        harness.run_steps(10);
        assert_eq!(shown(&harness, id), (8, 0, 0));
        assert_eq!(host.asked().len(), 8);
    }
}

#[test]
fn nothing_is_asked_for_without_the_owners_say_so() {
    show_and_ask_for_nothing("light");
}

#[test]
fn nothing_is_asked_for_without_the_owners_say_so_dark() {
    show_and_ask_for_nothing("dark");
}

fn show_and_ask_for_nothing(theme: &str) {
    // Every message of the corpus, the hostile ones too, in the pane and in a window of its own,
    // scrolled: the host never hears a thing.
    let (mut app, ids) = corpus_app(false);
    app.execute("ui.theme", json!({"value": theme})).unwrap();
    let host = Host::answering(&mut app, |_| Ok(png(8, 8)));
    let mut harness = window(app, (1100.0, 700.0));
    for (name, id) in &ids {
        select(&mut harness, *id);
        harness.state_mut().execute("ui.openWindow", json!({"message": id})).unwrap();
        harness.event(egui::Event::PointerMoved(egui::pos2(900.0, 500.0)));
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -400.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        harness.run_steps(4);
        harness.state_mut().execute("ui.closeWindow", json!({"all": true})).unwrap();
        assert!(host.asked().is_empty(), "{theme} {name}: {:?}", host.asked());
    }
    // Commands that are about something else don't count as asking either.
    let news = id_of(&ids, "newsletter");
    select(&mut harness, news);
    for (command, params) in [("mail.flag", json!({})), ("mail.reply", json!({})), ("compose.close", json!({})), ("mail.markUnread", json!({}))] {
        harness.state_mut().execute(command, params).unwrap();
        harness.run_steps(3);
    }
    assert!(host.asked().is_empty());
    assert_eq!(harness.state().remote_pictures.flying(), 0);
}

/// File › Options folds a list of remembered senders and domains that is longer than a page
/// away, and shows it twenty at a time.
#[test]
fn a_long_list_of_remembered_senders_is_folded_and_paged() {
    let (mut app, _) = app_with(vec![]);
    app.ui.picture_senders = (0..45).map(|i| format!("sender{i:02}@shop.example")).collect();
    app.ui.picture_domains = vec!["kite.example".into()];
    // (Tall enough for the page's buttons to be on screen to be clicked: the fork's Options page is longer.)
    let mut harness = window(app, (1200.0, 2600.0));
    harness.state_mut().execute("ui.backstage", json!({"value": true, "page": "options"})).unwrap();
    harness.run_steps(3);
    // Folded, with the count; the rows of the page below are still there.
    assert!(says(&harness, "Pictures are always downloaded from (46):") && !says(&harness, "sender00@"));
    assert!(says(&harness, "Show sender images from Gravatar"));
    harness.get_by_label_contains("Pictures are always downloaded from").click();
    harness.run_steps(3);
    let page = |harness: &Window| ["sender00@", "sender19@", "sender20@", "sender39@", "sender40@", "@kite.example"].map(|s| says(harness, s));
    assert_eq!(page(&harness), [true, true, false, false, false, false]);
    assert!(says(&harness, "Page 1 of 3") && harness.get_by_label("Previous").accesskit_node().is_disabled());
    // Spelling sits above Pictures, so Next can start below this window.
    harness.get_by_label("Next").scroll_to_me();
    harness.run_steps(3);
    harness.get_by_label("Next").click();
    harness.run_steps(3);
    assert_eq!(page(&harness), [false, false, true, true, false, false]);
    harness.get_by_label("Next").scroll_to_me();
    harness.run_steps(3);
    harness.get_by_label("Next").click();
    harness.run_steps(3);
    assert_eq!(page(&harness), [false, false, false, false, true, true]);
    assert!(says(&harness, "Page 3 of 3") && harness.get_by_label("Next").accesskit_node().is_disabled());

    // Taking off what the last page held leaves the page before it.
    for i in 40..45 {
        harness.state_mut().execute("ui.alwaysDownloadPictures", json!({"sender": format!("sender{i}@shop.example"), "value": false})).unwrap();
    }
    harness.state_mut().execute("ui.alwaysDownloadPictures", json!({"domain": "kite.example", "value": false})).unwrap();
    harness.run_steps(3);
    assert_eq!(page(&harness), [false, false, true, true, false, false]);
    assert!(says(&harness, "Pictures are always downloaded from (40):") && says(&harness, "Page 2 of 2"));
}

/// Without the receiving server's word, a remembered sender or domain is not enough.
#[test]
fn a_remembered_sender_needs_the_servers_word() {
    let shop = "news@shop.example";
    let verdict = |value: &str| vec![("Authentication-Results".to_string(), value.to_string()), ("Received".to_string(), INTAKE.to_string())];
    let mut plain = web_message(0, shop, "No verdict", &web_pictures("a.shop.example", 1));
    plain.headers.clear();
    let mut failed = web_message(1, shop, "Failed", &web_pictures("b.shop.example", 1));
    failed.headers = verdict("mx.example.org; dmarc=fail header.from=shop.example");
    // The server's line is on top; one lower down is the sender's own.
    failed.headers.push(("Authentication-Results".into(), "forged.example; dmarc=pass header.from=shop.example".into()));
    let mut wrong = web_message(2, shop, "Another domain", &web_pictures("c.shop.example", 1));
    wrong.headers = verdict("mx.example.org; dmarc=pass header.from=elsewhere.example");
    let good = web_message(3, shop, "Vouched", &web_pictures("d.shop.example", 1));
    let (mut app, ids) = app_with(vec![plain, failed, wrong, good]);
    app.ui.picture_senders = vec![shop.into()];
    app.ui.picture_domains = vec!["shop.example".into()];
    let host = Host::answering(&mut app, |_| Ok(png(40, 30)));
    let mut harness = window(app, (1280.0, 800.0));
    for id in &ids[..3] {
        select(&mut harness, *id);
        assert_eq!(shown(&harness, *id), (0, 1, 1));
        assert!(harness.state().hit.rect("alwaysDownloadPictures", *id).is_none());
        // One message at a time is still the owner's to ask for.
        assert!(harness.state().hit.rect("downloadPictures", *id).is_some());
    }
    assert!(host.asked().is_empty(), "{:?}", host.asked());
    assert!(says(&harness, "the mail server didn't confirm"));
    select(&mut harness, ids[3]);
    assert_eq!((host.asked().len(), shown(&harness, ids[3])), (1, (1, 0, 0)));
}

/// The Kelvin sign is not a "k": a lookalike address is nobody the owner remembered.
#[test]
fn a_lookalike_address_is_not_a_remembered_sender() {
    let ui = crate::UiState { picture_senders: vec!["kim@kite.example".into()], picture_domains: vec!["kite.example".into()], ..Default::default() };
    assert!(super::remote::sender_remembered(&ui, "KIM@Kite.Example"));
    assert!(super::remote::domain_remembered(&ui, "anyone@kite.example"));
    for lookalike in ["\u{212A}im@kite.example", "kim@\u{212A}ite.example", "kim@kite.exampl\u{0435}"] {
        assert!(!super::remote::sender_remembered(&ui, lookalike), "{lookalike}");
        assert!(!super::remote::domain_remembered(&ui, lookalike), "{lookalike}");
    }
    // Nor can one be added.
    let (mut app, _) = app_with(vec![]);
    assert!(app.execute("ui.alwaysDownloadPictures", json!({"sender": "\u{212A}im@kite.example"})).is_err());
    assert!(app.execute("ui.alwaysDownloadPictures", json!({"domain": "\u{212A}ite.example"})).is_err());
    // An entry from before can still be taken off.
    app.ui.picture_senders = vec!["\u{212A}im@kite.example".into()];
    app.execute("ui.alwaysDownloadPictures", json!({"sender": "\u{212A}im@kite.example", "value": false})).unwrap();
    assert!(app.ui.picture_senders.is_empty());
}

/// A mailbox whose contacts are `addresses`, one contact each.
fn with_contacts(app: &mut MailApp, addresses: &[&str]) {
    for address in addresses {
        let contact = mailcraft_model::Contact {
            display_name: "A Contact".into(),
            emails: vec![mailcraft_model::Labeled::new("work", *address)],
            ..Default::default()
        };
        app.session.mailbox.add_contact(contact);
    }
}

/// An agent can't widen the switch by adding a sender to the contacts, as the owner can (#891):
/// what an agent's "Add to Contacts" keeps leaves that sender's pictures blocked until the owner
/// edits the contact, and the owner's own contact brings them.
#[test]
fn a_contact_an_agent_adds_does_not_bring_pictures() {
    let (mut app, ids) = app_with(vec![
        web_message(0, "ada@kite.example", "From the agent's contact", &web_pictures("a.kite.example", 1)),
        web_message(1, "bob@kite.example", "From the owner's contact", &web_pictures("b.kite.example", 1)),
    ]);
    let (by_agent, by_owner) = (ids[0], ids[1]);
    app.ui.download_pictures_from_contacts = true;
    // The agent's "Add to Contacts" comes in as an agent's does, over the control channel (MCP).
    let (req, _rx) = crate::control::ControlRequest::new("engine.execute", json!({"command": "people.fromMessage", "params": {"id": by_agent}}));
    let done = crate::control::handle(&mut app, &egui::Context::default(), &req.from_agent(Vec::new()));
    assert!(matches!(&done, crate::control::Outcome::Done(v) if v["ok"] == true), "people.fromMessage is safe for an agent");
    app.execute("people.fromMessage", json!({"id": by_owner})).unwrap();
    assert!(!super::remote::from_contact(&app, "ada@kite.example"));
    assert!(super::remote::from_contact(&app, "bob@kite.example"));
    // (Add to Contacts moves the window to the People list.)
    app.execute("view.mail", json!({})).unwrap();
    let host = Host::answering(&mut app, |_| Ok(png(40, 30)));
    let mut harness = window(app, (1280.0, 800.0));
    select(&mut harness, by_agent);
    assert_eq!(shown(&harness, by_agent), (0, 1, 1));
    select(&mut harness, by_owner);
    assert_eq!(shown(&harness, by_owner), (1, 0, 0));
    assert!(host.asked().iter().all(|url| !url.contains("a.kite")), "{:?}", host.asked());

    // The owner edits it: it is theirs now, and its mail comes without asking.
    let contact = harness.state().session.mailbox.contacts.values().find(|c| c.has_email("ada@kite.example")).map(|c| c.id).unwrap();
    harness.state_mut().session.run("people.edit", &json!({"id": contact, "notes": "my colleague"})).unwrap();
    select(&mut harness, by_owner);
    select(&mut harness, by_agent);
    assert_eq!(shown(&harness, by_agent), (1, 0, 0));
}

/// A contact is that address exactly: not a lookalike of it, nor one of a lookalike.
#[test]
fn a_lookalike_address_is_not_a_contact() {
    let (mut app, _) = app_with(vec![]);
    with_contacts(&mut app, &["kim@kite.example", "\u{212A}im@lookalike.example"]);
    assert!(super::remote::from_contact(&app, "KIM@Kite.Example"));
    for nobody in ["\u{212A}im@kite.example", "kim@kite.exampl\u{0435}", "kim@lookalike.example", "im@kite.example", "kite.example", ""] {
        assert!(!super::remote::from_contact(&app, nobody), "{nobody}");
    }
}

/// Mail under Junk E-mail is Junk's, however deep, for the global switch and the lists alike.
#[test]
fn mail_in_a_subfolder_of_junk_is_junk_for_pictures() {
    let shop = "news@shop.example";
    let (mut app, ids) = app_with(vec![web_message(0, shop, "Sorted out", &web_pictures("a.shop.example", 1))]);
    let id = ids[0];
    let account = app.session.mailbox.accounts[0].id;
    let junk = app.session.mailbox.folder_of_kind(account, mailcraft_model::FolderKind::Junk).unwrap();
    let sub = app.session.mailbox.add_folder(account, Some(junk), "Sorted").unwrap();
    let deeper = app.session.mailbox.add_folder(account, Some(sub), "Older").unwrap();
    app.session.mailbox.message_mut(id).unwrap().folder = deeper;
    app.ui.picture_senders = vec![shop.into()];
    app.ui.download_pictures = true;
    let host = Host::answering(&mut app, |_| Ok(png(40, 30)));
    let mut harness = window(app, (1280.0, 800.0));
    select(&mut harness, id);
    assert_eq!(shown(&harness, id), (0, 1, 1));
    assert!(host.asked().is_empty());
}

/// A draft opened again has lost the message it quotes: its pictures are not fetched by the switch.
#[test]
fn the_quote_of_a_reopened_draft_fetches_nothing() {
    let html = "<html><body><p>Mine</p><div id=\"mailcraft-quote\"><p>Theirs</p><img src=\"https://x.example/p.png\" width=40 height=30></div></body></html>";
    let mut draft = web_message(0, "avery@lumen-works.example", "Re: Offer", &[]);
    draft.draft = true;
    draft.body.html = Some(html.into());
    draft.body.text = "Mine\n\n-----Original Message-----\nTheirs".into();
    let (mut app, ids) = app_with(vec![draft]);
    app.ui.download_pictures = true;
    let host = Host::answering(&mut app, |_| Ok(png(40, 30)));
    app.execute("mail.editDraft", json!({"id": ids[0]})).unwrap();
    assert!(app.session.compose.as_ref().is_some_and(|c| c.quote.is_some() && c.source.is_none()));
    let mut harness = window(app, (1280.0, 900.0));
    harness.run_steps(10);
    let quote = harness.state().session.compose.as_ref().and_then(|c| c.quote.clone()).unwrap();
    assert!(quote.html.contains("x.example/p.png"), "{}", quote.html);
    let laid = super::view::kept_at(&harness.ctx, Place::Quote, 0, |laid, _| (laid.done, laid.stats.remote));
    assert_eq!(laid, Some((true, 1)), "the quote is on screen");
    assert!(host.asked().is_empty(), "{:?}", host.asked());
}

#[test]
fn what_the_host_brings_is_checked_and_nothing_is_asked_for_twice() {
    // A picture, a refusal, bytes that are no picture, a picture that claims to be enormous, one
    // that is too heavy, an empty answer: one picture is shown, and each address was tried once.
    let pictures = web_pictures("mixed.example", 6);
    let (mut app, ids) = app_with(vec![web_message(0, "a@mixed.example", "Mixed", &pictures)]);
    let host = Host::answering(&mut app, |url| match url.rsplit('/').next().unwrap_or("") {
        "0.png" => Ok(png(40, 30)),
        "1.png" => Err("the server answered 404 instead of a picture".into()),
        "2.png" => Ok(b"<html><script>alert(1)</script></html>".to_vec()),
        "3.png" => {
            let mut huge = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            huge.extend([0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 8, 6, 0, 0, 0, 0, 0, 0, 0]);
            Ok(huge)
        }
        "4.png" => {
            let mut heavy = png(40, 30);
            heavy.resize(super::remote::MAX_BYTES + 1, 0);
            Ok(heavy)
        }
        _ => Ok(Vec::new()),
    });
    let id = ids[0];
    let mut harness = window(app, (1280.0, 900.0));
    select(&mut harness, id);
    harness.state_mut().execute("ui.downloadPictures", json!({})).unwrap();
    harness.run_steps(12);
    assert_eq!((host.asked(), shown(&harness, id)), (pictures.clone(), (1, 5, 5)));
    assert!(says(&harness, "5 pictures couldn't be downloaded"));
    // Read again, in a window of its own as well, a hundred frames on: nothing is tried again.
    harness.state_mut().execute("mail.select", json!({"ids": []})).unwrap();
    select(&mut harness, id);
    harness.state_mut().execute("ui.openWindow", json!({"message": id})).unwrap();
    harness.run_steps(100);
    assert_eq!(host.asked().len(), 6);
    // Asking again is no way round it either.
    harness.state_mut().execute("ui.downloadPictures", json!({"message": id})).unwrap();
    harness.run_steps(10);
    assert_eq!(host.asked().len(), 6);

    // A host that never answers is given up on, and one that goes away is not waited for.
    let pictures = web_pictures("silent.example", 6);
    let (mut app, ids) = app_with(vec![web_message(0, "a@silent.example", "Silent", &pictures)]);
    let host = Host::holding(&mut app);
    app.execute("ui.downloadPicturesAutomatically", json!({"value": true})).unwrap();
    let mut harness = window(app, (1280.0, 900.0));
    select(&mut harness, ids[0]);
    harness.run_steps(8);
    assert_eq!((host.asked().len(), harness.state().remote_pictures.flying()), (4, 4));
    harness.state_mut().remote_pictures.age(120_000.0);
    harness.run_steps(8);
    assert_eq!((host.asked().len(), harness.state().remote_pictures.flying()), (6, 2));
    host.leave();
    harness.run_steps(8);
    assert_eq!((host.asked().len(), harness.state().remote_pictures.flying(), shown(&harness, ids[0])), (6, 0, (0, 6, 6)));
    assert!(says(&harness, "6 pictures couldn't be downloaded"));
    harness.run_steps(40);
    assert_eq!(host.asked().len(), 6);
}

/// Where the stand-in for the picture whose address ends in `end` is on screen.
fn stand_in_at(harness: &Window, id: u64, end: &str) -> egui::Pos2 {
    super::view::kept(&harness.ctx, id, |laid, origin| {
        laid.items.iter().find_map(|item| match &item.kind {
            ItemKind::Placeholder(stand_in) if stand_in.src.ends_with(end) => Some(item.rect.translate(origin.to_vec2()).center()),
            _ => None,
        })
    })
    .flatten()
    .unwrap_or_else(|| panic!("no stand-in for {end}"))
}

fn point_at(harness: &mut Window, pos: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    harness.run_steps(4);
}

#[test]
fn a_message_gets_only_so_many_pictures_and_so_many_bytes() {
    use super::remote::{MAX_MESSAGE_BYTES, MAX_PER_MESSAGE};
    // More pictures than one message is allowed: the first so many, each once, the rest left out.
    let many = web_pictures("many.example", MAX_PER_MESSAGE + 40);
    let mut twice = many.clone();
    twice.extend(many.iter().take(30).cloned());
    // Heavy ones: three megabytes each of what is not even a picture.
    let heavy = web_pictures("heavy.example", 20);
    let (mut app, ids) = app_with(vec![web_message(0, "a@many.example", "Many", &twice), web_message(1, "a@heavy.example", "Heavy", &heavy)]);
    let host = Host::answering(&mut app, |url| if url.contains("heavy") { Ok(vec![0x55; 3 * 1024 * 1024]) } else { Ok(png(4, 4)) });
    app.execute("ui.downloadPicturesAutomatically", json!({"value": true})).unwrap();
    let mut harness = window(app, (1280.0, 900.0));
    select(&mut harness, ids[0]);
    harness.run_steps(60);
    let asked = host.asked();
    assert_eq!(asked, many[..MAX_PER_MESSAGE]);
    assert_eq!(shown(&harness, ids[0]).0, MAX_PER_MESSAGE + 30, "the pictures that came, wherever the message shows them");
    assert!(says(&harness, "40 pictures couldn't be downloaded"));
    harness.run_steps(30);
    assert_eq!(host.asked().len(), MAX_PER_MESSAGE);

    // Once so many bytes have come for a message, it gets no more.
    select(&mut harness, ids[1]);
    harness.run_steps(60);
    let heavy_asked = host.asked().len() - MAX_PER_MESSAGE;
    assert_eq!(heavy_asked, MAX_MESSAGE_BYTES / (3 * 1024 * 1024), "{heavy_asked} were asked for");
    assert_eq!(shown(&harness, ids[1]), (0, 20, 20));
    // And what is kept of pictures stays within its own bounds whatever comes.
    let kept = Pictures::of(&harness.ctx).lock().unwrap().remote_counts();
    assert!(kept.0 <= super::images::REMOTE_PICTURES && kept.1 <= super::images::REMOTE_BYTES, "{kept:?}");
}

#[test]
fn what_is_kept_of_pictures_from_the_web_is_bounded() {
    use super::images::{REMOTE_BYTES, REMOTE_PICTURES, Remote};
    let mut pictures = Pictures::default();
    let megabyte = Arc::new(vec![0u8; 1024 * 1024]);
    for n in 0..(REMOTE_PICTURES as u64 + 200) {
        let state = if n % 3 == 0 { Remote::Failed(Arc::from("it took too long")) } else { Remote::Ready(megabyte.clone()) };
        pictures.set_remote(Arc::from(format!("https://p.example/{n}")), state, n);
        let (count, bytes) = pictures.remote_counts();
        assert!(count <= REMOTE_PICTURES && bytes <= REMOTE_BYTES, "{count} pictures, {bytes} bytes");
    }
    // The ones asked about longest ago went first; the newest is there.
    assert!(pictures.remote_peek("https://p.example/0").is_none());
    assert!(pictures.remote(&format!("https://p.example/{}", REMOTE_PICTURES + 199), 9_999).is_some());
    // What is on screen in this very frame is never dropped, though that passes the bounds for a moment.
    let mut pictures = Pictures::default();
    for n in 0..REMOTE_PICTURES + 5 {
        pictures.set_remote(Arc::from(format!("https://q.example/{n}")), Remote::Failed(Arc::from("it took too long")), 7);
    }
    assert_eq!(pictures.remote_counts().0, REMOTE_PICTURES + 5);
    pictures.set_remote(Arc::from("https://q.example/next"), Remote::Failed(Arc::from("it took too long")), 8);
    assert_eq!(pictures.remote_counts().0, REMOTE_PICTURES);
}

#[test]
fn hostile_bytes_from_the_host_never_panic() {
    // The same junk the decoder is thrown at, this time by way of the host.
    let pictures = web_pictures("junk.example", 48);
    let (mut app, ids) = app_with(vec![web_message(0, "a@junk.example", "Junk bytes", &pictures)]);
    let originals = [png(24, 16), jpeg(24, 16), gif(24, 16)];
    let host = Host::answering(&mut app, move |url| {
        let n: usize = url.rsplit('/').next().and_then(|name| name.trim_end_matches(".png").parse().ok()).unwrap_or(0);
        let mut bytes = originals[n % 3].clone();
        let mut seed = 0x9e37_79b9_7f4a_7c15u64 ^ (n as u64 + 1).wrapping_mul(0x2545_f491_4f6c_dd1d);
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        // A few bytes changed, some of them cut short, a few left whole.
        if !n.is_multiple_of(8) {
            for _ in 0..1 + next() % 4 {
                let at = (next() % bytes.len() as u64) as usize;
                bytes[at] = next() as u8;
            }
        }
        if n % 4 == 1 {
            let keep = (next() % bytes.len() as u64) as usize;
            bytes.truncate(keep);
        }
        Ok(bytes)
    });
    app.execute("ui.downloadPicturesAutomatically", json!({"value": true})).unwrap();
    let mut harness = window(app, (1280.0, 900.0));
    select(&mut harness, ids[0]);
    harness.run_steps(80);
    assert_eq!(host.asked().len(), 48);
    let (pictures, stand_ins, _) = shown(&harness, ids[0]);
    assert!(pictures >= 6 && pictures + stand_ins == 48, "{pictures} pictures and {stand_ins} stand-ins");
}

#[test]
fn the_picture_commands_take_anything_and_never_panic() {
    let (mut app, ids) = corpus_app(false);
    let host = Host::answering(&mut app, |_| Ok(png(8, 8)));
    let news = id_of(&ids, "newsletter");
    // Nothing selected and nothing named.
    app.execute("mail.select", json!({"ids": []})).unwrap();
    assert!(app.execute("ui.downloadPictures", json!({})).is_err());
    assert!(app.execute("ui.alwaysDownloadPictures", json!({})).is_err());
    let junk = [
        json!(null),
        json!([]),
        json!("text"),
        json!(7),
        json!({"message": "x"}),
        json!({"message": -1}),
        json!({"message": 0}),
        json!({"message": u64::MAX}),
        json!({"message": 1e300}),
        json!({"message": {"id": 1}}),
        json!({"event": "x"}),
        json!({"event": u64::MAX}),
        json!({"window": -3}),
        json!({"message": 1, "event": 1}),
        json!({"sender": 5}),
        json!({"sender": ""}),
        json!({"sender": "no address"}),
        json!({"sender": "a@b\r\nX-Injected: 1"}),
        json!({"sender": format!("{}@example.org", "a".repeat(5_000))}),
        json!({"sender": "ok@example.org", "value": "yes"}),
        json!({"domain": null}),
        json!({"domain": 5}),
        json!({"domain": ""}),
        json!({"domain": "a b"}),
        json!({"domain": "x.example\r\nX-Injected: 1"}),
        json!({"domain": format!("{}.example", "a".repeat(5_000))}),
        json!({"domain": {"name": "x.example"}, "sender": "ok@example.org"}),
        json!({"domain": "ok.example", "value": "yes"}),
        json!({"value": []}),
        json!({"all": "yes"}),
    ];
    for command in [
        "ui.downloadPictures",
        "ui.alwaysDownloadPictures",
        "ui.downloadPicturesAutomatically",
        "ui.downloadPicturesFromContacts",
        "ui.retryPictures",
        "ui.clearPictureCache",
        "ui.openWindow",
        "ui.closeWindow",
    ] {
        for params in &junk {
            let _ = app.execute(command, params.clone());
            let _ = app.run(command, params.clone());
        }
    }
    assert!(app.ui.picture_senders.iter().all(|s| s == "ok@example.org"), "{:?}", app.ui.picture_senders);
    assert!(app.ui.picture_domains.iter().all(|d| d == "ok.example"), "{:?}", app.ui.picture_domains);
    app.execute("mail.select", json!({"ids": []})).unwrap();
    assert!(app.execute("ui.retryPictures", json!({})).is_err(), "nothing is selected");
    // A sender is an address, kept once, in lower case, and only so many of them.
    app.ui.picture_senders.clear();
    for written in ["Ada@Example.org", " ada@example.ORG ", "ada@example.org"] {
        assert_eq!(app.execute("ui.alwaysDownloadPictures", json!({"sender": written})).unwrap()["senders"], 1);
    }
    assert_eq!(app.ui.picture_senders, ["ada@example.org"]);
    assert_eq!(app.execute("ui.alwaysDownloadPictures", json!({"message": news})).unwrap()["sender"], "hello@news.fernhollow.example");
    for n in 0..super::remote::MAX_SENDERS + 20 {
        let _ = app.execute("ui.alwaysDownloadPictures", json!({"sender": format!("s{n}@example.org")}));
    }
    assert_eq!(app.ui.picture_senders.len(), super::remote::MAX_SENDERS);
    assert!(app.execute("ui.alwaysDownloadPictures", json!({"sender": "one-more@example.org"})).unwrap_err().contains("full"));
    // A settings file somebody wrote by hand: too many senders, and some that are no addresses.
    let mut hostile = app.prefs();
    hostile.picture_senders = (0..50_000).map(|n| if n % 2 == 0 { format!("x{n}@example.org") } else { "\u{0}\n".repeat(n % 7) }).collect();
    hostile.download_pictures = false;
    app.apply_prefs(hostile);
    let mut harness = window(app, (1280.0, 900.0));
    harness.state_mut().execute("ui.backstage", json!({"value": true, "page": "options"})).unwrap();
    harness.run_steps(3);
    harness.state_mut().execute("ui.backstage", json!({"value": false})).unwrap();
    select(&mut harness, news);
    assert!(host.asked().is_empty());
    assert!(!super::remote::sender_remembered(&harness.state().ui, ""));
    assert!(super::remote::sender_remembered(&harness.state().ui, "X0@Example.org"));
    assert!(!super::remote::sender_remembered(&harness.state().ui, "x49998@example.org"), "past what is looked at");
}

#[test]
fn a_say_so_that_is_taken_back_stops_the_asking_at_once() {
    let (mut app, ids) = corpus_app(false);
    let host = Host::holding(&mut app);
    app.execute("ui.downloadPicturesAutomatically", json!({"value": true})).unwrap();
    let news = id_of(&ids, "newsletter");
    let mut harness = window(app, (1280.0, 900.0));
    select(&mut harness, news);
    harness.run_steps(6);
    assert_eq!((host.asked().len(), harness.state().remote_pictures.flying()), (4, 4));
    // Four more are waiting their turn, which comes when these four are back. The owner turns
    // the switch off first: the four that were asked for arrive, and that is the end of it.
    host.release(4, || Ok(png(32, 32)));
    harness.state_mut().execute("ui.downloadPicturesAutomatically", json!({"value": false})).unwrap();
    harness.run_steps(12);
    assert_eq!((host.asked().len(), harness.state().remote_pictures.flying()), (4, 0));
    // What came is kept, and is not shown while the message may not show pictures.
    assert_eq!(shown(&harness, news), (0, 8, 8));
    assert_eq!(Pictures::of(&harness.ctx).lock().unwrap().remote_counts().0, 4);
    // On again: those four are shown without being asked for again, and the other four are sent for.
    harness.state_mut().execute("ui.downloadPicturesAutomatically", json!({"value": true})).unwrap();
    harness.run_steps(6);
    assert_eq!((host.asked(), shown(&harness, news).0), (NEWSLETTER_PICTURES.map(String::from).to_vec(), 4));
}

// ---- selecting and copying ----

use super::select::{self, Point, Surface as _, Zone};

/// The whole of a laid-out message as a copy has it.
fn copy_of(laid: &Laid) -> String {
    match (select::clamp(laid, Point::START), select::clamp(laid, Point::END)) {
        (Some(lo), Some(hi)) => select::copied(laid, lo, hi),
        _ => String::new(),
    }
}

/// A generator of numbers that are the same in every run.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Text with white space taken out: what must be the same however a copy breaks its lines.
fn squeezed(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// What a copy of `blocks` must hold, in reading order, written down without the layout: every
/// text with its list marker, and for each picture what `pictures` says it came to (its
/// description when it is not shown and has one).
fn told(blocks: &[mailcraft_html::Block], pictures: &mut dyn Iterator<Item = Option<String>>, out: &mut String) {
    use mailcraft_html::{BlockKind, Marker};
    for block in blocks {
        match &block.kind {
            BlockKind::Table(table) => {
                for cell in table.rows.iter().flat_map(|row| &row.cells) {
                    told(&cell.blocks, pictures, out);
                }
            }
            BlockKind::Image { .. } => out.extend(pictures.next().flatten()),
            BlockKind::Rule => {}
            kind => {
                let text = block.text();
                if text.is_empty() {
                    continue;
                }
                match kind {
                    BlockKind::ListItem { marker: Marker::Number(n), .. } => out.push_str(&format!("{n}.")),
                    BlockKind::ListItem { marker: Marker::Label(label), .. } => out.extend(label.chars().take(12)),
                    BlockKind::ListItem { marker: Marker::Bullet, depth } => out.push(['\u{2022}', '\u{25e6}', '\u{25aa}'][usize::from(depth % 3)]),
                    _ => {}
                }
                out.push_str(&text);
            }
        }
    }
}

#[test]
fn a_copy_of_a_whole_message_is_all_its_text_once_in_reading_order() {
    in_frame(false, |ctx| {
        for (name, m) in corpus_messages() {
            let doc = Doc::of(&m);
            // (The fork: smaller input for CI time.)
            for width in [860.0, 180.0] {
                let laid = lay_out(ctx, &m, width);
                // What each picture came to, from the layout; everything else from the blocks.
                let mut pictures = laid.items.iter().filter_map(|item| match &item.kind {
                    ItemKind::Picture(_) => Some(None),
                    ItemKind::Placeholder(p) => Some(p.described.then(|| p.label.clone())),
                    _ => None,
                });
                let mut wanted = String::new();
                told(&doc.blocks, &mut pictures, &mut wanted);
                let copy = copy_of(&laid);
                assert!(squeezed(&copy) == squeezed(&wanted), "{name} at {width}: the copy is not the message's text");
                // Nothing a copy could not be pasted as: no more blank lines than a message
                // may ask for, no break or tab at either end.
                assert!(!copy.contains("\n\n\n\n\n") && !copy.starts_with(['\n', '\t']) && !copy.ends_with('\n'), "{name} at {width}");
                // Every thing that can be selected knows its place, and the places are in order.
                assert_eq!(laid.count(), laid.items.iter().filter(|i| i.seg != super::layout::NO_SEG).count(), "{name}");
                assert!(laid.segs.windows(2).all(|w| w[0] < w[1]), "{name}");
                for (seg, index) in laid.segs.iter().enumerate() {
                    assert_eq!(laid.items[*index as usize].seg as usize, seg, "{name}");
                }
            }
        }
    });
}

// ---- selecting with the pointer and the keys ----

fn button(pos: egui::Pos2, button: egui::PointerButton, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::PointerButton { pos, button, pressed, modifiers }
}

/// Press, move there in a few steps, and let go. What the frames on the way asked of the system.
fn drag(harness: &mut Window, from: egui::Pos2, to: egui::Pos2) -> Vec<egui::OutputCommand> {
    let mut asked = Vec::new();
    let mut step = |harness: &mut Window, event: egui::Event| {
        harness.event(event);
        harness.step();
        asked.extend(harness.output().platform_output.commands.iter().cloned());
    };
    step(harness, egui::Event::PointerMoved(from));
    step(harness, button(from, egui::PointerButton::Primary, true, egui::Modifiers::NONE));
    for n in 1..=5 {
        step(harness, egui::Event::PointerMoved(from + (to - from) * (n as f32 / 5.0)));
    }
    step(harness, button(to, egui::PointerButton::Primary, false, egui::Modifiers::NONE));
    asked
}

/// So many clicks in a row at one place, a frame down and a frame up each.
fn clicks(harness: &mut Window, pos: egui::Pos2, count: usize, modifiers: egui::Modifiers) {
    harness.event(egui::Event::ModifiersChanged(modifiers));
    harness.event(egui::Event::PointerMoved(pos));
    harness.step();
    for _ in 0..count {
        for pressed in [true, false] {
            harness.event(button(pos, egui::PointerButton::Primary, pressed, modifiers));
            harness.step();
        }
    }
    harness.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    harness.step();
}

/// What the last frame handed to the clipboard, with the line ends of this system made plain.
fn clipboard(harness: &Window) -> Option<String> {
    harness.output().platform_output.commands.iter().rev().find_map(|c| match c {
        egui::OutputCommand::CopyText(text) => Some(text.replace("\r\n", "\n")),
        _ => None,
    })
}

/// Run frames until one hands something to the clipboard, a few at most.
fn copied_within(harness: &mut Window, frames: usize) -> Option<String> {
    for _ in 0..frames {
        harness.step();
        if let Some(text) = clipboard(harness) {
            return Some(text);
        }
    }
    None
}

/// Ctrl+C, as the system hands it on: what was copied.
fn copy_key(harness: &mut Window) -> Option<String> {
    harness.event(egui::Event::Copy);
    harness.step();
    clipboard(harness)
}

fn selection(harness: &Window, place: Place) -> Option<(Zone, Point, Point)> {
    harness.state().text_selection.at(place)
}

/// The text that starts with `start` in the message shown at `place`, and where on the screen
/// the gap in front of its character `n` is (the middle of the line).
fn gap_at(harness: &Window, place: Place, id: u64, start: &str, n: usize) -> (String, egui::Pos2) {
    let ctx = harness.ctx.clone();
    super::view::kept_at(&ctx, place, id, |laid, origin| {
        let item = find(laid, start);
        let ItemKind::Text(text) = &item.kind else { panic!() };
        let galley = ctx.fonts_mut(|f| f.layout_job((*text.job).clone()));
        let at = galley.pos_from_cursor(egui::text::CCursor::new(n));
        (text.job.text.clone(), origin + item.rect.min.to_vec2() + egui::vec2(text.anchor + at.center().x, at.center().y))
    })
    .unwrap_or_else(|| panic!("nothing is laid out at {place:?}"))
}

fn gap(harness: &Window, id: u64, start: &str, n: usize) -> egui::Pos2 {
    gap_at(harness, Place::Pane, id, start, n).1
}

/// The whole of the message in the reading pane as a copy has it, and where its top left is.
fn whole(harness: &Window, id: u64) -> (String, egui::Pos2) {
    super::view::kept(&harness.ctx, id, |laid, origin| (copy_of(laid), origin)).unwrap()
}

fn opened(asked: &[egui::OutputCommand]) -> usize {
    asked.iter().filter(|c| matches!(c, egui::OutputCommand::OpenUrl(_))).count()
}

#[test]
fn a_drag_selects_across_paragraphs_and_ctrl_c_copies() {
    for theme in ["light", "dark"] {
        let (mut app, ids) = corpus_app(false);
        app.execute("ui.theme", json!({"value": theme})).unwrap();
        let id = id_of(&ids, "gmail reply");
        let mut harness = window(app, (1280.0, 1400.0));
        select(&mut harness, id);
        // Nothing is selected: Ctrl+C copies nothing, and the command is not to be had.
        assert_eq!(copy_key(&mut harness), None);
        assert!(selection(&harness, Place::Pane).is_none() && !harness.state().enabled("ui.copySelection"));
        // Over the text, the pointer is the one that selects.
        let (from, to) = (gap(&harness, id, "Hi Priya", 3), gap(&harness, id, "Yes to both", 6));
        harness.event(egui::Event::PointerMoved(from));
        harness.run_steps(2);
        assert_eq!(harness.output().platform_output.cursor_icon, egui::CursorIcon::Text);
        // A drag from one paragraph into the next: the end of the one, the blank line the
        // message has between them, the start of the other.
        assert_eq!(opened(&drag(&mut harness, from, to)), 0);
        assert_eq!(selection(&harness, Place::Pane).map(|s| s.0), Some(Zone::Body));
        assert_eq!(harness.state().text_selection.focus(), Some(Place::Pane));
        assert!(harness.state().enabled("ui.copySelection"));
        assert_eq!(copy_key(&mut harness).as_deref(), Some("Priya,\n\nYes to"));
        // It stays, frame after frame, and what the window says of it is how much, never what.
        harness.run_steps(5);
        assert_eq!(copy_key(&mut harness).as_deref(), Some("Priya,\n\nYes to"));
        let ctx = harness.ctx.clone();
        let said = crate::control::inspect(harness.state_mut(), &ctx);
        assert_eq!(said["textSelection"], json!([{"window": null, "message": id, "in": "body", "chars": 14, "keys": true}]));
        // Backwards is the same text.
        drag(&mut harness, to, from);
        assert_eq!(copy_key(&mut harness).as_deref(), Some("Priya,\n\nYes to"));
        // From the margin beside a line to the room under the message: all of it from that line on.
        let (all, origin) = whole(&harness, id);
        drag(&mut harness, origin + egui::vec2(-12.0, 4.0), egui::pos2(origin.x + 300.0, 1300.0));
        assert_eq!(copy_key(&mut harness).as_deref(), Some(all.as_str()));
        // Flagging the message makes a new message of it with the same body: the selection is its still.
        harness.state_mut().execute("mail.flag", json!({})).unwrap();
        harness.run_steps(3);
        assert_eq!(copy_key(&mut harness).as_deref(), Some(all.as_str()));
        // The script's way: the same command the key runs.
        assert_eq!(harness.state_mut().execute("ui.copySelection", json!({"pane": true})).unwrap()["chars"], all.chars().count());
        assert_eq!(copied_within(&mut harness, 2).as_deref(), Some(all.as_str()));
    }
}

#[test]
fn the_selection_commands_take_anything_and_never_panic() {
    let (mut app, ids) = corpus_app(false);
    // Before there is a window, and with nothing selected.
    for command in ["ui.copySelection", "ui.selectAllInMessage", "ui.copyLinkAddress"] {
        assert!(app.execute(command, json!({})).is_err(), "{command}");
    }
    let junk = [
        json!(null),
        json!([]),
        json!("text"),
        json!(7),
        json!({"window": "x"}),
        json!({"window": -1}),
        json!({"window": 0}),
        json!({"window": u64::MAX}),
        json!({"window": 1e300}),
        json!({"window": {"id": 1}}),
        json!({"pane": "yes"}),
        json!({"pane": false}),
        json!({"pane": true, "window": 3}),
        json!({"url": 5}),
        json!({"url": ""}),
        json!({"url": "javascript:alert(1)"}),
        json!({"url": "cid:part@example.org"}),
        json!({"url": "data:text/html,<script>alert(1)</script>"}),
        json!({"url": "file:///C:/Users/owner/secrets.txt"}),
        json!({"url": "https://example.org/a\r\nX-Injected: 1"}),
        json!({"url": format!("https://example.org/{}", "a".repeat(20_000))}),
        json!({"url": "relative/path"}),
    ];
    let id = id_of(&ids, "strange text");
    let mut harness = window(app, (1280.0, 900.0));
    select(&mut harness, id);
    for command in ["ui.copySelection", "ui.selectAllInMessage", "ui.copyLinkAddress"] {
        for params in &junk {
            let _ = harness.state_mut().execute(command, params.clone());
            let _ = harness.state_mut().run(command, params.clone());
            harness.step();
        }
    }
    // Only an address a link may have is copied as one.
    for refused in junk.iter().filter(|p| p.get("url").is_some()) {
        assert!(harness.state_mut().execute("ui.copyLinkAddress", refused.clone()).is_err(), "{refused}");
    }
    assert_eq!(copied_within(&mut harness, 2), None);
    for address in ["https://example.org/page?x=1", "mailto:ada@example.org", "tel:+15550100", " http://example.org/ "] {
        assert_eq!(harness.state_mut().execute("ui.copyLinkAddress", json!({"url": address})).unwrap()["chars"], address.trim().len());
        assert_eq!(copied_within(&mut harness, 2).as_deref(), Some(address.trim()));
    }
    // A window that is not there has nothing to select or copy; nor has a pane that shows no message.
    assert!(harness.state_mut().execute("ui.selectAllInMessage", json!({"window": 77})).is_err());
    assert!(harness.state_mut().execute("ui.copySelection", json!({"window": 77})).is_err());
    harness.state_mut().execute("ui.selectAllInMessage", json!({"pane": true})).unwrap();
    harness.state_mut().execute("mail.select", json!({"ids": []})).unwrap();
    harness.run_steps(3);
    assert!(harness.state_mut().execute("ui.selectAllInMessage", json!({"pane": true})).is_err());
    // Strange text, selected character by character from every place in it: never a panic, and
    // never a cut inside a character.
    select(&mut harness, id);
    let places: Vec<(egui::Pos2, usize)> = super::view::kept(&harness.ctx, id, |laid, origin| {
        laid.items.iter().filter(|i| i.seg != super::layout::NO_SEG).map(|i| (origin + i.rect.min.to_vec2(), i.rect.width() as usize)).collect()
    })
    .unwrap();
    let mut dice = Dice(0xfeed_beef_cafe_d00d);
    for _ in 0..40 {
        let (from, to) = (places[dice.below(places.len())], places[dice.below(places.len())]);
        let at =
            |dice: &mut Dice, (corner, width): (egui::Pos2, usize)| corner + egui::vec2(dice.below(width.min(600) + 1) as f32, dice.below(30) as f32);
        let (from, to) = (at(&mut dice, from), at(&mut dice, to));
        drag(&mut harness, from, to);
        let copied = copy_key(&mut harness);
        assert!(copied.as_ref().is_none_or(|text| whole(&harness, id).0.contains(text.as_str())), "{copied:?}");
        if dice.below(4) == 0 {
            clicks(&mut harness, to, 2 + dice.below(2), egui::Modifiers::NONE);
            let _ = copy_key(&mut harness);
        }
    }
}

// ---- meetings that arrive as mail ----

mod bg_pictures;
mod found_links;
mod gif;
mod link_codes;
mod remote_server;
mod shown_text;
mod web_svg;

// ---- #150: a centred column, tiles, lines of pictures ----

/// The line of a link's tip that says where it goes.
fn goes_to(href: &str) -> String {
    let tip = super::view::link_tip(href);
    tip.lines().next().unwrap_or_default().to_string()
}

#[test]
fn a_link_tip_shows_the_host_of_addresses_written_to_mislead() {
    // Numbers for a host are the address they are.
    assert!(goes_to("http://2130706433/login").ends_with(" 127.0.0.1"));
    assert!(goes_to("http://0x7f.1/").ends_with(" 127.0.0.1"));
    assert!(goes_to("https://[2001:DB8::1]:8443/x").ends_with(" [2001:db8::1]"));
    // A user name that looks like a host, and an `@` hidden after the path starts.
    assert!(goes_to("https://paypal.com:secret@evil.example/").ends_with(" evil.example"));
    assert!(goes_to("https://evil.example/https://paypal.com@x").ends_with(" evil.example"));
    // A full stop of another script is no full stop, and the name is not shown as ours.
    assert_eq!(super::view::link_tip("https://paypal\u{3002}com/"), "https://paypal\u{3002}com/");
    assert!(goes_to("https://\u{1f4a9}.example/").contains("xn--"));
}

// ---- tables floated to a side, and a frame drawn with the lines of cells ----

// ---- #596: where a cell sits in its row, and the gaps between cells ----

#[test]
fn pictures_in_all_mail_are_on_by_default_and_old_settings_move_onto_it_once() {
    // A new install, and settings saved before 0.11.4 whether or not their owner ever touched
    // the old switch (its "off" was the default and says nothing): on.
    assert!(crate::UiState::default().download_pictures);
    for old in [json!({"tab": "Home"}), json!({"downloadPictures": false}), json!({"downloadPictures": true})] {
        let read: crate::UiState = serde_json::from_value(old.clone()).unwrap();
        assert!(read.download_pictures, "{old}");
    }
    // Turned off after that, it stays off.
    let off = crate::UiState { download_pictures: false, ..Default::default() };
    let saved = serde_json::to_value(&off).unwrap();
    assert_eq!(saved["picturesInAllMail"], json!(false));
    assert!(saved.get("downloadPictures").is_none());
    let read: crate::UiState = serde_json::from_value(saved).unwrap();
    assert!(!read.download_pictures);
}

#[test]
fn by_default_pictures_come_for_all_mail_but_junk_and_trackers_never_do() {
    let tracked = format!(
        "{}<img src=\"https://u1.ct.sendgrid.net/wf/open?upn=u001.Zb4nQ3xT9kLmP2rV8sW1yA7cD5eF\"><img src=\"https://pixel.shop.example/o.gif\" width=1 height=1>",
        web_pictures("a.shop.example", 2)
            .iter()
            .map(|src| format!("<p>Picture:</p><img src=\"{src}\" width=40 height=30 alt=\"A picture\">"))
            .collect::<String>()
    );
    let (mut app, ids) = app_with(vec![
        message(0, ("A Sender", "news@shop.example"), "Tracked", Some(tracked), String::new()),
        web_message(1, "news@shop.example", "In the junk", &web_pictures("c.shop.example", 2)),
    ]);
    // The default, as a new install or older settings have it.
    app.ui.download_pictures = crate::UiState::default().download_pictures;
    let (first, junk) = (ids[0], ids[1]);
    app.execute("mail.junk", json!({"ids": [junk]})).unwrap();
    let host = Host::answering(&mut app, |_| Ok(png(40, 30)));
    let mut harness = window(app, (1280.0, 800.0));
    select(&mut harness, first);
    assert_eq!(shown(&harness, first), (2, 0, 0));
    assert!(host.asked().iter().all(|url| !url.contains("sendgrid") && !url.contains("pixel.shop")), "{:?}", host.asked());
    let doc = super::view::doc_where(&harness.ctx, harness.state().session.mailbox.messages.get(&first).unwrap(), Place::Pane, true);
    assert_eq!((doc.trackers.len(), doc.trackers_kept), (2, false));
    // The shield over the message says so, and "Load anyway" lets them in for this message.
    assert!(harness.state().hit.rect("trackersShield", first).is_some());
    assert!(says(&harness, "2 trackers blocked"));
    let shield = harness.state().hit.rect("trackersShield", first).unwrap();
    click_at(&mut harness, shield.center());
    harness.run_steps(3);
    let load = harness.state().hit.rect("loadTrackers", first).expect("the shield offers Load anyway");
    click_at(&mut harness, load.center());
    harness.run_steps(8);
    assert!(host.asked().iter().any(|url| url.contains("sendgrid")), "{:?}", host.asked());
    assert!(says(&harness, "2 trackers loaded"));
    select(&mut harness, junk);
    assert_eq!(shown(&harness, junk), (0, 2, 2));
    assert!(host.asked().iter().all(|url| !url.contains("c.shop")), "{:?}", host.asked());
}

/// A reply to a message read in the dark theme quotes it as the pane read it: what its style sheet
/// hides in a dark window is not in the quote.
#[test]
fn a_reply_quotes_the_message_as_the_pane_read_it() {
    let html = "<style>@media (prefers-color-scheme:dark){.d{display:none}}</style><p>Shown words</p><p class=d>Light only words</p>";
    let (app, ids) = app_with(vec![message(0, ("Rui Sousa", "rui@example.org"), "Minutes", Some(html.into()), String::new())]);
    let mut harness = window(app, (1280.0, 800.0));
    for (theme, light_only) in [("dark", false), ("light", true)] {
        harness.state_mut().execute("ui.theme", json!({"value": theme})).unwrap();
        harness.state_mut().execute("mail.select", json!({"id": ids[0]})).unwrap();
        harness.run_steps(4);
        harness.state_mut().execute("mail.reply", json!({"id": ids[0]})).unwrap();
        let q = harness.state().session.compose.as_ref().and_then(|c| c.quote.clone()).unwrap();
        assert!(q.html.contains("Shown words"), "{theme}: {}", q.html);
        assert_eq!(q.html.contains("Light only words"), light_only, "{theme}: {}", q.html);
        assert_eq!(q.text.contains("Light only words"), light_only, "{theme}: {}", q.text);
        harness.state_mut().execute("compose.close", json!({})).unwrap();
        harness.run_steps(2);
    }
}
