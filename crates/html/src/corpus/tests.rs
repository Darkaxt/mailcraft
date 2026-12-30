// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the parser makes of each message of the corpus.

use super::*;
use crate::blocks::tests::check_block;
use crate::{
    Align, Block, BlockKind, Length, MAX_BLOCKS, MAX_CELLS, MAX_INPUT, MAX_TABLE_DEPTH, Marker, Rgb, Span, Table, has_text, images, parse,
    text_blocks, to_text,
};

/// Every block, looking inside tables, in reading order.
fn flat(blocks: &[Block]) -> Vec<&Block> {
    fn walk<'a>(blocks: &'a [Block], out: &mut Vec<&'a Block>) {
        for b in blocks {
            out.push(b);
            if let BlockKind::Table(t) = &b.kind {
                for cell in t.rows.iter().flat_map(|r| &r.cells) {
                    walk(&cell.blocks, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(blocks, &mut out);
    out
}

fn tables(blocks: &[Block]) -> Vec<&Table> {
    flat(blocks)
        .into_iter()
        .filter_map(|b| match &b.kind {
            BlockKind::Table(t) => Some(t),
            _ => None,
        })
        .collect()
}

/// All the text, a block per line.
fn text_of(blocks: &[Block]) -> String {
    flat(blocks).iter().map(|b| b.text()).collect::<Vec<_>>().join("\n")
}

/// The first block whose text starts with `start`.
fn block<'a>(blocks: &'a [Block], start: &str) -> &'a Block {
    flat(blocks).into_iter().find(|b| b.text().starts_with(start)).unwrap_or_else(|| panic!("no block starts with {start:?}\n{}", show(blocks)))
}

/// The span that holds `text`.
fn span<'a>(blocks: &'a [Block], text: &str) -> &'a Span {
    flat(blocks)
        .into_iter()
        .flat_map(|b| &b.spans)
        .find(|s| s.text.contains(text))
        .unwrap_or_else(|| panic!("no span holds {text:?}\n{}", show(blocks)))
}

/// The table one of whose cells holds a block starting with `start`, directly.
fn table_with<'a>(blocks: &'a [Block], start: &str) -> &'a Table {
    tables(blocks)
        .into_iter()
        .find(|t| t.rows.iter().flat_map(|r| &r.cells).any(|c| c.blocks.iter().any(|b| b.text().starts_with(start))))
        .unwrap_or_else(|| panic!("no table holds {start:?}\n{}", show(blocks)))
}

fn depth(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .map(|b| match &b.kind {
            BlockKind::Table(t) => 1 + t.rows.iter().flat_map(|r| &r.cells).map(|c| depth(&c.blocks)).max().unwrap_or(0),
            _ => 0,
        })
        .max()
        .unwrap_or(0)
}

fn cells(blocks: &[Block]) -> usize {
    tables(blocks).iter().map(|t| t.rows.iter().map(|r| r.cells.len()).sum::<usize>()).sum()
}

/// The block tree, a line per block, for reading when a test fails.
fn outline(blocks: &[Block], indent: usize, out: &mut String) {
    for b in blocks {
        let pad = "  ".repeat(indent);
        let head = match &b.kind {
            BlockKind::Table(t) => format!(
                "{} {}x{}{}{}{}{}",
                if t.layout { "layout" } else { "data" },
                t.rows.len(),
                t.columns,
                if t.border { " border" } else { "" },
                if t.outline { " outline" } else { "" },
                t.width.map_or(String::new(), |w| format!(" w={w:?}")),
                t.background.map_or(String::new(), |c| format!(" bg={c:?}")),
            ),
            other => format!("{other:?}"),
        };
        let text: String = b.text().chars().take(60).collect();
        out.push_str(&format!("{pad}{head} q{} s{} {:?} | {text}\n", b.quote, b.space, b.align));
        if let BlockKind::Table(t) = &b.kind {
            for (r, row) in t.rows.iter().enumerate() {
                for (c, cell) in row.cells.iter().enumerate() {
                    out.push_str(&format!(
                        "{pad}  [{r},{c}] span {}x{} bg={:?} w={:?} th={} border={:?}\n",
                        cell.colspan, cell.rowspan, cell.background, cell.width, cell.header, cell.border
                    ));
                    outline(&cell.blocks, indent + 2, out);
                }
            }
        }
    }
}

fn show(blocks: &[Block]) -> String {
    let mut out = String::new();
    outline(blocks, 0, &mut out);
    out
}

#[test]
#[ignore = "prints the block tree of every corpus message, for reading"]
fn print_outlines() {
    for (name, html) in messages() {
        println!("==== {name}\n{}", show(&parse(html)));
    }
    println!("==== hostile colours\n{}", show(&parse(HOSTILE_COLOURS)));
    println!("==== hostile remote\n{}", show(&parse(HOSTILE_REMOTE)));
    println!("==== plain thread\n{}", show(&text_blocks(PLAIN_THREAD)));
}

#[test]
fn every_message_parses_into_sane_blocks() {
    for (name, html) in messages() {
        let blocks = parse(html);
        assert!(has_text(&blocks), "{name}");
        assert!(depth(&blocks) <= 4, "{name}: tables {} deep\n{}", depth(&blocks), show(&blocks));
        assert_eq!(blocks.first().map(|b| b.space), Some(0), "{name}");
        for b in &blocks {
            check_block(b, name);
        }
        // What a style sheet, a title or a comment says is never text.
        let text = text_of(&blocks);
        for never in ["font-family", "mso-", "@media", "@import", "<!--", "endif", "DOCTYPE", "{", "}"] {
            assert!(!text.contains(never), "{name}: {never:?} in the text");
        }
        // Plain text comes out of every message too.
        assert!(to_text(html).len() > 200, "{name}");
    }
}

#[test]
fn outlook_reply() {
    let blocks = parse(OUTLOOK_REPLY);
    // Lines follow each other directly; an empty paragraph is a blank line above the next.
    assert_eq!(blocks.first().map(|b| (b.text(), b.space)), Some(("Hi Owen,".to_string(), 0)));
    assert_eq!(block(&blocks, "Thanks for turning").space, 1);
    assert_eq!((block(&blocks, "Kind regards").space, block(&blocks, "Marta").space), (1, 0));
    assert_eq!((block(&blocks, "Marta Lindqvist").space, block(&blocks, "Pricing Lead").space), (1, 0));
    assert!(block(&blocks, "Pricing Lead").text().contains("Tidewater Freight\nDirect +45"));
    // Its list paragraphs are list items, with real markers instead of the written ones.
    let item = |start: &str| (block(&blocks, start).kind.clone(), block(&blocks, start).space);
    assert_eq!(item("The fuel surcharge"), (BlockKind::ListItem { marker: Marker::Bullet, depth: 0 }, 1));
    assert_eq!(item("Saturday only"), (BlockKind::ListItem { marker: Marker::Bullet, depth: 1 }, 0));
    assert_eq!(item("Who signs"), (BlockKind::ListItem { marker: Marker::Bullet, depth: 0 }, 0));
    assert_eq!(item("Send the two settled"), (BlockKind::ListItem { marker: Marker::Number(1), depth: 0 }, 0));
    assert_eq!(item("Hold Halden"), (BlockKind::ListItem { marker: Marker::Number(2), depth: 0 }, 0));
    let text = text_of(&blocks);
    assert!(!text.contains('·') && !text.contains("1.\u{a0}") && !text.contains("o\u{a0}"), "a written marker is left in the text");
    // Inline formatting from the whitelist.
    assert!(span(&blocks, "4.5%").bold);
    assert_eq!(span(&blocks, "two-hour").color, Some(Rgb(255, 0, 0)));
    assert_eq!(span(&blocks, "The Halden figure is provisional").background, Some(Rgb(255, 255, 0)));
    assert_eq!(span(&blocks, "pricing share").link.as_deref(), Some("https://files.tidewater-freight.example/pricing/q4-lanes"));
    let name = span(&blocks, "Marta Lindqvist");
    assert_eq!((name.bold, name.color, name.size), (true, Some(Rgb(0x1f, 0x38, 0x64)), Some(13)));
    let small = span(&blocks, "This message is for the person");
    assert_eq!((small.color, small.size), (Some(Rgb(128, 128, 128)), Some(11)));
    // The Word table is a data table with a line round every cell.
    let table = table_with(&blocks, "Port Sorrel to Halden");
    assert!(!table.layout && table.border);
    assert_eq!((table.rows.len(), table.columns), (4, 3));
    let head: Vec<_> = table.rows.first().map(|r| r.cells.iter().map(|c| (c.background, c.width)).collect()).unwrap_or_default();
    assert_eq!(head.first(), Some(&(Some(Rgb(0xd9, 0xe2, 0xf3)), Some(Length::Px(180)))));
    assert_eq!(block(&blocks, "1,840.00").align, Align::Right);
    assert_eq!(span(&blocks, "1,020.00").color, Some(Rgb(0xc0, 0, 0)));
    // The logo is a picture of the message's own, with the size it asks for.
    let pictures = images(&blocks);
    assert_eq!(pictures.len(), 1);
    assert_eq!(
        pictures.first().map(|b| (&b.kind, b.text())),
        Some((
            &BlockKind::Image { src: "cid:image001.png@01DC3A1B.5F0C2E40".into(), width: Some(168), height: Some(48), link: None, data: None },
            "Tidewater Freight".to_string()
        ))
    );
    // Each quoted message starts under a rule, with its "From:" block right below.
    let rules: Vec<usize> = blocks.iter().enumerate().filter(|(_, b)| b.kind == BlockKind::Rule).map(|(i, _)| i).collect();
    assert_eq!(rules.len(), 2);
    for i in rules {
        let after = blocks.get(i + 1).unwrap_or_else(|| panic!("nothing after the rule"));
        assert!(after.text().starts_with("From: ") && after.space == 0, "{after:?}");
        assert!(after.text().contains("\nSent: ") && after.text().contains("\nSubject: "));
    }
    assert_eq!(span(&blocks, "Revised schedule attached").color, Some(Rgb(0x1f, 0x49, 0x7d)));
    // As plain text.
    let plain = to_text(OUTLOOK_REPLY);
    for line in [
        "• The fuel surcharge cap",
        "  • Saturday only, as last year",
        "1. Send the two settled lanes",
        "Port Sorrel to Halden | 1,840.00 | 1,915.00",
        "[Tidewater Freight]",
        "----------",
    ] {
        assert!(plain.contains(line), "{line:?} not in:\n{plain}");
    }
}

#[test]
fn gmail_reply() {
    let blocks = parse(GMAIL_REPLY);
    assert!(tables(&blocks).is_empty());
    let quote = |start: &str| block(&blocks, start).quote;
    assert_eq!((quote("Hi Priya"), quote("On Tue, Oct 6")), (0, 0));
    assert_eq!((quote("Morning Kofi"), quote("Where we are"), quote("On Mon, Oct 5, 2026 at 5:40")), (1, 1, 1));
    assert_eq!((quote("Priya, here are my notes"), quote("On Mon, Oct 5, 2026 at 2:02")), (2, 2));
    assert_eq!(quote("How did the call go?"), 3);
    assert_eq!(blocks.iter().map(|b| b.quote).max(), Some(3));
    // A `<div>` per line: lines are tight, `<div><br></div>` is a blank line.
    assert_eq!((block(&blocks, "Yes to both").space, block(&blocks, "See you Thursday").space, block(&blocks, "Kofi").space), (1, 1, 0));
    // Its quote has no margin of its own: the quoted text starts right under "… wrote:".
    assert_eq!(block(&blocks, "Morning Kofi").space, 0);
    assert_eq!(block(&blocks, "Where we are").kind, BlockKind::ListItem { marker: Marker::Number(1), depth: 0 });
    assert_eq!(block(&blocks, "The demo should come").kind, BlockKind::ListItem { marker: Marker::Bullet, depth: 0 });
    assert!(span(&blocks, "before").italic && span(&blocks, "Agenda (draft)").bold);
    assert_eq!(span(&blocks, "the wrong week").background, Some(Rgb(255, 242, 204)));
    assert_eq!(span(&blocks, "written plan").link.as_deref(), Some("https://docs.juniperlabs.example/migration/plan"));
    let small = span(&blocks, "Platform team");
    assert_eq!((small.color, small.size), (Some(Rgb(0x66, 0x66, 0x66)), Some(10)));
    assert!(to_text(GMAIL_REPLY).contains(">>> How did the call go?"));
}

#[test]
fn nothing_remote_or_active_survives() {
    let blocks = parse(HOSTILE_REMOTE);
    let text = text_of(&blocks);
    for shown in ["VISIBLE-ONE", "VISIBLE-TWO", "VISIBLE-THREE", "VISIBLE-FOUR", "VISIBLE-FIVE"] {
        assert!(text.contains(shown), "{shown} is lost\n{}", show(&blocks));
    }
    for never in ["HIDDEN-ONE", "iframe fallback", "fetch(", "document.write", "@import", "evil.example/landing"] {
        assert!(!text.contains(never), "{never:?} is shown");
    }
    // The only addresses left are the pictures' (which are never loaded) and two links that may be followed.
    let links: Vec<String> = flat(&blocks).iter().flat_map(|b| &b.spans).filter_map(|s| s.link.as_deref().map(str::to_string)).collect();
    assert_eq!(links, ["https://evil.example/click", "mailto:someone@elsewhere.example"]);
    let pictures: Vec<&str> = images(&blocks)
        .iter()
        .filter_map(|b| match &b.kind {
            BlockKind::Image { src, .. } => Some(src.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        pictures,
        [
            "https://evil.example/plain.gif",
            "http://evil.example/insecure.gif",
            // Written without its scheme: read as `https`, a stand-in like the others.
            "https://evil.example/schemeless.gif",
            // Written into the message (#533): shown as an attached one is, its content not kept here.
            "data:image/gif",
            "cid:not-attached@evil.example",
            "https://evil.example/lazy.gif",
            "https://evil.example/picture-fallback.jpg",
            "https://evil.example/noscript.gif",
            "https://evil.example/mathml.gif",
        ]
    );
    // Nothing else of the forty-odd addresses in the message is anywhere in the result.
    let kept = format!("{blocks:?}");
    for gone in [
        "track.css",
        "preload.gif",
        "import.css",
        "font.woff2",
        "body-bg.gif",
        "after.gif",
        "payload.js",
        "beacon",
        "written.gif",
        "attr-bg.gif",
        "onload.gif",
        "relative.gif",
        "set-1x.gif",
        "set-2x.gif",
        "base64",
        "secret.png",
        "smb.png",
        "pixel.gif",
        "picture-source.webp",
        "video.mp4",
        "poster.jpg",
        "audio.mp3",
        "object.swf",
        "embed.swf",
        "frame.html",
        "frame2.html",
        "svg-image.png",
        "svg-xlink.png",
        "sprite.svg",
        "input.gif",
        "collect",
        "table-bg.gif",
        "cell-bg.gif",
        "style-bg.gif",
        "shorthand-bg.gif",
        "div-bg.gif",
        "list.gif",
        "cursor.cur",
        "border.png",
        "javascript",
        "vbscript",
        "passwd",
        "ms-msdt",
        "/ping",
        "area",
        "sound.wav",
        "template.gif",
        "comment.gif",
        "cdata.gif",
        "/base/",
    ] {
        assert!(!kept.to_ascii_lowercase().contains(gone), "{gone} survived");
    }
    // The one background colour that came with a picture is kept; its picture is not.
    assert_eq!(
        table_with(&blocks, "VISIBLE-THREE").rows.first().and_then(|r| r.cells.first()).and_then(|c| c.background),
        Some(Rgb(0xff, 0xee, 0xee))
    );
}

#[test]
fn colours_cannot_remove_text() {
    let blocks = parse(HOSTILE_COLOURS);
    let text = text_of(&blocks);
    for shown in [
        "WHITE-ON-NOTHING",
        "BLACK-ON-NOTHING",
        "SURFACE-DARK",
        "SURFACE-LIGHT",
        "WHITE-ON-WHITE",
        "BLACK-ON-BLACK",
        "YELLOW",
        "CYAN",
        "TRANSPARENT",
        "KEYWORD",
        "GREY-ON-GREY",
        "DARK-BOX-PLAIN",
        "DARK-BOX-DARK",
        "DARK-BOX-LINK",
        "LIGHT-BOX-PLAIN",
        "LIGHT-BOX-LIGHT",
        "LIGHT-BOX-LINK",
        "NAVY-HEAD",
        "NAVY-ON-NAVY",
        "YELLOW-ON-YELLOW",
        "GREEN-ON-RED",
        "SMALL",
        "HUGE",
        "HEADING",
        "LIST",
        "QUOTE",
        "PRE",
    ] {
        assert!(text.contains(shown), "{shown} is lost");
    }
    // Text too small to be meant to be read is the one thing not shown.
    assert!(!text.contains("TINY"));
    // The colours are passed on as asked for: whoever paints them sees to the contrast.
    assert_eq!(
        (span(&blocks, "WHITE-ON-WHITE").color, span(&blocks, "WHITE-ON-WHITE").background),
        (Some(Rgb(255, 255, 255)), Some(Rgb(255, 255, 255)))
    );
    assert_eq!(span(&blocks, "TRANSPARENT").color, None);
    assert_eq!((span(&blocks, "SMALL").size, span(&blocks, "HUGE").size), (Some(crate::MIN_FONT_PX), Some(crate::MAX_FONT_PX)));
    let navy = table_with(&blocks, "NAVY-HEAD");
    assert_eq!(navy.background, Some(Rgb(0, 0x33, 0x66)));
}

#[test]
fn hostile_messages_are_bounded() {
    for (name, html) in hostile() {
        assert!(html.len() <= MAX_INPUT * 2, "{name} is {} bytes", html.len());
        let started = std::time::Instant::now();
        let blocks = parse(&html);
        let all = flat(&blocks);
        // Tables are not counted against the cap on blocks: they only hold blocks that were.
        let counted = all.iter().filter(|b| !matches!(b.kind, BlockKind::Table(_))).count();
        assert!(counted <= MAX_BLOCKS, "{name}: {counted} blocks");
        assert!(depth(&blocks) <= MAX_TABLE_DEPTH, "{name}: tables {} deep", depth(&blocks));
        assert!(cells(&blocks) <= MAX_CELLS, "{name}: {} cells", cells(&blocks));
        for b in &blocks {
            check_block(b, name);
        }
        let _ = to_text(&html);
        // Generous: an unoptimised build on a busy machine.
        assert!(started.elapsed().as_secs() < 20, "{name} took {:?}", started.elapsed());
    }
}

#[test]
fn hostile_messages_keep_their_text() {
    let hostile = hostile();
    let text = |name: &str| text_of(&parse(&hostile.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no {name}")).1));
    assert!(text("deep divs").contains("DEEP-DIVS"));
    assert!(
        text("deep quotes").contains("quote level 2999") && text("deep lists").contains("list level 2999") && text("deep boxes").contains("box 2999")
    );
    assert!(text("deep tables").contains("DEEP-TABLES"));
    let absurd = text("absurd sizes");
    for shown in ["FONT-999", "PX-99999", "PT-1E9", "NEGATIVE", "HUGE-PICTURE", "WIDE-PICTURE", "LAST-NUMBER", "ONE-MORE", "ROMAN", "MARGINS"] {
        assert!(absurd.contains(shown), "{shown} is lost from the absurd sizes");
    }
    assert!(!absurd.contains("EM-TINY"));
    let strange = text("strange text");
    for shown in ["BIDI", "ZALGO", "ZERO-WIDTH", "ASTRAL", "NUL ab", "RTL"] {
        assert!(strange.contains(shown), "{shown} is lost from the strange text");
    }
    assert!(text("one row").matches('x').count() > 1_000);
    assert!(text("many spans").contains("s19999 "));
}

/// The crates a crate of the workspace depends on, as Cargo resolved them in `Cargo.lock`:
/// whatever the manifest calls them, for whichever platform, for building and for its tests too.
fn dependencies(krate: &str) -> Vec<String> {
    let lock = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock")).unwrap();
    let entry = lock
        .split("[[package]]")
        .find(|entry| entry.lines().any(|line| line == format!("name = \"{krate}\"")))
        .unwrap_or_else(|| panic!("{krate} is not in Cargo.lock"));
    let mut names: Vec<String> = entry
        .lines()
        .skip_while(|line| *line != "dependencies = [")
        .skip(1)
        .take_while(|line| *line != "]")
        // `"name"`, or `"name version"` or `"name version (source)"` when two versions are locked.
        .filter_map(|line| line.trim().trim_matches(['"', ',']).split(' ').next().map(String::from))
        .collect();
    names.sort();
    names
}

/// There is no way to fetch anything from here: the crate has no dependency that could, and its
/// own code names nothing that opens a socket, a file or a process.
#[test]
fn this_crate_has_no_way_to_fetch_anything() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let why = "a new dependency: can it reach the network?";
    assert_eq!(dependencies("mailcraft-html"), ["mailcraft-link", "mailcraft-names", "proptest", "serde", "serde_json"], "{why}");
    // `mailcraft-link` only reads an address and `mailcraft-names` only cleans text, and neither
    // brings in a crate that could fetch: `unicode-segmentation` is Unicode's tables of where a
    // letter ends, and depends on nothing. (`proptest` is a dev-dependency in each manifest, and
    // `serde_json` one here, to weigh what the blocks come to written out; the lock lists both
    // kinds alike.)
    assert_eq!(dependencies("mailcraft-link"), ["mailcraft-names", "proptest"], "{why}");
    assert_eq!(dependencies("mailcraft-names"), ["proptest", "unicode-segmentation"], "{why}");
    assert!(dependencies("unicode-segmentation").is_empty(), "{why}");
    let mut files = vec![root.join("src")];
    let mut checked = 0;
    while let Some(path) = files.pop() {
        if path.is_dir() {
            files.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
        } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("corpus/tests.rs") {
            let code = std::fs::read_to_string(&path).unwrap();
            for forbidden in ["std::net", "TcpStream", "UdpSocket", "std::process", "std::fs", "File::", "reqwest", "ureq", "hyper::", "curl"] {
                assert!(!code.contains(forbidden), "{} names {forbidden}", path.display());
            }
            checked += 1;
        }
    }
    assert!(checked >= 6, "only {checked} source files were found");
}

/// #598: hostile style sheets cost little: each of the generated ones is parsed, fast.
#[test]
fn hostile_style_sheets_are_bounded() {
    for (name, html) in hostile().into_iter().filter(|(name, _)| name.starts_with("sheet")) {
        let started = std::time::Instant::now();
        let blocks = parse(&html);
        assert!(blocks.len() <= MAX_BLOCKS + 1, "{name}");
        let parsed = started.elapsed();
        let started = std::time::Instant::now();
        let _ = to_text(&html);
        println!("{name}: parse {parsed:?}, to_text {:?}", started.elapsed());
        // (Well under a second each in a release build. The bound is for a debug one on a single
        // logical processor, as the gated build runs, with the machine busy: 4.5 s was seen there
        // (v0.12.13). A runaway sheet takes minutes.)
        assert!(parsed.as_secs() < 10 && started.elapsed().as_secs() < 10, "{name}: {parsed:?}");
    }
}
