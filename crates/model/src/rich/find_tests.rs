// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use proptest::prelude::*;

use super::*;

fn bold() -> Style {
    Style { bold: true, ..Style::default() }
}

fn doc() -> RichText {
    RichText::from_paragraphs(vec![
        Paragraph::new(vec![Run::plain("The cat sat "), Run::new("on the Cat", bold())], ListKind::None),
        Paragraph::new(vec![Run::plain("cat"), Run::picture(1, Style::default()), Run::plain("catalogue")], ListKind::Bullet),
    ])
}

#[test]
fn finds_every_place_in_order_with_or_without_letter_case() {
    let t = doc();
    // "The cat sat on the Cat\ncat\u{fffc}catalogue"
    assert_eq!(t.find("cat", false, 0, t.len()), [(4, 7), (19, 22), (23, 26), (27, 30)]);
    assert_eq!(t.find("cat", true, 0, t.len()), [(4, 7), (23, 26), (27, 30)]);
    assert_eq!(t.find("Cat", true, 0, t.len()), [(19, 22)]);
    // Within the range only, wholly.
    assert_eq!(t.find("cat", false, 5, 26), [(19, 22), (23, 26)]);
    assert_eq!(t.find("cat", false, 0, 6), []);
    // Across runs of different looks.
    assert_eq!(t.find("sat on", false, 0, t.len()), [(8, 14)]);
}

#[test]
fn replace_all_is_one_undo_step_and_the_selection_follows() {
    let mut b = RichBody::new(doc());
    b.select(27, 30).unwrap();
    let places = b.text().find("cat", false, 0, b.text().len());
    b.replace_places(&places, "horse").unwrap();
    assert_eq!(b.plain(), "The horse sat on the horse\nhorse\u{fffc}horsealogue");
    assert_eq!(b.selection(), Selection { anchor: 33, head: 38 });
    assert!(b.undo());
    assert_eq!(b.text(), &doc());
    assert!(!b.can_undo());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn finding_and_replacing_anything_keeps_the_document_whole(
        lines in proptest::collection::vec("[aAbB \\t\u{130}é]{0,12}", 1..5),
        needle in "[aAbB\u{130}é\n]{0,3}",
        with in "\\PC{0,4}",
        case in any::<bool>(),
        from in 0usize..40,
        to in 0usize..60,
    ) {
        let mut t = RichText::from_plain(&lines.join("\n"));
        let places = t.find(&needle, case, from, to);
        for w in places.windows(2) {
            prop_assert!(w[0].1 <= w[1].0);
        }
        for (a, b) in &places {
            prop_assert!(*a >= from && *b <= to && b > a);
        }
        let before = t.len();
        if t.replace_places(&places, &with).is_ok() {
            prop_assert!(t.len() <= before + places.len() * 4);
            prop_assert_eq!(t.len(), t.text().chars().count());
            prop_assert!(t.paragraphs().iter().all(|p| p.runs.iter().all(|r| !r.text.is_empty())));
        }
    }
}
