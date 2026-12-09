// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #601: pictures behind a box: the message's own (attached or written into it) always, and none
//! from the web ever: only an `<img>`'s address is asked for.
//!
//! The people, addresses and pictures are invented.

use egui::Color32;
use mailcraft_model::Attachment;

use super::{html_message, in_frame, png};
use crate::reading::images::Pictures;
use crate::reading::layout::{BackdropItem, ItemKind, Laid};
use crate::reading::view::Doc;

/// `m` laid out to the end at 820 points, showing the pictures from the web that have come when
/// `remote` (a picture behind a box is none of them).
fn laid(ctx: &egui::Context, m: &mailcraft_model::Message, remote: bool) -> Laid {
    let doc = Doc::of(m);
    let pictures = Pictures::of(ctx);
    let mut pictures = pictures.lock().unwrap();
    let mut laid = Laid::new(820.0).showing_remote(remote);
    laid.advance(ctx, &doc.blocks, Some(m), &mut pictures, usize::MAX);
    assert!(laid.done);
    laid
}

fn behind(laid: &Laid) -> Vec<(egui::Rect, &BackdropItem)> {
    laid.items
        .iter()
        .filter_map(|i| match &i.kind {
            ItemKind::Backdrop(b) => Some((i.rect, b)),
            _ => None,
        })
        .collect()
}

/// Where in the painting order the first text that starts with `start` is.
fn text_at(laid: &Laid, start: &str) -> usize {
    laid.items.iter().position(|i| matches!(&i.kind, ItemKind::Text(t) if t.job.text.starts_with(start))).unwrap()
}

fn hero(html_cell: &str) -> mailcraft_model::Message {
    let html = format!(
        "<table width=600 cellpadding=0 cellspacing=0><tr>{html_cell}<p style=\"color:#ffffff\">Autumn sale</p></td></tr>\
         <tr><td>Everything else</td></tr></table>"
    );
    html_message(0, ("Rowan Ash", "rowan@example.org"), "Autumn", &html)
}

/// A message with a picture from the web behind a table, a cell, a block and the body (each a
/// different address, by an attribute, a style and a style sheet), and one `<img>` from there.
fn web_behind(n: usize, host: &str) -> mailcraft_model::Message {
    let at = |what: &str| format!("https://{host}/{what}.png");
    let html = format!(
        "<style>.band{{background:#203040 url('{}') repeat-x}}</style>         <body background=\"{}\"><table width=600 background=\"{}\"><tr><td style=\"background-image:url('{}')\">One</td>         <td background=\"{}\" bgcolor=\"#f4efe6\">Two</td></tr></table>         <div class=\"band\" style=\"padding:8px\">Three</div>         <div style=\"background-image:url('{}');padding:8px\">Four</div>         <p>Five</p><img src=\"{}\" width=40 height=30 alt=\"A picture\"></body>",
        at("sheet"),
        at("body"),
        at("table"),
        at("cell-style"),
        at("cell-attr"),
        at("block"),
        at("img")
    );
    html_message(n, ("Rowan Ash", "rowan@example.org"), "Backgrounds", &html)
}

#[test]
fn a_picture_on_the_web_behind_a_box_is_never_asked_for() {
    use serde_json::json;
    let (inbox, junk) = (web_behind(0, "a.img.example"), web_behind(1, "b.img.example"));
    // Nothing of it is one of the message's pictures on the web but the `<img>`.
    for m in [&inbox, &junk] {
        let doc = Doc::of(m);
        assert_eq!((doc.remote.len(), doc.remote_pictures), (1, 1), "{:?}", doc.remote);
        assert!(doc.remote[0].ends_with("/img.png"));
    }
    let (mut app, ids) = super::app_with(vec![inbox, junk]);
    app.execute("mail.junk", json!({"ids": [ids[1]]})).unwrap();
    let host = super::Host::answering(&mut app, |_| Ok(png(32, 32)));
    // Pictures are downloaded for all mail at once, and the owner asks for the one in Junk E-mail.
    app.execute("ui.downloadPicturesAutomatically", json!({"value": true})).unwrap();
    let mut harness = super::window(app, (1280.0, 1000.0));
    super::select(&mut harness, ids[0]);
    harness.run_steps(8);
    super::select(&mut harness, ids[1]);
    let download = harness.state().hit.rect("downloadPictures", ids[1]).expect("no way to ask for the pictures");
    super::click_at(&mut harness, download.center());
    harness.run_steps(8);
    // Both asked for their `<img>`, and neither for a picture behind a box.
    let mut asked = host.asked();
    asked.sort();
    assert_eq!(asked, ["https://a.img.example/img.png", "https://b.img.example/img.png"]);
    // Nor is one painted: the boxes have their colours alone.
    for id in [ids[0], ids[1]] {
        let backdrops = crate::reading::view::kept(&harness.ctx, id, |laid, _| behind(laid).len()).unwrap();
        assert_eq!(backdrops, 0);
    }
}

/// The colour the first run of the text that starts with `start` is painted in.
fn ink_of(laid: &Laid, start: &str) -> Color32 {
    let ItemKind::Text(text) = &laid.items[text_at(laid, start)].kind else { panic!("no text") };
    text.job.sections[0].format.color
}

/// The edge round the letters of the first text that starts with `start`.
fn halo_of(laid: &Laid, start: &str) -> Option<Color32> {
    let ItemKind::Text(text) = &laid.items[text_at(laid, start)].kind else { panic!("no text") };
    text.halo
}

fn attached(m: &mut mailcraft_model::Message) {
    m.attachments =
        vec![Attachment { content_id: "hero@example.org".into(), inline: true, ..Attachment::new("hero.png", "image/png", png(300, 100)) }];
}

#[test]
fn text_over_a_picture_shown_as_it_is_keeps_its_colour() {
    // The newsletter case: white text over a dark banner, with a light fallback colour for the
    // programs that show no picture. The text is not darkened for the cream.
    let mut m = hero("<td background=\"cid:hero@example.org\" bgcolor=\"#f4efe6\" style=\"background-repeat:no-repeat\">");
    attached(&mut m);
    // The same with a colour of the cell's own that the dark theme leaves as it is: a dark one.
    let mut dark_fallback = hero("<td background=\"cid:hero@example.org\" bgcolor=\"#203040\">");
    attached(&mut dark_fallback);
    // And the picture behind the whole table, over its colour.
    let html = "<table width=600 bgcolor=\"#f4efe6\" background=\"cid:hero@example.org\"><tr><td><p style=\"color:#ffffff\">Autumn sale</p></td></tr></table>";
    let mut table = html_message(0, ("Rowan Ash", "rowan@example.org"), "Autumn", html);
    attached(&mut table);
    in_frame(false, |ctx| {
        for message in [&m, &dark_fallback, &table] {
            let laid = laid(ctx, message, false);
            assert_eq!(behind(&laid).len(), 1);
            assert_eq!(ink_of(&laid, "Autumn sale"), Color32::WHITE);
            // With a dark edge round each letter, so that no picture (a white one) hides it
            // (GHSA-xh67-66vf-wmp6); text that isn't over the picture has none.
            assert_eq!(halo_of(&laid, "Autumn sale"), Some(Color32::BLACK));
            if message.body.html.as_deref().is_some_and(|h| h.contains("Everything else")) {
                assert_eq!(halo_of(&laid, "Everything else"), None);
            }
        }
    });
    // In the dark theme the cream is turned dark and the picture dimmed with it: white stays
    // white (the fork's dark palette writes it as the window's own near-white text colour).
    in_frame(true, |ctx| {
        for message in [&m, &dark_fallback, &table] {
            let ink = ink_of(&laid(ctx, message, false), "Autumn sale");
            assert!(ink.r() >= 0xE0 && ink.g() >= 0xE0 && ink.b() >= 0xE0, "{ink:?}");
        }
    });
}
