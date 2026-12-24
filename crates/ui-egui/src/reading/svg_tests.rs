// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #565: a message's SVG pictures are drawn when they are plain drawings, with nothing they refer
//! to ever fetched or read; anything else, and a drawing made to take the window down (by its
//! size, its depth, its copies or its layers), is a broken picture, quickly.

use std::time::{Duration, Instant};

use mailcraft_engine::Session;
use mailcraft_model::{Address, Attachment, Body, Mailbox, Message};
use serde_json::json;

use super::images::{self, Pictures};
use super::svg::{self, MAX_SHAPES, MAX_SVG_BYTES, MAX_SVG_DEPTH};
use crate::{MailApp, Services};

const NOW: i64 = 1_791_993_600;
const NS: &str = "xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink'";
const GREEN: [u8; 4] = [0x2e, 0x8b, 0x57, 0xff];

/// A drawing `w`×`h` of `body`, on a green ground.
fn drawing(w: u32, h: u32, body: &str) -> Vec<u8> {
    format!("<svg {NS} width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='#2e8b57'/>{body}</svg>").into_bytes()
}

fn pixel(image: &egui::ColorImage, x: usize, y: usize) -> [u8; 4] {
    image.pixels[y * image.size[0] + x].to_array()
}

/// Whether any pixel of the image is red (what every file or address a test offers is drawn in).
fn any_red(image: &egui::ColorImage) -> bool {
    image.pixels.iter().any(|c| {
        let [r, g, b, _] = c.to_array();
        r > 0xc0 && g < 0x40 && b < 0x40
    })
}

/// Whether `data` is refused, quickly: no size, no picture.
fn refused(data: &[u8]) -> bool {
    let start = Instant::now();
    let refused = images::probe(data).is_none() && images::decode(data, 512, 512).is_none();
    assert!(start.elapsed() < Duration::from_secs(3), "took {:?}", start.elapsed());
    refused
}

fn b64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    bytes
        .chunks(3)
        .flat_map(|group| {
            let n = group.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
            (0..4).map(move |i| if i <= group.len() { char::from(ABC[(n >> (18 - 6 * i) & 63) as usize]) } else { '=' })
        })
        .collect()
}

#[test]
fn an_svg_is_drawn() {
    let data = drawing(20, 10, "");
    assert!(svg::is_svg(&data));
    assert_eq!(images::probe(&data), Some([20, 10]));
    let image = images::decode(&data, 2048, 20).unwrap();
    assert_eq!(image.size, [20, 10]);
    assert_eq!(pixel(&image, 10, 5), GREEN);
    // A viewBox alone gives the size; what is outside the drawing is clear.
    let data = format!("<svg {NS} viewBox='0 0 40 20'><circle cx='10' cy='10' r='8' fill='#2e8b57'/></svg>").into_bytes();
    assert_eq!(images::probe(&data), Some([40, 20]));
    let image = images::decode(&data, 2048, 40).unwrap();
    assert_eq!(pixel(&image, 10, 10), GREEN);
    assert_eq!(pixel(&image, 30, 10)[3], 0);
}

/// Drawings that refer to `address` every way a drawing can: the first is a plain drawing whose
/// paint names it (drawn, that left out); the rest have what is not allowed.
fn referring_to(address: &str) -> Vec<Vec<u8>> {
    [
        format!("<rect width='40' height='40' fill='url({address}/f.svg#p) #2e8b57'/>"),
        format!("<rect width='40' height='40' clip-path='url({address}/c.svg#c)'/>"),
        format!("<style>@import url('{address}/sheet.css'); @font-face {{ font-family: X; src: url('{address}/font.woff') }}</style>"),
        format!("<image href='{address}/a.svg' width='40' height='40'/><image xlink:href='{address}/b.png' width='40' height='40'/>"),
        format!("<use href='{address}/d.svg#r'/><use xlink:href='{address}/e.svg#r'/>"),
        format!("<filter id='fi'><feImage href='{address}/g.svg'/></filter><rect width='40' height='40' filter='url(#fi)'/>"),
        format!("<linearGradient id='g' href='{address}/h.svg#g'/><rect width='40' height='40' fill='url(#g)'/>"),
        "<text font-family='X'>words</text>".to_string(),
    ]
    .iter()
    .map(|body| drawing(40, 40, body))
    .collect()
}

#[test]
fn nothing_an_svg_refers_to_on_the_web_is_fetched() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    for address in [format!("http://127.0.0.1:{port}"), format!("https://127.0.0.1:{port}"), format!("//127.0.0.1:{port}")] {
        let drawings = referring_to(&address);
        // Drawn, with what it names on the web taken as no paint.
        assert!(images::decode(&drawings[0], 2048, 40).is_some(), "{address}");
        for data in &drawings[1..] {
            assert!(refused(data), "{address}: {}", String::from_utf8_lossy(data));
        }
    }
    // Nobody came: nothing was asked of the server.
    match listener.accept() {
        Err(e) => assert_eq!(e.kind(), std::io::ErrorKind::WouldBlock),
        Ok((_, from)) => panic!("an SVG made a connection from {from}"),
    }
}

#[test]
fn no_file_an_svg_refers_to_is_read() {
    // A red drawing on this computer, named every way a drawing could name it.
    let dir = std::env::temp_dir().join(format!("mailcraft-svg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("red.svg");
    std::fs::write(&file, format!("<svg {NS} width='40' height='40'><rect width='40' height='40' fill='red'/></svg>")).unwrap();
    // As usvg would load it on its own (it draws it in red: proved here, so that the rest of the
    // test proves something).
    let path = file.to_string_lossy().replace('\\', "/");
    let mut loads = resvg::usvg::Options { resources_dir: Some(dir.clone()), ..Default::default() };
    loads.image_href_resolver = resvg::usvg::ImageHrefResolver::default();
    let tree = resvg::usvg::Tree::from_data(&drawing(40, 40, &format!("<image href='{path}' width='40' height='40'/>")), &loads).unwrap();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(40, 40).unwrap();
    resvg::render(&tree, resvg::tiny_skia::Transform::default(), &mut pixmap.as_mut());
    assert_eq!(pixmap.pixel(20, 20).map(|p| [p.red(), p.green(), p.blue()]), Some([255, 0, 0]), "usvg's own resolver reads files");
    let red = b64(format!("<svg {NS} width='40' height='40'><rect width='40' height='40' fill='red'/></svg>").as_bytes());
    let names = [path.clone(), file.to_string_lossy().into_owned(), format!("file:///{}", path.trim_start_matches('/')), "red.svg".into()];
    for name in names.iter().map(String::as_str).chain([format!("data:image/svg+xml;base64,{red}").as_str()]) {
        for body in [
            format!("<image href='{name}' width='40' height='40'/>"),
            format!("<image xlink:href='{name}' width='40' height='40'/>"),
            format!("<filter id='f'><feImage href='{name}'/></filter><rect width='40' height='40' filter='url(#f)'/>"),
            format!("<rect width='40' height='40' fill='url({name}#p) #2e8b57'/>"),
        ] {
            // Refused, or drawn without it.
            assert!(images::decode(&drawing(40, 40, &body), 2048, 40).is_none_or(|image| !any_red(&image)), "{body}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn words_scripts_and_animation_are_not_allowed() {
    // No font is looked for, so a drawing with words would be shown without them: refused.
    assert!(refused(&drawing(40, 20, "<text x='0' y='18' font-size='30' fill='red'>MMMM</text>")));
    // Nothing runs, and a drawing that says something should is not shown.
    assert!(refused(&drawing(20, 20, "<script>while(true){}</script>")));
    assert!(refused(&drawing(20, 20, "<rect width='20' height='20' fill='#2e8b57' onload='alert(1)'/>")));
    assert!(refused(&drawing(20, 20, "<rect width='20' height='20'><animate attributeName='fill' to='red' dur='1s'/></rect>")));
}

#[test]
fn entities_are_refused_and_a_plain_document_type_is_not() {
    let laughs = format!(
        "<?xml version='1.0'?><!DOCTYPE svg [<!ENTITY a 'lol'>{}]><svg {NS} width='1' height='1'><desc>&j;</desc></svg>",
        (b'b'..=b'j').map(|c| format!("<!ENTITY {} '{}'>", char::from(c), format!("&{};", char::from(c - 1)).repeat(10))).collect::<String>()
    );
    assert!(refused(laughs.as_bytes()));
    // One entity, however harmless, is refused: none is ever expanded; so is any internal subset.
    assert!(refused(format!("<!DOCTYPE svg [<!ENTITY ns 'http://www.w3.org/2000/svg'>]><svg {NS} width='1' height='1'/>").as_bytes()));
    assert!(refused(format!("<!DOCTYPE svg [<!entity x SYSTEM 'file:///etc/passwd'>]><svg {NS} width='1' height='1'>&x;</svg>").as_bytes()));
    assert!(refused(format!("<!DOCTYPE svg [<!ATTLIST svg x CDATA ']>'>]><svg {NS} width='8' height='8'/>").as_bytes()));
    // What drawing programs write before a drawing is fine.
    let plain = format!(
        "<?xml version='1.0' encoding='UTF-8'?>\n<!-- Generator: a drawing program -->\n<!DOCTYPE svg PUBLIC '-//W3C//DTD SVG 1.1//EN' \
         'http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd'>\n{}",
        String::from_utf8(drawing(8, 8, "")).unwrap()
    );
    assert_eq!(images::probe(plain.as_bytes()), Some([8, 8]));
}

#[test]
fn a_packed_svg_is_not_unpacked() {
    // svgz: what would be unpacked could be any size. Not an SVG by its bytes, and not read as one.
    let packed = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03\xb3\x29\x2e\x4b\x57\x00\x00";
    assert!(!svg::is_svg(packed));
    assert!(refused(packed));
}

#[test]
fn an_svg_over_the_caps_is_refused() {
    // Too many bytes.
    let big = drawing(8, 8, &format!("<desc>{}</desc>", "x".repeat(MAX_SVG_BYTES)));
    assert!(refused(&big));
    // Too many elements, too many shapes.
    assert!(refused(&drawing(8, 8, &"<g/>".repeat(30_000))));
    assert!(refused(&drawing(8, 8, &"<path d='M0 0h1'/>".repeat(MAX_SHAPES as usize + 1))));
    // Too deep, however deep.
    let deep = |n: usize| drawing(8, 8, &format!("{}{}", "<g>".repeat(n), "</g>".repeat(n)));
    assert!(refused(&deep(30_000)));
    assert!(refused(&deep(MAX_SVG_DEPTH + 1)));
    // A drawing of no size.
    assert!(refused(format!("<svg {NS} width='0' height='10'/>").as_bytes()));
    assert!(refused(format!("<svg {NS} width='-5' height='10'/>").as_bytes()));
}

/// Review finding 4: copies counted by the elements written, not the elements drawn (through
/// `<use>`, a clip, or what a group gives the shapes in it).
#[test]
fn review_4_copies_are_bounded_by_what_is_drawn() {
    // Under every bound counted by the elements written: a group of 600 shapes painted with a
    // gradient of 500 stops, drawn 60 times, is 18 million stops copied. `<use>` is not allowed.
    let gradient = format!("<linearGradient id='g'>{}</linearGradient>", "<stop offset='0' stop-color='#2e8b57'/>".repeat(500));
    let group = format!("<g id='a' fill='url(#g)'>{}</g>", "<rect width='1' height='1'/>".repeat(600));
    assert!(refused(&drawing(8, 8, &format!("<defs>{gradient}{group}</defs>{}", "<use href='#a'/>".repeat(60)))));
    // A gradient of many stops given by a group to many shapes: each shape copies the stops.
    let gradient = format!("<linearGradient id='g'>{}</linearGradient>", "<stop offset='0' stop-color='#2e8b57'/>".repeat(3_000));
    assert!(refused(&drawing(8, 8, &format!("{gradient}<g fill='url(#g)'>{}</g>", "<rect width='1' height='1'/>".repeat(1_000)))));
    // A clip of a path of many segments given to many elements. Clips are not allowed.
    let clip = format!("<clipPath id='c' clipPathUnits='objectBoundingBox'><path d='M0 0{}v1z'/></clipPath>", "h1".repeat(20_000));
    assert!(refused(&drawing(8, 8, &format!("{clip}{}", "<rect width='1' height='1' clip-path='url(#c)'/>".repeat(1_000)))));
    // Patterns and masks that copy themselves for what inherits them.
    let mut patterns = String::from("<pattern id='p0' width='1' height='1'><rect width='1' height='1'/></pattern>");
    for k in 1..=10 {
        patterns += &format!(
            "<pattern id='p{k}' width='1' height='1'><g fill='url(#p{})'>{}</g></pattern>",
            k - 1,
            "<rect width='1' height='1'/>".repeat(10)
        );
    }
    assert!(refused(&drawing(8, 8, &format!("<defs>{patterns}</defs><rect width='8' height='8' fill='url(#p10)'/>"))));
    let mask = format!("<mask id='m'>{}</mask>", "<rect width='1' height='1'/>".repeat(2_000));
    assert!(refused(&drawing(
        8,
        8,
        &format!("<defs>{mask}</defs><g mask='url(#m)'>{}</g>", "<rect width='1' height='1' mask='inherit'/>".repeat(2_000))
    )));
}

/// A small generator of the same numbers every run (xorshift).
struct Junk(u64);

impl Junk {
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

#[test]
fn arbitrary_and_damaged_svgs_never_panic() {
    let mut junk = Junk(0x5851_f42d_4c95_7f2d);
    let good = drawing(
        16,
        16,
        "<defs><linearGradient id='g'><stop offset='0' stop-color='red'/></linearGradient>\
         <radialGradient id='r' fx='.2' spreadMethod='reflect'><stop offset='.5' style='stop-color:#00f'/></radialGradient></defs>\
         <path d='M1 1 L15 15 Q 8 0 1 15 Z A 3 3 0 1 1 9 9' fill='url(#g)' stroke='url(#r)' stroke-width='3' opacity='.5'/>\
         <g transform='rotate(30) scale(2,-1)' style='fill:url(#g)'><ellipse rx='3' ry='2'/><polyline points='1,1 2,3 4,1'/></g>",
    );
    let pieces = ["<", ">", "/", "'", "=", " ", "<g>", "</g>", "url(#", "#g", "href='#c'", "<!--", "]]>", "<![CDATA[", "&amp;", "&#x0;", "e9", "-"];
    for round in 0..600 {
        let mut data = if round % 3 == 0 { format!("<svg {NS} ").into_bytes() } else { good.clone() };
        for _ in 0..1 + junk.below(6) {
            let at = junk.below(data.len() + 1);
            if junk.below(2) == 0 {
                let piece = pieces[junk.below(pieces.len())].as_bytes();
                data.splice(at..at, piece.iter().copied());
            } else if at < data.len() {
                data[at] = junk.next() as u8;
            }
        }
        if round % 5 == 0 {
            let keep = junk.below(data.len());
            data.truncate(keep);
        }
        let _ = images::probe(&data);
        if let Some(image) = images::decode(&data, 128, 128) {
            assert!(image.size[0] <= 128 && image.size[1] <= 128);
        }
    }
}

/// A message with one picture, `src`, and the attachment it may refer to.
fn message(src: &str, attachment: Option<Vec<u8>>) -> Message {
    Message {
        from: Address::new("A", "a@example.org"),
        to: vec![Address::new("Avery Quinn", "avery@lumen-works.example")],
        subject: "A drawing".into(),
        date: NOW - 3_600,
        received: NOW - 3_600,
        read: true,
        body: Body { text: String::new(), html: Some(format!("<p>Before</p><img src=\"{src}\" width=40 height=20><p>After</p>")) },
        attachments: attachment
            .map(|data| {
                vec![Attachment { content_id: "logo@example.org".into(), inline: true, ..Attachment::new("logo.svg", "image/svg+xml", data) }]
            })
            .unwrap_or_default(),
        ..Message::default()
    }
}

/// How many pictures the window keeps and how many it has a texture for, once `m` is shown.
fn shown(m: Message) -> (usize, usize) {
    let mut mailbox = Mailbox::with_local_account("Avery Quinn", "avery@lumen-works.example");
    let inbox = mailbox.inbox().unwrap();
    let mut m = m;
    m.folder = inbox;
    let id = mailbox.add_message(m).unwrap();
    let mut app = MailApp::new(Session::at(mailbox, NOW, 0), Services::default());
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    // The window's clock goes no faster than the wait below: at the harness's own quarter of a second
    // a frame, a drawing is given up on after forty frames, before a busy machine has drawn it.
    let mut harness = egui_kittest::Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_step_dt(0.005)
        .build_ui_state(
            |ui, app: &mut MailApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
    harness.run_steps(3);
    harness.state_mut().execute("mail.select", json!({"id": id})).unwrap();
    // A drawing is drawn on a thread of its own: frames go on until it has come, or for a while.
    for _ in 0..600 {
        harness.run_steps(1);
        if Pictures::of(&harness.ctx).lock().unwrap().counts().1 > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run_steps(2);
    let pictures = Pictures::of(&harness.ctx);
    let pictures = pictures.lock().unwrap();
    pictures.counts()
}

#[test]
fn a_drawing_is_never_drawn_on_the_windows_thread() {
    let ctx = egui::Context::default();
    let mut pictures = Pictures::default();
    let data = std::sync::Arc::new(drawing(40, 20, ""));
    let shown = egui::vec2(40.0, 20.0);
    // Asked for, it is pending: it is being drawn elsewhere, and the window goes on.
    assert!(matches!(pictures.texture(&ctx, &data, shown), images::Picture::Pending));
    // A raster picture asked for meanwhile is decoded as before.
    let png = std::sync::Arc::new(super::tests::png(8, 8));
    assert!(matches!(pictures.texture(&ctx, &png, egui::vec2(8.0, 8.0)), images::Picture::Ready(_)));
    let start = Instant::now();
    let texture = loop {
        if let images::Picture::Ready(texture) = pictures.texture(&ctx, &data, shown) {
            break texture;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "never drawn");
        std::thread::sleep(Duration::from_millis(5));
    };
    // Drawn for the width it is shown at (in steps of 64 pixels), its shape kept.
    assert!(texture.size()[0] >= 40 && texture.size()[0] == 2 * texture.size()[1], "{:?}", texture.size());
    // One that can't be drawn comes back as a stand-in, the same way.
    let broken = std::sync::Arc::new(b"<svg xmlns='http://www.w3.org/2000/svg'><rect></svg>".to_vec());
    let start = Instant::now();
    while !matches!(pictures.texture(&ctx, &broken, shown), images::Picture::Failed) {
        assert!(start.elapsed() < Duration::from_secs(5), "never settled");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn an_attached_svg_is_shown_in_the_message() {
    assert_eq!(shown(message("cid:logo@example.org", Some(drawing(40, 20, "")))), (1, 1));
    // A damaged one is a stand-in.
    assert_eq!(shown(message("cid:logo@example.org", Some(b"<svg><rect></svg>".to_vec()))).1, 0);
}
