// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Paragraphs aligned left, centred or right (#580): how they are stored, how editing keeps
//! them, and that a list item is always left.

use super::Align::{Left, Right};
use super::tests::check;
use super::*;

fn aligns(t: &RichText) -> Vec<Align> {
    t.paragraphs().iter().map(|p| p.align).collect()
}

#[test]
fn an_unaligned_document_is_stored_byte_for_byte_as_before() {
    let t = RichText::from_paragraphs(vec![
        Paragraph::new(vec![Run::new("Agenda", Style { bold: true, ..Style::default() })], ListKind::None),
        Paragraph::new(vec![Run::plain("first")], ListKind::Bullet).at_level(1),
    ]);
    assert_eq!(
        serde_json::to_string(&t).unwrap(),
        r#"{"paragraphs":[{"runs":[{"text":"Agenda","bold":true}]},{"runs":[{"text":"first"}],"list":"bullet","level":1}]}"#
    );
}

#[test]
fn a_stored_paragraph_with_an_unknown_align_reads_as_left_and_the_rest_of_the_document_is_kept() {
    // What a later version might write: a value this one doesn't know, or not a value at all.
    let json = r#"{"paragraphs":[
        {"runs":[{"text":"Avery","bold":true}],"align":"justify"},
        {"runs":[{"text":"Lumen"}],"align":7},
        {"runs":[{"text":"Studio"}],"align":"right"}
    ]}"#;
    let t: RichText = serde_json::from_str(json).unwrap();
    assert_eq!(t.text(), "Avery\nLumen\nStudio");
    assert_eq!(aligns(&t), [Left, Left, Right]);
    assert!(t.paragraphs()[0].runs[0].style.bold);
    check(&t);
}

#[test]
fn aligning_the_selection_is_one_undo_step_and_clear_formatting_makes_it_left() {
    let mut b = RichBody::from_plain("Avery\nLumen\nStudio");
    b.select(2, 8).unwrap();
    b.set_align(Right).unwrap();
    assert_eq!(aligns(b.text()), [Right, Right, Left]);
    assert!(b.text().has_formatting());
    // Lumen's break is the last thing a selection to 12 takes, so Studio is not in it.
    assert!(b.text().all_aligned(0, 12, Right).unwrap() && !b.text().all_aligned(0, 13, Right).unwrap());
    assert_eq!(b.text().align_at(9), Right);
    // Aligned the same way again, nothing changes, so there is no step to undo for it.
    b.set_align(Right).unwrap();
    assert!(b.undo());
    assert_eq!(aligns(b.text()), [Left, Left, Left]);
    assert!(!b.can_undo());
    assert!(b.redo());
    b.select(0, 18).unwrap();
    b.clear_formatting().unwrap();
    assert_eq!(aligns(b.text()), [Left, Left, Left]);
    assert!(!b.text().has_formatting());
    assert!(b.undo());
    assert_eq!(b.text().align_at(0), Right);
}
