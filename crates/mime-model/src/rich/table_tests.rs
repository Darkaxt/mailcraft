// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::{from_html_for_compose, from_html_with_pictures, to_html};
use mailcraft_model::rich::{MAX_PASTED_CELLS, MAX_PASTED_COLUMNS, MAX_PASTED_ROWS};

#[test]
fn spreadsheet_paste_keeps_cells_and_styles_when_a_draft_reopens() {
    let html = r##"<table><tr><th colspan="2" style="background-color:#f0d080">Parts</th><th>Price</th></tr>
<tr><td><b>Washer</b></td><td></td><td style="text-align:right">12,30</td></tr></table>"##;
    let pasted = from_html_for_compose(html);
    let saved = to_html(&pasted);
    assert!(saved.contains("colspan=\"2\"") && saved.contains("background-color:#f0d080"), "{saved}");
    assert!(saved.contains("<b>Washer</b>") && saved.contains("></td>") && saved.contains("align=\"right\""), "{saved}");
    assert_eq!(pasted.to_plain(), "Parts\tPrice\nWasher\t\t12,30");
    let reopened = from_html_with_pictures(&saved, &mut |_| None);
    assert_eq!(to_html(&reopened), saved);
    assert_eq!(serde_json::from_str::<mailcraft_model::rich::RichText>(&serde_json::to_string(&pasted).unwrap()).unwrap(), pasted);
}

fn range(rows: usize, cols: usize) -> String {
    let row = format!("<tr>{}</tr>", "<td>cell</td>".repeat(cols));
    format!("<table>{}</table>", row.repeat(rows))
}

#[test]
fn oversized_ranges_fall_back_to_text() {
    for html in [
        range(MAX_PASTED_ROWS + 1, 2),
        range(2, MAX_PASTED_COLUMNS + 1),
        range(MAX_PASTED_CELLS / MAX_PASTED_COLUMNS + 1, MAX_PASTED_COLUMNS),
        range(mailcraft_html::MAX_TABLE_ROWS * 2, mailcraft_html::MAX_TABLE_COLUMNS + 1),
    ] {
        let result = from_html_for_compose(&html);
        assert!(result.to_plain().contains("cell"));
        assert!(!to_html(&result).contains("<table"));
    }
}

#[test]
fn deeply_nested_tables_and_giant_spans_remain_bounded() {
    let html = format!(
        "{}<b>leaf</b><script>danger()</script>{}<table><tr><td rowspan=\"9999999\" colspan=\"9999999\">tail</td></tr></table>",
        "<table><tr><td>".repeat(mailcraft_html::MAX_TABLE_DEPTH * 30),
        "</td></tr></table>".repeat(mailcraft_html::MAX_TABLE_DEPTH * 30),
    );
    let result = from_html_for_compose(&html);
    let saved = to_html(&result);
    assert!(result.to_plain().contains("leaf"));
    assert!(result.to_plain().contains("tail"));
    assert!(!saved.contains("danger()"));
    assert!(!saved.contains("9999999"));
    assert!(saved.matches("<table").count() <= 2);
}

#[test]
fn a_hidden_link_on_white_space_in_a_pasted_table_is_not_sent() {
    let html = r#"<table><td></tbody><a href="https://example.org/SECRET"><table style="display:none" role="presentation"><table></table></table></tr>&nbsp;<a href="https://example.org/ok">visible</a>"#;
    let saved = to_html(&from_html_for_compose(html));
    assert!(!saved.contains("example.org/SECRET"), "{saved}");
    assert!(saved.contains("visible"), "{saved}");
}

/// Cells whose text the reading pane hides give the table sent no shape of theirs: no spans, no
/// header cell, no empty rows.
#[test]
fn hidden_cells_give_the_table_sent_no_shape() {
    let html = r#"<table><tr><td>Hi</td></tr><tr><th style="font-size:0" colspan="7" rowspan="3" align="right">SECRET</th></tr><tr><td style="visibility:hidden" colspan="5">S2</td></tr></table>"#;
    let draft = html.replace("<table", r#"<table data-mailcraft-grid="1""#);
    for saved in [to_html(&from_html_for_compose(html)), to_html(&from_html_with_pictures(&draft, &mut |_| None))] {
        for word in ["SECRET", "S2", "colspan=\"7\"", "colspan=\"5\"", "rowspan=\"3\"", "<th", "<tr></tr>"] {
            assert!(!saved.contains(word), "{word}: {saved}");
        }
        assert!(saved.contains("Hi"), "{saved}");
    }
}

/// A size, a font or a list number the reading pane doesn't give a word isn't sent with it.
#[test]
fn a_look_the_pane_doesnt_give_a_word_is_not_sent() {
    for (html, word) in [
        (
            r##"<table><td><td colspan="2">A<td> </span><tbody><button>B</button><p style="font-size:61px"></td></td><font color="#2662ca" face="F"> C <sup>D</sup>"##,
            "font-size:24pt",
        ),
        (r#"<table>A<font face="X"> <td><img alt="P" src="https://e.example/p.png" width="20" height="20"><font face="Y"><tfoot>B"#, "font-family:x"),
    ] {
        let saved = to_html(&from_html_for_compose(html));
        assert!(!saved.contains(word), "{word}: {saved}");
    }
    // (The pane bullets the word: it is no item of the numbered list.)
    let saved = to_html(&from_html_for_compose("<ol start=123><li>safe</li></ol><table><ol start=123><tr><td></tbody><li>word"));
    assert!(saved.contains("<ul style=\"margin-top:0;margin-bottom:0\"><li>word"), "{saved}");
}
