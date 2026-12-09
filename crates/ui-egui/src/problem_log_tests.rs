// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Which Send/Receive problem texts reach the log (`problem_log`).

use mailcraft_i18n::{Arg, Text};

use crate::problem_log::{MAX_CHARS, MAX_LOGGED, MAX_SEEN, ProblemLog, masked};

fn s(t: &str) -> Vec<String> {
    vec![t.to_string()]
}

fn many(n: usize, from: usize) -> Vec<String> {
    (from..from + n)
        .map(|i| format!("problem number {}", "x".repeat(i % 7) + &"-".repeat(i) + &format!("{}", (b'a' + (i % 26) as u8) as char)))
        .collect()
}

#[test]
fn a_text_is_logged_once_and_again_when_it_changes() {
    let mut log = ProblemLog::default();
    let a = vec!["folder gone".to_string(), "server busy".to_string()];
    assert_eq!(log.fresh(1, "mail", &a), (a.clone(), 0));
    assert_eq!(log.fresh(1, "mail", &a), (vec![], 0));
    assert_eq!(log.fresh(1, "mail", &s("server said 5xx")), (s("server said 5xx"), 0));
    // The first two are still known: alternating texts say nothing more.
    assert_eq!(log.fresh(1, "mail", &a), (vec![], 0));
    // Another account is its own.
    assert_eq!(log.fresh(2, "mail", &a).0.len(), 2);
}

#[test]
fn one_job_does_not_clobber_another_and_only_its_own_clean_finish_forgets() {
    let mut log = ProblemLog::default();
    log.fresh(1, "mail", &s("mail trouble"));
    log.fresh(1, "calendar", &s("calendar trouble"));
    // A clean calendar run says nothing of mail.
    log.forget(1, "calendar");
    assert!(log.fresh(1, "mail", &s("mail trouble")).0.is_empty());
    assert_eq!(log.fresh(1, "calendar", &s("calendar trouble")).0.len(), 1);
}

#[test]
fn what_is_remembered_is_bounded_and_the_oldest_goes_first() {
    let mut log = ProblemLog::default();
    for run in 0..(MAX_SEEN / MAX_LOGGED + 2) {
        log.fresh(1, "mail", &many(MAX_LOGGED, run * MAX_LOGGED));
        log.end_run(1, "mail");
    }
    // The first text has been let go of, the last has not.
    assert_eq!(log.fresh(1, "mail", &many(1, 0)).0.len(), 1);
    log.end_run(1, "mail");
    assert!(log.fresh(1, "mail", &many(1, (MAX_SEEN / MAX_LOGGED + 1) * MAX_LOGGED)).0.is_empty());
}

#[test]
fn a_text_is_cut_at_a_character_boundary_on_one_line_without_long_base64() {
    let mut log = ProblemLog::default();
    let long = format!("é\n{} AHVzZXJAZXhhbXBsZS5vcmcAaHVudGVyMg== ok", "ü".repeat(MAX_CHARS * 2));
    let (logged, _) = log.fresh(1, "mail", &[long]);
    assert_eq!(logged[0].chars().count(), MAX_CHARS);
    assert!(!logged[0].contains('\n'));
    let (logged, _) = log.fresh(1, "mail", &s("AUTH PLAIN AHVzZXJAZXhhbXBsZS5vcmcAaHVudGVyMg== sent"));
    assert_eq!(logged[0], "AUTH PLAIN sent");
}

#[test]
fn every_value_of_a_text_is_put_aside_but_a_number() {
    let text = Text {
        template: "Couldn't send \"{subject}\" ({n}): {why}",
        args: vec![
            ("subject", Arg::Plain("Re: \"Offer\" for Bob Smith".into())),
            ("n", Arg::Plain("3".into())),
            ("why", Arg::Said(Box::new(Text { template: "refused {who}", args: vec![("who", Arg::Plain("ada@example.org".into()))] }))),
        ],
    };
    assert_eq!(masked(&text), "Couldn't send \"…\" (…): refused …");
}
