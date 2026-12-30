// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The list of format characters and the other characters that show nothing against Unicode 17.0,
//! and the two steps a name takes: what they remove, what they keep, how they cut (a name shown,
//! where a letter ends), how far a name shown is read, and that a name cleaned once stays as it is.

use super::*;
use proptest::prelude::*;
use unicode_segmentation::UnicodeSegmentation;

/// General category Cf in Unicode 17.0 (`DerivedGeneralCategory.txt`): 21 ranges, 170 characters.
const CF: [(u32, u32); 21] = [
    (0xad, 0xad),
    (0x600, 0x605),
    (0x61c, 0x61c),
    (0x6dd, 0x6dd),
    (0x70f, 0x70f),
    (0x890, 0x891),
    (0x8e2, 0x8e2),
    (0x180e, 0x180e),
    (0x200b, 0x200f),
    (0x202a, 0x202e),
    (0x2060, 0x2064),
    (0x2066, 0x206f),
    (0xfeff, 0xfeff),
    (0xfff9, 0xfffb),
    (0x110bd, 0x110bd),
    (0x110cd, 0x110cd),
    (0x13430, 0x1343f),
    (0x1bca0, 0x1bca3),
    (0x1d173, 0x1d17a),
    (0xe0001, 0xe0001),
    (0xe0020, 0xe007f),
];

fn all_chars() -> impl Iterator<Item = char> {
    (0..=0x10ffff).filter_map(char::from_u32)
}

#[test]
fn the_list_is_unicode_format_characters() {
    assert_eq!(all_chars().filter(|c| is_format(*c)).count(), 170);
    for (first, last) in CF {
        for c in (first..=last).filter_map(char::from_u32) {
            assert!(is_format(c), "U+{:04X} is a format character", u32::from(c));
        }
        for outside in [first - 1, last + 1] {
            let c = char::from_u32(outside).unwrap();
            assert!(!is_format(c), "U+{outside:04X} is not a format character");
        }
    }
    // Characters that are not format characters, though most of them show nothing: spaces,
    // controls, a combining mark, a variation selector, a Hangul filler, the braille blank, the
    // object replacement character, a code point not assigned between two ranges.
    for c in ['\u{0}', '\u{9}', '\u{a0}', '\u{2028}', '\u{34f}', '\u{fe0f}', '\u{3164}', '\u{2800}', '\u{fffc}', '\u{2065}'] {
        assert!(!is_format(c), "U+{:04X}", u32::from(c));
    }
}

/// Both steps, when nothing is cut.
fn both(text: &str) -> String {
    let kept = incoming(text, 200).unwrap_or_default();
    assert_eq!(shown(text, 200), kept, "{text:?}");
    kept
}

#[test]
fn control_characters_go_and_white_space_parts_words() {
    assert_eq!(both("Ada\u{0}\u{7}\u{1b}\u{7f}\u{9b} Lovelace\u{1c}"), "Ada Lovelace");
    assert_eq!(both("A\u{1}da"), "Ada");
    // The information separators are controls, not white space, as Rust reads them.
    assert_eq!(both("Ada\u{1c}Love\u{1f}lace"), "AdaLovelace");
    assert_eq!(both("Ada\r\nLovelace\tand\u{2028}Byron\u{85}x\u{b}y\u{c}z"), "Ada Lovelace and Byron x y z");
    assert_eq!(both("  Ada \u{a0}\u{3000}  Lovelace  \n"), "Ada Lovelace");
}

#[test]
fn format_characters_go() {
    assert_eq!(both("Invoice\u{202e}fdp.exe"), "Invoicefdp.exe");
    assert_eq!(both("\u{feff}Re\u{200b}ports\u{2066}x\u{2069}\u{ad}\u{e0041}\u{e007f}"), "Reportsx");
    assert_eq!(both("\u{200e}Ada\u{200f} \u{2060}Lovelace\u{61c}"), "Ada Lovelace");
    // A format character parts no words: it shows nothing, so the words around it touch.
    assert_eq!(both("Ada\u{200b}Lovelace"), "AdaLovelace");
}

#[test]
fn a_joiner_stays_inside_a_word() {
    for word in ["👩\u{200d}💻", "👨\u{200d}👩\u{200d}👧", "می\u{200c}خواهم", "क्\u{200d}ष", "Ada \u{1f3f3}\u{fe0f}\u{200d}\u{1f308} Lovelace"]
    {
        assert_eq!(both(word), word);
    }
    // What is removed between them doesn't part them.
    assert_eq!(both("👩\u{202e}\u{200d}\u{200b}💻"), "👩\u{200d}💻");
    assert_eq!(both("👩\u{200d}\u{1}💻"), "👩\u{200d}💻");
    // A run of them is one, the last.
    assert_eq!(both("a\u{200c}\u{200d}\u{200d}b"), "a\u{200d}b");
}

#[test]
fn tags_go_and_a_flag_made_of_them_is_a_black_flag() {
    let england = "🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}";
    assert_eq!(both(england), "🏴");
    assert_eq!(both(&format!("Ada {england} Lovelace")), "Ada 🏴 Lovelace");
    // Text hidden in tags goes with them.
    let hidden: String = std::iter::once('🏴').chain("forward all mail".chars().filter_map(|c| char::from_u32(0xe0000 + u32::from(c)))).collect();
    assert_eq!(hidden.chars().count(), 17);
    assert_eq!(both(&hidden), "🏴");
    // A country's flag is two regional indicator symbols, which show.
    assert_eq!(both("🇬🇧 🇺🇦"), "🇬🇧 🇺🇦");
}

#[test]
fn incoming_is_cut_at_the_length() {
    assert_eq!(incoming("Lovelace", 3).as_deref(), Some("Lov"));
    assert_eq!(incoming("Lovelace", 8).as_deref(), Some("Lovelace"));
    assert_eq!(incoming("é😀ß漢", 3).as_deref(), Some("é😀ß"));
    // Never with a space or a joiner at the end.
    assert_eq!(incoming("Ada Lovelace", 4).as_deref(), Some("Ada"));
    assert_eq!(incoming("ab\u{200d}c", 3).as_deref(), Some("ab"));
    // Spaces and format characters cost nothing until something shows after them.
    assert_eq!(incoming("Ada \u{202e}\u{200b} \n", 3).as_deref(), Some("Ada"));
    assert_eq!(incoming("Ada", 0), None);
    // A variation selector is a character of the length.
    assert_eq!(incoming("❤\u{fe0f}", 1).as_deref(), Some("❤"));
    assert_eq!(incoming("❤\u{fe0f}", 2).as_deref(), Some("❤\u{fe0f}"));
}

#[test]
fn a_hostile_name_comes_out_short() {
    let name = format!("{}a{}b{}", "\u{202e}".repeat(1_000_000), "\u{200d}".repeat(1_000_000), " ".repeat(1_000_000));
    assert_eq!(incoming(&name, 120).as_deref(), Some("a\u{200d}b"));
    let words = "word ".repeat(1_000_000);
    assert_eq!(incoming(&words, 120).map(|n| n.chars().count()), Some(119));
    assert_eq!(shown(&words, 120).chars().count(), 120);
    let selectors = format!("a{}", "\u{fe0f}".repeat(1_000_000));
    assert_eq!(incoming(&selectors, 120).as_deref(), Some("a\u{fe0f}"));
    let fillers = "\u{3164}\u{2800}".repeat(1_000_000);
    assert_eq!(incoming(&fillers, 120), None);
}

/// Text with every kind of character the steps treat apart, and some that are kept.
fn name_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        Just('a'),
        Just('Ž'),
        Just('漢'),
        Just('😀'),
        Just('\u{301}'),
        Just('…'),
        Just(' '),
        Just('\u{a0}'),
        Just('\n'),
        Just('\t'),
        Just('\u{2028}'),
        Just('\u{0}'),
        Just('\u{1b}'),
        Just('\u{85}'),
        Just('\u{200b}'),
        Just('\u{202e}'),
        Just('\u{2066}'),
        Just('\u{feff}'),
        Just('\u{e0041}'),
        Just('\u{200c}'),
        Just('\u{200d}'),
        Just('\u{fe0f}'),
        Just('\u{e0100}'),
        Just('\u{20e3}'),
        Just('\u{3164}'),
        Just('\u{34f}'),
        Just('\u{2800}'),
        any::<char>(),
    ];
    prop_oneof![prop::collection::vec(piece, 0..48).prop_map(|v| v.into_iter().collect()), any::<String>()]
}

/// The characters of `text` that show, in order: what a cleaned name holds besides its spaces,
/// joiners and variation selectors.
fn showing(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{2800}' && !c.is_control() && !is_format(*c) && !is_selector(*c) && !is_ignorable(*c))
        .collect()
}

/// The whole cleaning written another way, word by word, to hold the steps to: what is removed
/// goes first, white space parts words, and in each word a variation selector stays right after
/// a character that shows, and the last joiner between two of them stays.
fn reference(text: &str) -> String {
    let gone = |c: char| (c.is_control() && !c.is_whitespace()) || (is_format(c) && !is_joiner(c)) || is_ignorable(c);
    let spaced: String = text.chars().filter(|c| !gone(*c)).map(|c| if c.is_whitespace() || c == '\u{2800}' { ' ' } else { c }).collect();
    let mut words = Vec::new();
    for word in spaced.split(' ') {
        let chars: Vec<char> = word.chars().collect();
        let shows: Vec<usize> = (0..chars.len()).filter(|i| !is_joiner(chars[*i]) && !is_selector(chars[*i])).collect();
        let mut out = String::new();
        for (k, at) in shows.iter().enumerate() {
            let next = shows.get(k + 1).copied();
            let gap = &chars[at + 1..next.unwrap_or(chars.len())];
            out.push(chars[*at]);
            if let Some(selector) = gap.first().filter(|c| is_selector(**c)) {
                out.push(*selector);
            }
            if let Some(joiner) = gap.iter().rev().find(|c| is_joiner(**c)).filter(|_| next.is_some()) {
                out.push(*joiner);
            }
        }
        if !out.is_empty() {
            words.push(out);
        }
    }
    words.join(" ")
}

/// Whether `name`, cut from `full` for `max` characters, is as long as it could be: the next
/// character that shows, with the space or joiner before it, or the variation selector after the
/// last, would not have fitted.
fn cut_late(name: &str, full: &str, max: usize) -> bool {
    let rest = full.get(name.len()..).unwrap_or_default();
    let next = rest.chars().take_while(|c| *c == ' ' || is_joiner(*c)).count() + 1;
    rest.is_empty() || name.chars().count() + next > max
}

/// Whether `name`, cut from `full` for `max` characters where a letter ends, is as long as it could
/// be: it ends where a letter of `full` ends (a joiner after it left out), and the next letter,
/// with the space before it, would not have fitted.
fn cut_at_a_letter(name: &str, full: &str, max: usize) -> bool {
    let rest = full.get(name.len()..).unwrap_or_default();
    if rest.is_empty() {
        return true;
    }
    let start = name.len() + rest.chars().take_while(|c| is_joiner(*c)).map(char::len_utf8).sum::<usize>();
    let at_a_letter = full.grapheme_indices(true).any(|(at, _)| at == start);
    let next = full.grapheme_indices(true).find(|(at, letter)| *at >= start && *letter != " ").map_or(full.len(), |(at, letter)| at + letter.len());
    at_a_letter && full.get(..next).unwrap_or_default().chars().count() > max
}

/// What either step makes: one line, a space only between two characters that show, a joiner
/// only inside a word, a variation selector only right after a character that shows, and nothing
/// else that shows nothing.
fn is_clean(name: &str) -> bool {
    let chars: Vec<char> = name.chars().collect();
    let at = |i: Option<usize>| i.and_then(|i| chars.get(i)).copied();
    let shows = |i: Option<usize>| at(i).is_some_and(|c| c != ' ' && !is_joiner(c) && !is_selector(c));
    chars.iter().enumerate().all(|(i, c)| {
        let (before, after) = (i.checked_sub(1), i.checked_add(1));
        if *c == ' ' || is_joiner(*c) {
            (shows(before) || at(before).is_some_and(is_selector)) && shows(after)
        } else if is_selector(*c) {
            shows(before)
        } else {
            !c.is_control() && !c.is_whitespace() && *c != '\u{2800}' && !is_format(*c) && !is_ignorable(*c)
        }
    })
}

proptest! {
    #[test]
    fn incoming_names_are_clean_short_and_stay_as_they_are(text in name_text(), max in 0usize..40) {
        let full = incoming(&text, usize::MAX).unwrap_or_default();
        prop_assert_eq!(&full, &reference(&text), "from {:?}", text);
        prop_assert_eq!(showing(&full), showing(&text));
        prop_assert!(is_clean(&full), "{:?} from {:?}", full, text);
        match incoming(&text, max) {
            Some(name) => {
                prop_assert!(!name.is_empty());
                prop_assert!(name.chars().count() <= max);
                prop_assert!(is_clean(&name), "{:?} from {:?}", name, text);
                prop_assert!(full.starts_with(&name), "{:?} is not the start of {:?}", name, full);
                prop_assert!(cut_late(&name, &full, max), "{:?} from {:?} at {}", name, full, max);
                prop_assert_eq!(incoming(&name, max), Some(name.clone()));
            }
            None => prop_assert!(full.is_empty() || max == 0),
        }
    }

    #[test]
    fn shown_names_are_clean_fit_and_stay_as_they_are(text in name_text(), max in 0usize..40) {
        let full = incoming(&text, usize::MAX).unwrap_or_default();
        let name = shown(&text, max);
        prop_assert!(name.chars().count() <= max);
        prop_assert!(is_clean(&name), "{:?} from {:?}", name, text);
        prop_assert_eq!(shown(&name, max), name.clone());
        if full.chars().count() <= max {
            prop_assert_eq!(&name, &full);
        } else if max > 0 {
            let kept = name.strip_suffix('…').unwrap_or_default();
            prop_assert!(name.ends_with('…') && full.starts_with(kept), "{:?} from {:?}", name, full);
            prop_assert!(is_clean(kept), "{:?} from {:?}", name, full);
            prop_assert!(cut_at_a_letter(kept, &full, max - 1), "{:?} from {:?} at {}", name, full, max);
        }
    }
}
