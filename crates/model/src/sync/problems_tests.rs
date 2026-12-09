// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A run's problems, told as texts for the window and as English for everybody else (#872).
use mailcraft_i18n::{Arg, Text, said};

use super::SyncResult;

fn refused() -> Text {
    said!("Couldn't check for new mail: {why}", why = Arg::said(said!("sign-in failed: {reason}", reason = Arg::said(Text::verbatim("no")))))
}

#[test]
fn a_problem_is_told_in_english_and_kept_as_its_text() {
    let mut result = SyncResult::default();
    result.problem(refused());
    result.errors.push("a line told in English only".into());
    assert_eq!(result.errors, ["Couldn't check for new mail: sign-in failed: no", "a line told in English only"]);
    let problems = result.problems();
    assert_eq!(problems.len(), 2);
    assert_eq!(problems[0], refused());
    assert!(problems[1].is_verbatim() && problems[1].to_string() == "a line told in English only");
    assert_eq!(result.summary(), "Couldn't check for new mail: sign-in failed: no");
}
