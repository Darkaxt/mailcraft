// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The system's language from the environment's variables, and from locale names.

use super::*;
use std::collections::HashMap;

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    move |name| map.get(name).cloned()
}

#[test]
fn the_c_locales_and_junk_name_no_language() {
    for junk in [
        "",
        "C",
        "c",
        "POSIX",
        "C.UTF-8",
        ".UTF-8",
        "@euro",
        "1",
        "x",
        "english",
        "nl NL",
        "nl_NL;rm",
        "../..",
        "nl_\u{e9}",
        "a-b-c-d-e-f-g-h-i-j-k-l-m-n-o-p-q-r-s-t-u-v-w-x-y-z",
        "nl--NL",
    ] {
        assert_eq!(tag(junk), None, "{junk:?}");
    }
}

#[test]
fn lc_all_beats_lc_messages_beats_lang() {
    let all = env(&[("LC_ALL", "fr_FR.UTF-8"), ("LC_MESSAGES", "de_DE"), ("LANG", "nl_NL")]);
    assert_eq!(from_environment(all).as_deref(), Some("fr-FR"));
    let messages = env(&[("LC_MESSAGES", "de_DE"), ("LANG", "nl_NL")]);
    assert_eq!(from_environment(messages).as_deref(), Some("de-DE"));
    assert_eq!(from_environment(env(&[("LANG", "nl_NL.UTF-8@euro")])).as_deref(), Some("nl-NL"));
}
