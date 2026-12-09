// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

fn ids(src: &str) -> Vec<String> {
    scan(src).into_iter().map(|s| s.id).collect()
}

#[test]
fn finds_t_on_any_receiver() {
    assert_eq!(ids(r#"Text(core.t("Loading…")); val x = t("Inbox")"#), vec!["Loading…", "Inbox"]);
}

#[test]
fn finds_both_forms_of_tn() {
    let s = scan(r#"core.tn(n, "{n} message", "{n} messages")"#);
    assert_eq!(s, vec![Said { id: "{n} message".into(), plural: Some("{n} messages".into()) }]);
}

#[test]
fn comments_and_strings_hide_calls() {
    let src = "// t(\"no\")\n/* t(\"nor\") */ val s = \"t(\\\"in a string\\\")\"; t(\"yes\")";
    assert_eq!(ids(src), vec!["yes"]);
}

#[test]
fn junk_never_panics() {
    for src in ["t(", "t(\"", "tn(", "tn(1,", "\"", "/*", "t(\"\\", "t(\"\\u12", "tn(1, \"a\")", "t()", "\\"] {
        let _ = scan(src);
    }
}

#[test]
fn a_raw_string_is_skipped_whole() {
    let src = "val q = \"\"\"select t(\"x\") from \"y\"\"\"\"; val a = t(\"Real\")";
    assert_eq!(ids(src), vec!["Real"]);
}

#[test]
fn triple_quoted_strings_are_read() {
    assert_eq!(ids("t(\"\"\"Inbox\"\"\")"), vec!["Inbox"]);
    assert_eq!(ids("t(\"\"\"say \"hi\" \\n\"\"\")"), vec!["say \"hi\" \\n"]);
    assert!(ids("t(\"\"\"Hello $name\"\"\")").is_empty());
    assert_eq!(ids("val s = \"\"\"t(\"no\")\"\"\"; t(\"yes\")"), vec!["yes"]);
    assert_eq!(ids("t(\"\")"), vec![""]);
}
