// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Slovenian: its name in the picker, its locale, plural rule, and date conventions.
use crate::Lang;
use crate::plural::Rule;

#[test]
fn slovenian_has_four_plural_forms() {
    let sl = Rule::from_header("nplurals=4; plural=(n%100==1 ? 0 : n%100==2 ? 1 : n%100==3 || n%100==4 ? 2 : 3);");
    assert_eq!(sl, Rule::Slovenian);
    let forms: Vec<usize> = [0, 1, 2, 3, 4, 5, 11, 12, 21, 22, 100, 101, 102, 103, 104, 111, 112].iter().map(|n| sl.index(*n)).collect();
    assert_eq!(forms, [3, 0, 1, 2, 2, 3, 3, 3, 3, 3, 3, 0, 1, 2, 2, 3, 3]);
    assert_eq!(sl.forms(), 4);
    assert_eq!(Lang::Slovenian.tn(1, "{n} message", "{n} messages"), "{n} sporočilo");
    assert_eq!(Lang::Slovenian.tn(2, "{n} message", "{n} messages"), "{n} sporočili");
    assert_eq!(Lang::Slovenian.tn(3, "{n} message", "{n} messages"), "{n} sporočila");
    assert_eq!(Lang::Slovenian.tn(5, "{n} message", "{n} messages"), "{n} sporočil");
    assert_eq!(Lang::Slovenian.tn(101, "{n} message", "{n} messages"), "{n} sporočilo");
}
