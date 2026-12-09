// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Czech: its name in the picker, its locale, plural rule, and date conventions.
use crate::Lang;
use crate::plural::Rule;

#[test]
fn czech_has_three_plural_forms() {
    let cs = Rule::from_header("nplurals=3; plural=(n==1) ? 0 : (n>=2 && n<=4) ? 1 : 2;");
    assert_eq!(cs, Rule::Czech);
    assert_eq!(Rule::from_header("nplurals=3; plural=(n==1 ? 0 : (n>=2 && n<=4) ? 1 : 2);"), Rule::Czech);
    let forms: Vec<usize> = [1, 0, 2, 3, 4, 5, 12, 21, 22, 24, 25, 100, 101, 1000].iter().map(|n| cs.index(*n)).collect();
    assert_eq!(forms, [0, 2, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2]);
    assert_eq!(cs.forms(), 3);
    assert_eq!(Lang::Czech.tn(1, "{n} message", "{n} messages"), "{n} zpráva");
    assert_eq!(Lang::Czech.tn(3, "{n} message", "{n} messages"), "{n} zprávy");
    assert_eq!(Lang::Czech.tn(5, "{n} message", "{n} messages"), "{n} zpráv");
}
