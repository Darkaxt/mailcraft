// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::{Insets, LineHeight, MAX_BOX_PX, MAX_FONT_PX, MAX_LINE_HEIGHT, MAX_LINE_PX, MAX_RADIUS_PX, MIN_FONT_PX, MIN_LINE_HEIGHT};

fn para(text: &str) -> Block {
    Block::new(BlockKind::Paragraph, vec![Span::plain(text)])
}

fn hex(c: Rgb) -> String {
    format!("{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// A span's text with its formatting in front: `[B#ff0000^16:text→url]`.
fn span_text(s: &Span) -> String {
    let mut marks = String::new();
    for (on, mark) in [(s.bold, 'B'), (s.italic, 'I'), (s.underline, 'U'), (s.strike, 'S'), (s.code, 'C'), (s.bare, 'N')] {
        if on {
            marks.push(mark);
        }
    }
    if let Some(c) = s.color {
        marks.push_str(&format!("#{}", hex(c)));
    }
    if let Some(c) = s.background {
        marks.push_str(&format!("@{}", hex(c)));
    }
    if let Some(size) = s.size {
        marks.push_str(&format!("^{size}"));
    }
    match (&s.link, marks.is_empty()) {
        (Some(url), _) => format!("[{marks}:{}→{url}]", s.text),
        (None, false) => format!("[{marks}:{}]", s.text),
        (None, true) => s.text.clone(),
    }
}

/// One block as `kind|text` (`kind|q1|text` when quoted, `kind.c` centred, `kind.r` right-aligned).
/// A table is `data[(cell)(cell)][(cell)]` or `layout…`, with `.c`, `+border`, `+outline`, `w=…`
/// and `bg=…` after the word, a cell's background as `(@rrggbb …)`, and its blocks joined by ` ; `.
fn dump_block(b: &Block) -> String {
    let align = match b.align {
        Align::Left => "",
        Align::Center => ".c",
        Align::Right => ".r",
    };
    let kind = match &b.kind {
        BlockKind::Paragraph => "p".to_string(),
        BlockKind::Heading(n) => format!("h{n}"),
        BlockKind::ListItem { marker: Marker::Number(n), depth } => format!("ol{depth}#{n}"),
        BlockKind::ListItem { marker: Marker::Label(l), depth } => format!("ol{depth}#{l}"),
        BlockKind::ListItem { marker: Marker::Bullet, depth } => format!("ul{depth}"),
        BlockKind::ListItem { marker: Marker::None, depth } => format!("li{depth}"),
        BlockKind::Preformatted => "pre".to_string(),
        BlockKind::Rule => "hr".to_string(),
        BlockKind::Image { src, width, height, .. } => match (width, height) {
            (Some(w), Some(h)) => format!("img({src} {w}x{h})"),
            (Some(w), None) => format!("img({src} {w}x)"),
            _ => format!("img({src})"),
        },
        BlockKind::Table(t) => {
            let mut out = format!("{}{align}{}", if t.layout { "layout" } else { "data" }, if t.inline { ".inline" } else { "" });
            if t.border {
                out.push_str("+border");
            }
            if t.outline {
                out.push_str("+outline");
            }
            match t.width {
                Some(Length::Px(w)) => out.push_str(&format!(" w={w}")),
                Some(Length::Percent(w)) => out.push_str(&format!(" w={w}%")),
                None => {}
            }
            if let Some(bg) = t.background {
                out.push_str(&format!(" bg={}", hex(bg)));
            }
            for row in &t.rows {
                out.push('[');
                for cell in &row.cells {
                    out.push('(');
                    if cell.header {
                        out.push_str("th ");
                    }
                    if cell.colspan > 1 {
                        out.push_str(&format!("x{} ", cell.colspan));
                    }
                    if let Some(bg) = cell.background {
                        out.push_str(&format!("@{} ", hex(bg)));
                    }
                    if cell.border.any() {
                        out.push('+');
                        for (on, side) in [(cell.border.top, 't'), (cell.border.right, 'r'), (cell.border.bottom, 'b'), (cell.border.left, 'l')] {
                            if on {
                                out.push(side);
                            }
                        }
                        out.push(' ');
                    }
                    out.push_str(&cell.blocks.iter().map(dump_block).collect::<Vec<_>>().join(" ; "));
                    out.push(')');
                }
                out.push(']');
            }
            return if b.quote > 0 { format!("{out}|q{}", b.quote) } else { out };
        }
    };
    let text: String = b.spans.iter().map(span_text).collect();
    if b.quote > 0 { format!("{kind}{align}|q{}|{text}", b.quote) } else { format!("{kind}{align}|{text}") }
}

fn dump(html: &str) -> Vec<String> {
    parse(html).iter().map(dump_block).collect()
}

/// The blank lines above each top-level block.
fn spaces(html: &str) -> Vec<u8> {
    parse(html).iter().map(|b| b.space).collect()
}

/// Every text in the blocks, looking inside tables.
fn all_text(blocks: &[Block]) -> String {
    let mut out = String::new();
    for b in blocks {
        match &b.kind {
            BlockKind::Table(t) => {
                for cell in t.rows.iter().flat_map(|r| &r.cells) {
                    out.push_str(&all_text(&cell.blocks));
                }
            }
            _ => {
                out.push_str(&b.text());
                out.push('\n');
            }
        }
    }
    out
}

/// The deepest tables nest in the blocks.
fn table_depth(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .map(|b| match &b.kind {
            BlockKind::Table(t) => 1 + t.rows.iter().flat_map(|r| &r.cells).map(|c| table_depth(&c.blocks)).max().unwrap_or(0),
            _ => 0,
        })
        .max()
        .unwrap_or(0)
}

fn count_cells(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .map(|b| match &b.kind {
            BlockKind::Table(t) => t.rows.iter().flat_map(|r| &r.cells).map(|c| 1 + count_cells(&c.blocks)).sum(),
            _ => 0,
        })
        .sum()
}

#[test]
fn plain_text_and_paragraphs() {
    assert_eq!(parse("Hello"), [para("Hello")]);
    assert_eq!(dump("<p>One</p><p>Two</p>"), ["p|One", "p|Two"]);
    assert_eq!(dump("<div>One</div>Two<div>Three</div>"), ["p|One", "p|Two", "p|Three"]);
    assert_eq!(parse(""), []);
    assert_eq!(parse("   \n\t "), []);
}

#[test]
fn white_space_collapses() {
    assert_eq!(parse("<p>  Hello \n\t  big   world  </p>"), [para("Hello big world")]);
    assert_eq!(dump("<p>a <b> b </b> c</p>"), ["p|a [B:b ]c"]);
    assert_eq!(dump("<p>a<b> b</b></p>"), ["p|a[B: b]"]);
    // No-break spaces do not collapse.
    assert_eq!(parse("<p>a&nbsp;&nbsp;b</p>"), [para("a\u{a0}\u{a0}b")]);
}

/// White space kept in front of the text is not read again at each newline after a picture, nor
/// at each element that could be a box: a sender can write 2 MB of it.
#[test]
fn hostile_kept_white_space_is_linear() {
    let n = 200_000;
    let (spaces, newlines) = (" ".repeat(n), "\n".repeat(n));
    for (value, before) in [("pre-wrap", "<img src='cid:x'>"), ("pre-line", "<img src='cid:x'>"), ("pre-wrap", "")] {
        let boxes = "<a style='display:inline-block;padding:9px;background:#123456'>x</a>".repeat(20_000);
        for rest in [newlines.as_str(), &"<br>".repeat(n), &" \n".repeat(n), &boxes, &"<img src='cid:x'> \n".repeat(20_000)] {
            let html = format!("<div style='white-space:{value}'>{before}{spaces}\u{a0}a{rest}b</div>");
            let started = std::time::Instant::now();
            let blocks = parse(&html);
            let took = started.elapsed();
            assert!(!blocks.is_empty());
            assert!(took < std::time::Duration::from_secs(10), "{value} {before:?} {:?} took {took:?}", rest.get(..20));
        }
    }
}

#[test]
fn entities_decode_in_text() {
    assert_eq!(parse("<p>Tom &amp; Jerry &lt;3 &copy; 2026 &#8212; caf&eacute;</p>"), [para("Tom & Jerry <3 © 2026 — café")]);
    assert_eq!(parse("AT&T & co"), [para("AT&T & co")]);
}

#[test]
fn inline_formatting() {
    assert_eq!(dump("<b>bold</b> <i>it</i> <u>un</u> <s>st</s> <code>co</code>"), ["p|[B:bold] [I:it] [U:un] [S:st] [C:co]"]);
    assert_eq!(dump("<strong>a</strong><em>b</em><strike>c</strike><del>d</del><tt>e</tt><kbd>f</kbd>"), ["p|[B:a][I:b][S:cd][C:ef]"]);
    assert_eq!(dump("<b><i>both</i> bold</b> none"), ["p|[BI:both][B: bold] none"]);
    assert_eq!(dump("<span style='color:red'>a</span><font size=2>b</font>"), ["p|[#ff0000:a][^13:b]"]);
}

#[test]
fn misnested_and_stray_inline_tags() {
    assert_eq!(dump("<b>a<i>b</b>c</i>d"), ["p|[B:a][BI:b][I:c]d"]);
    assert_eq!(dump("</b></i>plain</u>"), ["p|plain"]);
    // As in a browser, an open <b> carries into the next paragraph.
    assert_eq!(dump("<p><b>a</p><p>b</b>c</p>"), ["p|[B:a]", "p|[B:b]c"]);
    // A span does not: it ends with the block it is in.
    assert_eq!(dump("<div><span style='color:red'>a</div><div>b</div>"), ["p|[#ff0000:a]", "p|b"]);
    // An end tag that would close a block opened inside the span is ignored.
    assert_eq!(dump("<span style='color:red'>a<div>b</span>c</div>d"), ["p|[#ff0000:a]", "p|[#ff0000:bc]", "p|[#ff0000:d]"]);
}

#[test]
fn links_keep_only_safe_urls() {
    assert_eq!(dump(r#"<a href="https://example.org/a?x=1&amp;y=2">go</a>"#), ["p|[:go→https://example.org/a?x=1&y=2]"]);
    assert_eq!(dump(r#"<a href=" mailto:ada@example.org ">mail</a>"#), ["p|[:mail→mailto:ada@example.org]"]);
    assert_eq!(dump(r#"<a href="javascript:alert(1)">x</a>"#), ["p|x"]);
    assert_eq!(dump(r#"<a href="JAVA&#9;SCRIPT:alert(1)">x</a>"#), ["p|x"]);
    assert_eq!(dump(r#"<a href="data:text/html,hi">x</a><a href="/rel">y</a><a name=top>z</a>"#), ["p|xyz"]);
    assert_eq!(
        dump(r#"<a href="https://example.org"><b>bold</b> link</a> after"#),
        ["p|[B:bold→https://example.org][: link→https://example.org] after"]
    );
    // A second <a> replaces the first; </a> ends the link.
    assert_eq!(dump(r#"<a href="https://a.example">a<a href="https://b.example">b</a>c"#), ["p|[:a→https://a.example][:b→https://b.example]c"]);
}

#[test]
fn line_breaks() {
    assert_eq!(parse("a<br>b<br/>c"), [para("a\nb\nc")]);
    assert_eq!(parse("<p>a <br> b</p>"), [para("a\nb")]);
    assert_eq!(parse("<br><br>a<br><br>b<br><br>"), [para("a\n\nb")]);
    assert_eq!(dump("<p>a<br></p><br><p>b</p>"), ["p|a", "p|b"]);
    assert_eq!(parse("a</br>b"), [para("a\nb")]);
}

#[test]
fn headings() {
    assert_eq!(dump("<h1>Title</h1><p>text</p><h3>Sub <i>x</i></h3><h6>six</h6>"), ["h1|[B:Title]", "p|text", "h3|[B:Sub ][BI:x]", "h6|[B:six]"]);
    assert_eq!(dump("<h2>a<h3>b</h3>c"), ["h2|[B:a]", "h3|[B:b]", "p|c"]);
    assert_eq!(dump("<h2>a</h4>b"), ["h2|[B:a]", "p|b"]);
    // A heading is bold unless it says it is not.
    assert_eq!(dump("<h1 style='font-weight:normal'>light</h1><h2 style='font-weight:400'>too <b>but</b></h2>"), ["h1|light", "h2|too [B:but]"]);
    assert_eq!(dump("<h2 align=center style='color:#036'>News</h2>"), ["h2.c|[B#003366:News]"]);
}

#[test]
fn lists() {
    assert_eq!(dump("<ul><li>a</li><li>b</li></ul>"), ["ul0|a", "ul0|b"]);
    assert_eq!(dump("<ol><li>a<li>b<li>c</ol>after"), ["ol0#1|a", "ol0#2|b", "ol0#3|c", "p|after"]);
    assert_eq!(dump("<ol start=5><li>a</li><li>b</li></ol>"), ["ol0#5|a", "ol0#6|b"]);
    assert_eq!(dump("<ol start='-3'><li>a</li></ol><ol start=99999999999><li>b</li></ol>"), ["ol0#1|a", "ol0#1|b"]);
    assert_eq!(dump("<li>stray</li>"), ["ul0|stray"]);
    assert_eq!(dump("<ul><li></li><li> </li><li>x</li></ul>"), ["ul0|x"]);
}

#[test]
fn nested_lists() {
    let html = "<ul><li>a<ul><li>a1</li><li>a2<ol><li>deep</li></ol></li></ul></li><li>b</li></ul>";
    assert_eq!(dump(html), ["ul0|a", "ul1|a1", "ul1|a2", "ol2#1|deep", "ul0|b"]);
    assert_eq!(dump("<ol><li>one<ol><li>inner</li></ol></li><li>two</li></ol>"), ["ol0#1|one", "ol1#1|inner", "ol0#2|two"]);
    // Paragraphs inside an item: the first carries the marker, the rest stay under it.
    assert_eq!(dump("<ul><li><p>first</p><p>second</p></li><li>next</li></ul>"), ["ul0|first", "li0|second", "ul0|next"]);
    assert_eq!(dump("<ul><li>a<ul><li>b</li></ul>back</li></ul>"), ["ul0|a", "ul1|b", "li0|back"]);
}

#[test]
fn blockquotes_nest() {
    let html = "<p>top</p><blockquote>one<blockquote><p>two</p></blockquote>back</blockquote>out";
    assert_eq!(dump(html), ["p|top", "p|q1|one", "p|q2|two", "p|q1|back", "p|out"]);
    assert_eq!(dump("<blockquote><ul><li>x</li></ul><hr></blockquote>"), ["ul0|q1|x", "hr|q1|"]);
    assert_eq!(dump("a</blockquote>b"), ["p|ab"]);
}

#[test]
fn preformatted_text_keeps_its_shape() {
    assert_eq!(dump("<pre>\n  fn main() {\n\tx  y\n  }\n</pre>after"), ["pre|  fn main() {\n\tx  y\n  }", "p|after"]);
    assert_eq!(dump("<pre>a\r\nb\rc</pre>"), ["pre|a\nb\nc"]);
    assert_eq!(dump("<pre>a<br>b &lt;x&gt; <b>c</b></pre>"), ["pre|a\nb <x> [B:c]"]);
    assert_eq!(dump("<pre>\n\n</pre><pre>   </pre>x"), ["p|x"]);
    // Only a line break right after the tag is dropped.
    assert_eq!(dump("<pre><code>\nx</code></pre>"), ["pre|[C:\nx]"]);
}

#[test]
fn unsafe_or_tiny_images_leave_at_most_their_alt_text() {
    // A picture written into the message that is no picture is a placeholder, as a missing attached one is (#533).
    assert_eq!(dump(r#"see <img src="data:image/png;base64,AAAA" alt="chart"> here"#), ["p|see", "img(data:image/png)|chart", "p|here"]);
    assert_eq!(dump(r#"<img src="javascript:alert(1)">x<img alt="">y<img>"#), ["p|xy"]);
    assert_eq!(dump(r#"a<img src="https://example.org/t.gif" width="1" height="1" alt="t">b"#), ["p|ab"]);
    assert_eq!(dump(r#"a<img src="https://example.org/t.gif" height=0>b"#), ["p|ab"]);
}

#[test]
fn tracking_pixels_and_hidden_pictures_are_dropped() {
    for pixel in [
        r#"<img src="https://t.example/o.gif?u=42" width="1" height="1">"#,
        r#"<img src="https://t.example/o.gif" width=2 height=2 alt="">"#,
        r#"<img src="https://t.example/o.gif" style="width:1px;height:1px">"#,
        r#"<img src="https://t.example/o.gif" style="Display : None; width:1px" alt="t">"#,
        r#"<img src="https://t.example/o.gif" style="visibility:hidden">"#,
        r#"<img src="https://t.example/o.gif" hidden>"#,
        r#"<img src="https://t.example/o.gif" width="0px" height="0">"#,
        r#"<img src="https://t.example/o.gif" height="1" width="600">"#,
        r#"<div style="display:none"><img src="https://t.example/o.gif" width=600 height=400 alt="x"></div>"#,
    ] {
        assert_eq!(dump(&format!("a{pixel}b")).concat().replace("p|", ""), "ab", "{pixel}");
    }
    assert_eq!(dump("<img src=\"cid:x\" style=\"display:block\">"), ["img(cid:x)|"]);
    assert_eq!(dump("<img src=\"cid:x\" width=3 height=3>"), ["img(cid:x 3x3)|"]);
}

#[test]
fn a_zero_max_width_alone_keeps_a_table_cells_confirmation_link() {
    let button = "<a href='https://example.test/confirm' style='display:inline-block;padding:8px 12px;background:#1863dc'>Confirm email</a>";
    for cell in ["td", "th"] {
        let html = |attributes: &str| {
            format!(
                "<p>Verify your address.</p><table role='presentation' style='width:100%'><tr><{cell}{attributes}>{button}</{cell}></tr></table><p>End.</p>"
            )
        };
        let control = html("");
        let expected = parse(&control);
        for limited in
            [html(" style='max-width:0'"), format!("<style>.cell{{max-width:0!important}}</style>{}", html(" class='cell' style='max-width:160px'"))]
        {
            let (visible, hidden) = crate::text_and_hidden(&limited);
            assert!(visible.contains("Confirm email"), "{limited}");
            assert!(!hidden.contains("Confirm email"), "{limited}");
            assert_eq!(parse(&limited), expected, "the cell and link match the control: {limited}");
        }
    }
}

#[test]
fn hidden_content_is_not_shown() {
    for hidden in [
        r#"<div style="display:none">SECRET</div>"#,
        r#"<div style="display:none;max-height:0;overflow:hidden">SECRET <b>SECRET</b><p>SECRET</p></div>"#,
        r#"<span style="display:none !important; visibility:hidden; opacity:0; color:transparent; height:0; width:0">SECRET</span>"#,
        r#"<span style="font-size:0px">SECRET</span>"#,
        r#"<span style="font-size:1px;color:#ffffff;line-height:1px">SECRET</span>"#,
        r#"<font style="font-size:0">SECRET</font>"#,
        r#"<p style="visibility:hidden">SECRET</p>"#,
        r#"<div style="max-height:0px;overflow:hidden">SECRET</div>"#,
        r#"<div style="max-width:0">SECRET</div>"#,
        r#"<div style="height:0;overflow:hidden">SECRET</div>"#,
        r#"<div style="mso-hide:all;display:none">SECRET</div>"#,
        r#"<div style="font-size:0;line-height:0">SECRET<b>SECRET</b><p>SECRET</p></div>"#,
        r#"<div hidden>SECRET</div>"#,
        r#"<table style="display:none"><tr><td>SECRET</td></tr></table>"#,
        r#"<table><tr style="display:none"><td>SECRET</td></tr></table>"#,
        r#"<table><tr><td style="display:none">SECRET</td></tr></table>"#,
        r#"<table><tr><td style="max-width:0;display:none">SECRET</td></tr></table>"#,
        r#"<table><tr><td style="max-width:0;visibility:hidden">SECRET</td></tr></table>"#,
        r#"<table><tr><td style="max-width:0;overflow-x:hidden">SECRET</td></tr></table>"#,
        r#"<table><tr><td style="max-width:0" hidden>SECRET</td></tr></table>"#,
        r#"<table><tr hidden><td style="max-width:0">SECRET</td></tr></table>"#,
        r#"<ul style="display:none"><li>SECRET</li></ul>"#,
        r#"<h1 style="display:none">SECRET</h1>"#,
        r#"<blockquote style="display:none">SECRET</blockquote>"#,
        r#"<a href="https://example.org" style="display:none">SECRET</a>"#,
        r#"<div style="display:none"><div>SECRET<div>SECRET</div></div>SECRET</div>"#,
        r#"<div style="font-size:16px"><span style="font-size:5%">SECRET</span></div>"#,
        r#"<div style="display:none"><img src="cid:x" alt="SECRET"><hr></div>"#,
    ] {
        let html = format!("<p>before</p>{hidden}<p>after</p>");
        let blocks = parse(&html);
        let text = all_text(&blocks);
        assert!(!text.contains("SECRET"), "{hidden}: {text}");
        assert!(text.contains("before") && text.contains("after"), "{hidden}: {text}");
        assert!(!blocks.iter().any(|b| matches!(b.kind, BlockKind::Image { .. } | BlockKind::Rule)), "{hidden}");
    }
    // What is hidden ends where its element ends, and nothing else is lost.
    assert_eq!(dump("a<span style='display:none'>x</span>b <span style='display:none'>y</span> c"), ["p|ab c"]);
    assert_eq!(dump("<table><tr><td style='display:none'>x</td><td>shown</td></tr></table>"), ["p|shown"]);
    // Text is not hidden by its colour: it is shown, and whoever paints it sees to the contrast.
    assert_eq!(dump("<span style='color:#fff;background:#fff'>visible</span>"), ["p|[#ffffff@ffffff:visible]"]);
}

#[test]
fn data_tables() {
    let html = "<table><tr><th>Name</th><th>Qty</th></tr><tr><td>Apples</td><td> 3 </td></tr><tr><td>Pears</td><td>12</td></tr></table>";
    assert_eq!(dump(html), ["data[(th p|[B:Name])(th p|[B:Qty])][(p|Apples)(p|3)][(p|Pears)(p|12)]"]);
    // Word puts a paragraph in every cell, and a border on every cell.
    let word = "<table class=MsoTableGrid border=1 cellspacing=0 cellpadding=0><tbody><tr><td style='border:solid windowtext 1.0pt'><p class=MsoNormal>a</p></td>\
                <td style='border:solid windowtext 1.0pt;border-left:none'><p class=MsoNormal>b</p></td></tr></tbody></table>";
    assert_eq!(dump(word), ["data+border[(+trbl p|a)(+trb p|b)]"]);
    // Without the attribute, each cell has the lines it asks for, and the grid of short texts is still data.
    let lines = "<table><tr><td style='border-bottom:1px solid #ddd'>a</td><td style='border-bottom:1px solid #ddd'>1</td></tr>\
                 <tr><td style='border:none'>b</td><td style='border-left:2px solid'>2</td></tr></table>";
    assert_eq!(dump(lines), ["data[(+b p|a)(+b p|1)][(p|b)(+l p|2)]"]);
    // Unclosed rows and cells.
    assert_eq!(dump("<table><tr><td>a<td>b<tr><td>c<td>d</table>e"), ["data[(p|a)(p|b)][(p|c)(p|d)]", "p|e"]);
    // A grid of short texts is data even when nothing says so; its empty cells keep their place.
    let grid = "<table><tr><td>When:</td><td>Tuesday 3 pm</td></tr><tr><td>Where:</td><td></td></tr><tr><td>Who:</td><td>Ada</td></tr></table>";
    assert_eq!(dump(grid), ["data[(p|When:)(p|Tuesday 3 pm)][(p|Where:)()][(p|Who:)(p|Ada)]"]);
    // Cells, rows and the table carry their backgrounds, widths and spans.
    let shaded = "<table width=400 bgcolor='#eeeeee' border><tr bgcolor=navy><th colspan=2 width='50%'>T</th></tr><tr><td bgcolor='#fff'>a</td><td style='background:#ffc'>b</td></tr></table>";
    assert_eq!(dump(shaded), ["data+border w=400 bg=eeeeee[(th x2 @000080 p|[B:T])][(@ffffff p|a)(@ffffcc p|b)]"]);
    let Some(BlockKind::Table(t)) = parse(shaded).into_iter().next().map(|b| b.kind) else { panic!("no table") };
    assert_eq!((t.columns, t.rows.first().and_then(|r| r.cells.first()).and_then(|c| c.width)), (2, Some(Length::Percent(50))));
    // `<thead>` and `<caption>` say data; the caption is text above the table.
    assert_eq!(dump("<table><caption>Totals</caption><thead><tr><td>a</td></tr></thead></table>"), ["p|Totals", "data[(p|a)]"]);
    // Separator rules over all the columns and a short note under the grid keep the grid data.
    let report = "<table><tr><td><b>Num</b></td><td><b>Name</b></td><td><b>Size</b></td></tr>\
                  <tr><td colspan=3><hr /></td></tr>\
                  <tr><td>1</td><td>one.example</td><td>64 GB</td></tr>\
                  <tr><td colspan=3><hr /></td></tr>\
                  <tr><td colspan=2>Taken: 17 min</td></tr></table>";
    assert_eq!(dump(report), ["data[(p|[B:Num])(p|[B:Name])(p|[B:Size])][(x3 hr|)][(p|1)(p|one.example)(p|64 GB)][(x3 hr|)][(x2 p|Taken: 17 min)]"]);
    // A note over all the columns may say more than a cell of the grid may.
    let note = format!(
        "<table><tr><td>a</td><td>1</td></tr><tr><td>b</td><td>2</td></tr><tr><td colspan=2>{}</td></tr></table>",
        "x".repeat(DATA_CELL_TEXT + 8)
    );
    let (_, t) = only_table(&note);
    assert!(!t.layout, "a note over all the columns is not what lays a table out");
}

#[test]
fn layout_tables() {
    // A table that only wraps something is that something, however deep the wrapping.
    assert_eq!(dump("<table><tr><td>only</td></tr></table>"), ["p|only"]);
    assert_eq!(
        dump("<table width='100%'><tr><td><table><tr><td><table><tr><td><p>deep</p></td></tr></table></td></tr></table></td></tr></table>"),
        ["p|deep"]
    );
    // One column of rows is those rows, each a paragraph.
    let column = "<table role=presentation><tr><td><h2>News</h2></td></tr><tr><td>Body<br>text</td></tr><tr><td>&nbsp;</td></tr><tr><td>Footer</td></tr></table>";
    assert_eq!(dump(column), ["h2|[B:News]", "p|Body\ntext", "p|Footer"]);
    assert_eq!(spaces(column), [0, 1, 1]);
    // Cells that hold more than a little text sit side by side in a layout table.
    let html = "<table><tr><td><p>One</p><p>Two</p></td><td><h3>Three</h3></td></tr></table>";
    assert_eq!(dump(html), ["layout[(p|One ; p|Two)(h3|[B:Three])]"]);
    let html = "<table><tr><td><img src='cid:logo' width=64 height=64 alt=Logo></td><td><b>Ada Lovelace</b><br>Engineer</td></tr></table>";
    assert_eq!(dump(html), ["layout[(img(cid:logo 64x64)|Logo)(p|[B:Ada Lovelace]\nEngineer)]"]);
    // Spacer cells, columns and rows make no room here.
    let spaced = "<table><tr><td width=20>&nbsp;</td><td><p>a</p><p>b</p></td><td width=20></td></tr><tr><td colspan=3 height=10></td></tr></table>";
    assert_eq!(dump(spaced), ["p|a", "p|b"]);
    let columns = "<table><tr><td><ul><li>a</li></ul></td><td>&nbsp;</td><td><ul><li>b</li></ul></td></tr><tr><td><ul><li>c</li></ul></td><td></td><td></td></tr></table>";
    assert_eq!(dump(columns), ["layout[(ul0|a)(ul0|b)][(ul0|c)()]"]);
    // A table with a table inside lays things out.
    let nested = "<table><tr><td><table><tr><th>k</th><th>v</th></tr><tr><td>a</td><td>1</td></tr></table></td><td>side</td></tr></table>";
    assert_eq!(dump(nested), ["layout[(data[(th p|[B:k])(th p|[B:v])][(p|a)(p|1)])(p|side)]"]);
    // A note over all the columns rescues nothing: a cell of the grid that says too much still
    // lays the table out.
    let wrapper = format!(
        "<table><tr><td>{}</td><td>x</td></tr><tr><td>b</td><td>2</td></tr><tr><td colspan=2>note</td></tr></table>",
        "a".repeat(DATA_CELL_TEXT + 8)
    );
    let (_, t) = only_table(&wrapper);
    assert!(t.layout, "a grid cell of more than a little text lays the table out");
    // What a wrapper asks for keeps it: a width, a background, a frame.
    assert_eq!(dump("<table width=600 align=center><tr><td>x</td></tr></table>"), ["layout.c w=600[(p|x)]"]);
    assert_eq!(
        dump("<table><tr><td bgcolor='#0066cc'><a href='https://example.org' style='color:#fff'>Shop now</a></td></tr></table>"),
        ["layout[(@0066cc p|[#ffffff:Shop now→https://example.org])]"]
    );
    assert_eq!(dump("<table style='border:1px solid #ddd'><tr><td>card</td></tr></table>"), ["layout+outline[(p|card)]"]);
    assert_eq!(dump("<table><tr><td style='border:1px solid #ddd'>card</td></tr></table>"), ["layout[(+trbl p|card)]"]);
    // A cell that is only a line is a divider, not a spacer.
    let divider = "<table width='100%'><tr><td>above</td></tr><tr><td style='border-top:1px solid #ddd;font-size:1px' height=1>&nbsp;</td></tr><tr><td>below</td></tr></table>";
    assert_eq!(dump(divider), ["layout w=100%[(p|above)][(+t )][(p|below)]"]);
    // Buttons side by side, one filled and one outlined; the gaps between them make no column.
    let buttons = "<table><tr><td bgcolor='#1a73e8'><a href='https://example.org/y' style='color:#fff'>Yes</a></td><td width=8>&nbsp;</td>\
                   <td style='border:1px solid #ccc'><a href='https://example.org/n'>No</a></td></tr></table>";
    assert_eq!(dump(buttons), ["layout[(@1a73e8 p|[#ffffff:Yes→https://example.org/y])(+trbl p|[:No→https://example.org/n])]"]);
    // A background that is the one all around is no background: wrappers in the page colour fall away.
    let wrapped = "<body bgcolor='#eeeeee'><table width='100%' bgcolor='#eeeeee'><tr><td bgcolor='#EEE'><div style='background:#eeeeee'>x</div></td></tr></table></body>";
    assert_eq!(dump(wrapped), ["layout w=100%[(@eeeeee p|x)]"]);
    assert_eq!(
        dump("<table role=presentation border=1><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>"),
        ["layout+border[(p|a)(p|b)][(p|c)(p|d)]"]
    );
}

#[test]
fn tables_are_capped() {
    // Rows: the last row's cell takes what follows.
    let rows: String = (0..MAX_TABLE_ROWS + 50).map(|i| format!("<tr><td>k{i}</td><td>v{i}</td></tr>")).collect();
    let blocks = parse(&format!("<table border=1>{rows}</table>after"));
    let Some(BlockKind::Table(t)) = blocks.first().map(|b| &b.kind) else { panic!("no table") };
    assert_eq!(t.rows.len(), MAX_TABLE_ROWS);
    let text = all_text(&blocks);
    assert!(text.contains(&format!("v{}", MAX_TABLE_ROWS + 49)) && blocks.last().map(Block::text).as_deref() == Some("after"));
    // Columns: the last cell takes what follows.
    let cells: String = (0..MAX_TABLE_COLUMNS + 50).map(|i| format!("<td>c{i}</td>")).collect();
    let blocks = parse(&format!("<table border=1><tr>{cells}</tr><tr><td>next</td></tr></table>"));
    let Some(BlockKind::Table(t)) = blocks.first().map(|b| &b.kind) else { panic!("no table") };
    assert_eq!((t.rows.len(), t.rows.first().map(|r| r.cells.len()), usize::from(t.columns)), (2, Some(MAX_TABLE_COLUMNS), MAX_TABLE_COLUMNS));
    assert!(all_text(&blocks).contains(&format!("c{}", MAX_TABLE_COLUMNS + 49)));
    // Spans.
    let blocks = parse("<table border=1><tr><td colspan=100000 rowspan=4000000000>a</td><td colspan=0 rowspan=-1>b</td></tr></table>");
    let Some(BlockKind::Table(t)) = blocks.first().map(|b| &b.kind) else { panic!("no table") };
    let spans: Vec<(u16, u16)> = t.rows.iter().flat_map(|r| &r.cells).map(|c| (c.colspan, c.rowspan)).collect();
    assert_eq!(spans, [(MAX_TABLE_COLUMNS as u16, MAX_ROW_SPAN), (1, 1)]);
    assert_eq!(usize::from(t.columns), MAX_TABLE_COLUMNS);
    let blocks = parse("<table border=1><tr><td colspan=99999999999999999999 rowspan=x>a</td></tr></table>");
    let Some(BlockKind::Table(t)) = blocks.first().map(|b| &b.kind) else { panic!("no table") };
    assert_eq!(t.rows.first().and_then(|r| r.cells.first()).map(|c| (c.colspan, c.rowspan)), Some((1, 1)));
}

#[test]
fn a_million_cells() {
    let html = format!("<table border=1>{}</table>", "<tr><td>x</td><td>y</td></tr>".repeat(40_000));
    let blocks = parse(&html);
    assert!(count_cells(&blocks) <= MAX_CELLS, "{}", count_cells(&blocks));
    let html = "<table><tr><td bgcolor=red>".repeat(60_000);
    let blocks = parse(&html);
    assert!(count_cells(&blocks) <= MAX_CELLS && table_depth(&blocks) <= MAX_TABLE_DEPTH);
    let html = format!("<table border=1><tr>{}", "<td>".repeat(300_000));
    assert!(count_cells(&parse(&html)) <= MAX_TABLE_COLUMNS);
    let html = "<table border=1><tr><td>a</td></tr></table>".repeat(50_000);
    assert!(count_cells(&parse(&html)) <= MAX_CELLS);
}

#[test]
fn nesting_of_tables_and_boxes_is_capped() {
    let open = "<table border=1><tr><td>x";
    let html = format!("{}{}", open.repeat(200), "</td></tr></table>".repeat(200));
    let blocks = parse(&html);
    assert_eq!(table_depth(&blocks), MAX_TABLE_DEPTH);
    // Nothing is lost: what is too deep to be a grid is still text.
    assert_eq!(all_text(&blocks).matches('x').count(), 200);
    let html = format!("{}x{}", "<div style='background:#eee'><div style='background:#ddd'>".repeat(5_000), "</div>".repeat(10_000));
    let blocks = parse(&html);
    assert_eq!(table_depth(&blocks), MAX_TABLE_DEPTH);
    assert_eq!(all_text(&blocks).trim(), "x");
    // The same background over and over is one box.
    let html = format!("{}x{}", "<div style='background:#eee'>".repeat(5_000), "</div>".repeat(5_000));
    assert_eq!(table_depth(&parse(&html)), 1);
    let mixed = "<table bgcolor=red><tr><td><div style='background:blue'><blockquote><ul><li>".repeat(3_000);
    assert!(table_depth(&parse(&mixed)) <= MAX_TABLE_DEPTH);
}

#[test]
fn scripts_styles_head_and_comments_are_dropped() {
    let html = "<html><head><title>T</title><style>p{color:red}</style><meta charset=utf-8></head>\
                <body><!-- hidden --><script>alert('x')</script><p>Shown</p><template><p>never</p></template></body></html>";
    // (The style sheet is read: see `sheet/tests.rs`.)
    let mut shown = para("Shown");
    shown.spans[0].color = Some(Rgb(255, 0, 0));
    assert_eq!(parse(html), [shown]);
    assert_eq!(dump("<p onclick=\"alert(1)\">x</p><iframe src=x>inner</iframe><object>fallback</object>"), ["p|x", "p|fallback"]);
    // A style sheet is read, and what it hides is not shown.
    assert_eq!(dump("<style>.x{display:none;color:red;font-size:40px}</style><p class=x>gone</p><p>kept</p>"), ["p|kept"]);
}

#[test]
fn line_breaks_inside_addresses_are_removed_before_the_check() {
    assert_eq!(dump("<a href=\"https://example.org/a\n\t b\">x</a>"), ["p|[:x→https://example.org/a b]"]);
    assert_eq!(dump("<a href=\"\n  https://example.org/&#10;path  \r\n\">x</a>"), ["p|[:x→https://example.org/path]"]);
    assert_eq!(dump("<a href=\"java&#10;script:alert(1)\">x</a><a href=\"&#9;javascript:alert(1)\">y</a>"), ["p|xy"]);
    assert_eq!(dump("<a href=\"https://example.org/\u{0}\">x</a><a href=\"https://example.org/&#27;\">y</a>"), ["p|xy"]);
    assert_eq!(dump("<img src=\"cid:a\nb\">"), ["img(cid:ab)|"]);
}

#[test]
fn control_characters_are_removed() {
    assert_eq!(parse("a\u{0}b\u{7}c&#1;d\u{9b}e"), [para("abcde")]);
}

#[test]
fn broken_markup() {
    assert_eq!(parse("a < b > c <"), [para("a < b > c <")]);
    assert_eq!(dump("<p>x</p><"), ["p|x", "p|<"]);
    assert_eq!(parse("<p>ok</p><b unterminated"), [para("ok")]);
    assert_eq!(parse("<a href=\"https://example.org>x</a> and the rest"), []);
    assert_eq!(
        parse("<a href=https://example.org/unquoted>x</a>"),
        [Block::new(BlockKind::Paragraph, vec![Span::linked("x", "https://example.org/unquoted")])]
    );
    assert_eq!(parse("</p></div></table></ul></li></h1></pre></blockquote>x"), [para("x")]);
}

#[test]
fn a_gmail_style_reply() {
    let html = r#"<div dir="ltr">Thanks, see you then.<br></div><br><div class="gmail_quote"><div dir="ltr" class="gmail_attr">On Mon, Ada &lt;<a href="mailto:ada@example.org">ada@example.org</a>&gt; wrote:<br></div><blockquote class="gmail_quote" style="margin:0 0 0 .8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex"><div dir="ltr">Lunch on Friday?<div><br></div><div>Ada</div></div></blockquote></div>"#;
    assert_eq!(
        dump(html),
        ["p|Thanks, see you then.", "p|On Mon, Ada <[:ada@example.org→mailto:ada@example.org]> wrote:", "p|q1|Lunch on Friday?", "p|q1|Ada"]
    );
    assert_eq!(spaces(html), [0, 1, 0, 1]);
}

#[test]
fn a_word_style_message() {
    let html = "<html xmlns:o=\"urn:schemas-microsoft-com:office:office\"><head><style><!-- p.MsoNormal {margin:0} --></style></head><body lang=EN-US>\
                <div class=WordSection1><p class=MsoNormal>Hello Bob,<o:p></o:p></p><p class=MsoNormal><o:p>&nbsp;</o:p></p>\
                <p class=MsoNormal><b>Total:</b> <span style='color:#1F497D'>42</span><o:p></o:p></p></div></body></html>";
    assert_eq!(dump(html), ["p|Hello Bob,", "p|[B:Total:] [#1f497d:42]"]);
    assert_eq!(spaces(html), [0, 1]);
}

#[test]
fn deep_nesting_is_capped_and_quick() {
    let deep = format!("{}x{}", "<blockquote>".repeat(50_000), "</blockquote>".repeat(50_000));
    let blocks = parse(&deep);
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks.first().map(|b| b.quote), Some(MAX_DEPTH as u8));
    for tag in [
        "div",
        "ul",
        "ul><li",
        "table><tr><td",
        "b",
        "pre",
        "h1",
        "a href=x",
        "span",
        "span style='color:red'",
        "div style='background:red'",
        "p style='border-left:1px solid'",
        "font size=7",
        "center",
        "td",
        "tr",
        "table",
        "div hidden",
    ] {
        let html = format!("{}x", format!("<{tag}>").repeat(40_000));
        let blocks = parse(&html);
        assert!(blocks.len() <= 2, "{tag}");
        assert!(table_depth(&blocks) <= MAX_TABLE_DEPTH, "{tag}");
    }
    let closes = "</td></tr></table></li></ul></div></span></b></p>".repeat(40_000);
    assert_eq!(parse(&format!("a{closes}b")).len(), 2);
    // Misnested formatting, over and over.
    let soup = "<b><i><span style='color:red'><a href='https://example.org'>x</b></i></span></a>".repeat(20_000);
    assert_eq!(parse(&soup).len(), 1);
}

#[test]
fn huge_input_is_truncated() {
    let html = format!("<p>start</p>{}<p>end</p>", "é ".repeat(MAX_INPUT / 3 + 10));
    let blocks = parse(&html);
    assert_eq!(blocks.first(), Some(&para("start")));
    assert!(!blocks.iter().any(|b| b.text() == "end"));
    let many = "<hr>".repeat(MAX_BLOCKS + 500);
    assert_eq!(parse(&many).len(), MAX_BLOCKS);
    // Blocks inside cells count too, and the table that holds them is not lost at the cap.
    let cells = "<tr><td><p>a</p><p>b</p><p>c</p></td><td>d</td></tr>".repeat(MAX_BLOCKS);
    let blocks = parse(&format!("<table border=1>{cells}</table>"));
    assert_eq!(blocks.len(), 1);
    assert!(all_text(&blocks).lines().count() <= MAX_BLOCKS);
}

#[test]
fn absurd_attributes_are_tamed() {
    let long = "9".repeat(100_000);
    let html = format!(
        "<table border=1 width={long} cellpadding={long}><tr><td width='{long}%' colspan={long} bgcolor='#{long}'><font size={long} color='{long}'>a</font>\
         <span style='font-size:{long}px;color:rgb({long},{long},{long})'>b</span><img src='cid:x' width={long} height=-5 alt='{long}'></td></tr></table>"
    );
    let blocks = parse(&html);
    assert_eq!(table_depth(&blocks), 1);
    let Some(BlockKind::Table(t)) = blocks.first().map(|b| &b.kind) else { panic!("no table") };
    assert_eq!(t.width, None);
    for cell in t.rows.iter().flat_map(|r| &r.cells) {
        assert!(usize::from(cell.colspan) <= MAX_TABLE_COLUMNS);
        for span in cell.blocks.iter().flat_map(|b| &b.spans) {
            assert!(span.size.is_none_or(|s| (MIN_FONT_PX..=MAX_FONT_PX).contains(&s)), "{span:?}");
        }
    }
}

/// How `span` looks, for telling two apart whatever their text (and whatever font they ask for).
fn look(span: &Span) -> Span {
    Span { text: String::new(), font: None, ..span.clone() }
}

/// What holds of every block, whatever the input.
pub(crate) fn check_block(block: &Block, context: &str) {
    assert!(block.space <= MAX_SPACE, "{context}: {block:?}");
    assert!(block.gap <= MAX_BOX_PX, "{context}: {block:?}");
    assert!(block.line.width <= MAX_LINE_PX, "{context}: {block:?}");
    match block.line_height {
        Some(LineHeight::Scale(n)) => assert!((MIN_LINE_HEIGHT..=MAX_LINE_HEIGHT).contains(&n), "{context}: {block:?}"),
        Some(LineHeight::Px(n)) => assert!(n >= 1, "{context}: {block:?}"),
        None => {}
    }
    // Only a picture or text stands in the line of the block before.
    assert!(!(block.beside && (matches!(&block.kind, BlockKind::Table(t) if !t.inline) || block.kind == BlockKind::Rule)), "{context}: {block:?}");
    match &block.kind {
        BlockKind::Rule => assert!(block.spans.is_empty(), "{context}"),
        BlockKind::Image { src, link, data, .. } => {
            // A picture written into the message keeps `data:` and its type, never its content.
            let written = src.starts_with("data:") && src.len() <= 20;
            assert!(is_safe_url(src) || written, "{context}");
            assert!(data.is_none() || written, "{context}");
            assert!(link.as_deref().is_none_or(is_safe_url), "{context}");
        }
        BlockKind::Table(table) => {
            assert!(block.spans.is_empty() && !table.rows.is_empty(), "{context}: {block:?}");
            assert!(table.rows.len() <= MAX_TABLE_ROWS && usize::from(table.columns) <= MAX_TABLE_COLUMNS, "{context}");
            assert!(table.radius <= MAX_RADIUS_PX && table.lines.iter().all(|l| l.width <= MAX_LINE_PX), "{context}: {block:?}");
            for row in &table.rows {
                assert!(!row.cells.is_empty() && row.cells.len() <= MAX_TABLE_COLUMNS, "{context}: {block:?}");
                for cell in &row.cells {
                    assert!((1..=MAX_TABLE_COLUMNS as u16).contains(&cell.colspan) && (1..=MAX_ROW_SPAN).contains(&cell.rowspan), "{context}");
                    assert_eq!(cell.blocks.first().map_or(0, |b| b.space), 0, "{context}: {block:?}");
                    assert!(!cell.blocks.first().is_some_and(|b| b.beside), "{context}: {block:?}");
                    assert!(cell.radius <= MAX_RADIUS_PX && cell.lines.iter().all(|l| l.width <= MAX_LINE_PX), "{context}: {block:?}");
                    let pad = cell.padding.unwrap_or_default();
                    assert!([pad.top, pad.right, pad.bottom, pad.left].iter().all(|p| *p <= MAX_BOX_PX), "{context}: {block:?}");
                    for inner in &cell.blocks {
                        check_block(inner, context);
                    }
                }
            }
        }
        _ => assert!(!block.text().trim().is_empty(), "{context}: {block:?}"),
    }
    for (i, span) in block.spans.iter().enumerate() {
        assert!(!span.text.is_empty(), "{context}: {block:?}");
        assert!(span.link.as_deref().is_none_or(is_safe_url), "{context}");
        assert!(span.size.is_none_or(|s| (MIN_FONT_PX..=MAX_FONT_PX).contains(&s)), "{context}: {span:?}");
        if let Some(next) = block.spans.get(i + 1) {
            assert!(look(span) != look(next), "{context}: unmerged spans in {block:?}");
        }
    }
}

proptest::proptest! {
    #[test]
    fn any_string_parses(s in proptest::prelude::any::<String>()) {
        let blocks = parse(&s);
        proptest::prop_assert!(!blocks.first().is_some_and(|b| b.beside));
        for block in blocks {
            check_block(&block, &s);
        }
    }

    #[test]
    fn tag_soup_parses_into_sane_blocks(s in "(<(/)?(p|b|i|a|br|hr|ul|ol|li|td|th|tr|table|pre|h2|blockquote|img|div|span|font|center|body|x)( (href|src|alt|style|width|bgcolor|align|colspan|hidden|class)=(\"[a-z:/ ;#0-9%-]{0,12}\"|[a-z:0-9]{0,6}))?>|[a-z &;<>\n]{0,6}){0,40}") {
        let blocks = parse(&s);
        proptest::prop_assert!(table_depth(&blocks) <= MAX_TABLE_DEPTH);
        proptest::prop_assert_eq!(blocks.first().map_or(0, |b| b.space), 0);
        for block in &blocks {
            check_block(block, &s);
        }
        // Plain text comes out of whatever came in.
        let _ = crate::blocks_to_text(&blocks);
    }
}

#[test]
fn hostile_style_widths_are_clamped_or_ignored() {
    fn walk(blocks: &[Block], widths: &mut Vec<Length>) {
        for b in blocks {
            if let BlockKind::Table(t) = &b.kind {
                widths.extend(t.width);
                for c in t.rows.iter().flat_map(|r| &r.cells) {
                    widths.extend(c.width);
                    walk(&c.blocks, widths);
                }
            }
        }
    }
    let huge = "9".repeat(300);
    for width in ["99999999999px", "1e9px", "-50px", "-1%", "0", "0px", "NaN", "inf", "12furlongs", "px", "calc(100% - 4px)", "600", &huge] {
        for html in [
            format!("<table style='width:{width};max-width:{width};margin:{width} auto'><tr><td style='width:{width}'>x</td></tr></table>"),
            format!("<div style='max-width:{width};margin:{width}'>x</div>"),
        ] {
            let mut widths = Vec::new();
            walk(&parse(&html), &mut widths);
            for w in widths {
                match w {
                    Length::Px(px) => assert!(px >= 1, "{width}"),
                    Length::Percent(p) => assert!((1..=100).contains(&p), "{width}"),
                }
            }
        }
    }
    assert_eq!(
        dump("<table style='width:99999999999px'><tr><td><p>One</p><p>Two</p></td><td><h3>Three</h3></td></tr></table>"),
        ["layout w=65535[(p|One ; p|Two)(h3|[B:Three])]"]
    );
    assert_eq!(
        dump("<table style='width:-50px'><tr><td><p>One</p><p>Two</p></td><td><h3>Three</h3></td></tr></table>"),
        ["layout[(p|One ; p|Two)(h3|[B:Three])]"]
    );
    assert_eq!(
        dump("<table style='width:250%'><tr><td><p>One</p><p>Two</p></td><td><h3>Three</h3></td></tr></table>"),
        ["layout w=100%[(p|One ; p|Two)(h3|[B:Three])]"]
    );
    let long = format!("<table style='width:{};width:300px'><tr><td><p>One</p><p>Two</p></td><td><h3>Three</h3></td></tr></table>", "a".repeat(5000));
    assert_eq!(dump(&long), ["layout[(p|One ; p|Two)(h3|[B:Three])]"]);
}

// ---- #71: padding, margins, lines, rounded corners and line height ----

fn only_table(html: &str) -> (Block, Table) {
    let blocks = parse(html);
    let Some(block) = blocks.into_iter().find(|b| matches!(b.kind, BlockKind::Table(_))) else { panic!("no table in {html}") };
    let BlockKind::Table(table) = block.kind.clone() else { panic!("not a table") };
    (block, table)
}

#[test]
fn hostile_box_styles_change_nothing() {
    let plain = parse("<div style='background:#eef3fb'>a</div>");
    let hostile = parse(
        "<div style='background:#eef3fb;padding:calc(1px);margin:var(--m);border-radius:url(x);line-height:expression(1);border:1px solid var(--c)'>a</div>",
    );
    assert_eq!(plain, hostile);
    // Huge values are held to the range, nothing grows without bound.
    let (block, table) =
        only_table("<div style='background:#eef3fb;padding:99999px;margin:0 99999px;border:99px solid red;border-radius:9999px'>a</div>");
    let cell = &table.rows[0].cells[0];
    assert_eq!(cell.padding, Some(Insets { top: 64, right: 64, bottom: 64, left: 64 }));
    assert_eq!((table.radius, table.lines[0].width, block.inset), (24, 4, [64, 64]));
}

// ---- #596: where a cell sits in its row, and the gaps between cells ----

#[test]
fn a_span_that_lost_its_link_to_the_allowance_is_not_a_bare_link() {
    // One long address under a link cut into thousands of spans: the spans past what the document
    // may repeat lose the link, and with it the word that the link has no line.
    let html = format!("<a href='https://example.org/{}' style='text-decoration:none'>{}</a>", "a".repeat(1000), "<b>x</b>y".repeat(2000));
    let blocks = parse(&html);
    let spans: Vec<&Span> = blocks.iter().flat_map(|b| b.spans.iter()).collect();
    assert!(spans.first().is_some_and(|s| s.link.is_some() && s.bare));
    assert!(spans.iter().any(|s| s.link.is_none()));
    assert!(spans.iter().all(|s| s.link.is_some() || !s.bare));
}

/// Inputs a review found where the composer's own way of ending rows changed what is shown:
/// sizes inherited from a row closed early, CSS table parts read against the table instead of
/// the cell, rows padded up to the cap before a hidden one, a hidden link's address and a hidden
/// list marker that come along with visible words, and the same word hidden in one table and
/// shown in another the other way round. `SECRET` is only ever where the pane hides it: nothing
/// of it may reach what the composer gets, its links and markers included.
#[test]
fn the_composers_table_read_holds_nothing_the_pane_hides_where_its_rows_end_otherwise() {
    fn own(link: &str) -> Option<String> {
        Some(link.to_string())
    }
    let mut inputs = vec![
        "<table><tr style=\"font-size:10px\"><td></tbody><span style=\"font-size:20%\">SECRET</span></td></tr></table>".to_string(),
        "<table><tr><td></tbody><div hidden style=\"display:table-row\"><div style=\"display:table-row\">SECRET</div></div></table>".to_string(),
        format!("<table>{}<tr hidden><td>SECRET</td></tr></table>", "<tr><td rowspan=\"200\">x</td></tr></tbody>".repeat(5)),
        "<table><tr><td><div hidden></tbody><a href=\"https://example.org/SECRET\"></td>visible</a></tr></table>".to_string(),
        "<table><tr><td><div hidden></tbody><p style=\"mso-list:l0 level1 lfo1\"><span style=\"mso-list:Ignore\">SECRET.</span></td>visible</p></tr></table>".to_string(),
        "<table><tr><td><div hidden></tbody><a href=\"https://example.org/SECRET\">alpha</a></div></td></tr></table><table style=\"font-size:0\"><tr style=\"font-size:16px\"><td></tbody><a href=\"https://example.org/visible\">alpha</a></td></tr></table>".to_string(),
    ];
    inputs.push("<table><tr><td><div hidden></tbody><table background=\"cid:SECRET\" bgcolor=\"#5EC8E7\"><tr><td></td></tr></table></div></td></tr></table><p>visible</p>".to_string());
    inputs.extend(inputs.clone().iter().map(|html| html.replace("<table", "<table data-mailcraft-grid=\"1\"")));
    for html in &inputs {
        for (read, name) in [(parse_text_with_tables(html, None), "a paste"), (parse_text_with_tables(html, Some(own)), "a draft")] {
            assert!(!format!("{read:?}").contains("SECRET"), "{name} of {html} holds what the pane hides: {read:?}");
            // (#5EC8E7, a colour only ever hidden here.)
            assert!(!format!("{read:?}").contains("94, 200, 231"), "{name} of {html} holds a hidden colour: {read:?}");
        }
    }
    // A spreadsheet's table, with nothing hidden in it, keeps its grid.
    let sheet = "<table><tbody><tr><td>a</td><td></td></tr><tr><td></td><td>b</td></tr></tbody></table>";
    let kept = parse_text_with_tables(sheet, None);
    assert!(
        matches!(&kept.first().map(|b| &b.kind), Some(BlockKind::Table(t)) if t.compose_grid && t.rows.len() == 2 && t.rows.iter().all(|r| r.cells.len() == 2)),
        "{kept:?}"
    );
}

/// Whether `word` is written anywhere in `blocks`: their text, link addresses, list markers,
/// picture addresses, in the form `{:?}` gives them.
fn holds(blocks: &[Block], word: &str) -> bool {
    format!("{blocks:?}").contains(word)
}

proptest::proptest! {
    /// Nothing of `secretword` that the reading pane's read leaves out reaches the composer's
    /// table reads (as text or in a link's address), whatever the tables, row groups, sizes, CSS
    /// table parts, borders, alignment, backgrounds and hidden elements around it: checked in all
    /// that the read gives.
    #[test]
    fn what_the_reading_pane_leaves_out_never_reaches_the_composers_table_read(
        s in "(<(/)?(table|tr|td|th|tbody|thead|tfoot|caption|colgroup|col|template|div|span|b|p|a|ul|li|font)( (hidden|style=\"display:none\"|style=\"font-size:0\"|style=\"font-size:10px\"|style=\"font-size:20%\"|style=\"font-size:16px\"|style=\"display:table-row\"|style=\"display:table-cell\"|style=\"mso-list:l0 level1 lfo1\"|style=\"mso-list:Ignore\"|style=\"text-align:right;margin-left:40px\"|style=\"border:1px solid #123456\"|href=\"https://example.org/secretword\"|bgcolor=\"#123456\"|rowspan=\"0\"|rowspan=\"3\"|rowspan=\"200\"|colspan=\"9\"|data-mailcraft-grid=\"1\"))*>|(alpha|secretword|markword\\.) ){0,64}"
    ) {
        fn own(link: &str) -> Option<String> {
            Some(link.to_string())
        }
        for (read, pane, name) in [
            (parse_text_with_tables(&s, None), parse_text(&s), "a paste"),
            (parse_text_with_tables(&s, Some(own)), parse_text_own(&s, own), "a draft"),
        ] {
            if !holds(&pane, "secretword") {
                proptest::prop_assert!(!holds(&read, "secretword"), "{} holds what the pane leaves out: {:?}", name, read);
            }
        }
    }
}

#[test]
fn a_block_span_end_keeps_text_in_a_zero_size_css_row_hidden() {
    let html = "<span style='display:block;width:100%'><div><div style='display:table-row;font-size:0'></span>hidden sample</div></div>";
    assert!(!crate::to_text(html).contains("hidden sample"));
}
