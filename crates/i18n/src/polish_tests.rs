// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Polish: its name in the picker, its locale, plural rule, and date conventions.
use crate::plural::Rule;

#[test]
fn polish_has_three_plural_forms() {
    let pl = Rule::from_header("nplurals=3; plural=(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);");
    assert_eq!(pl, Rule::Polish);
    let forms: Vec<usize> = [1, 0, 2, 4, 5, 12, 14, 21, 22, 24, 25, 100, 101, 112, 122, 1000].iter().map(|n| pl.index(*n)).collect();
    assert_eq!(forms, [0, 2, 1, 1, 2, 2, 2, 2, 1, 1, 2, 2, 2, 2, 1, 2]);
    assert_eq!(pl.forms(), 3);
}
