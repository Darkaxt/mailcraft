// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Insert › Date & Time and Review › Word Count in the message being written (#507), and
//! Review › Spelling & Grammar with the built-in dictionary (#1797).

use mailcraft_i18n::Lang;
use mailcraft_time::{Date, DateTime};
use serde_json::Value;

use super::writing_tools::{DATE_TIME_FORMATS, date_time_choices, date_time_text};
use crate::{Session, sample};

/// Wednesday, October 14, 2026, 4:05 PM, on a clock at UTC.
fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 5, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

#[test]
fn every_format_says_now_on_the_owners_clock() {
    let s = session();
    let said: Vec<(&str, String)> = date_time_choices(&s, s.now());
    let want = [
        ("long", "Wednesday, October 14, 2026"),
        ("longDate", "October 14, 2026"),
        ("medium", "Oct 14, 2026"),
        ("numeric", "10/14/2026"),
        ("iso", "2026-10-14"),
        ("numericTime", "10/14/2026 4:05 PM"),
        ("time", "4:05 PM"),
        ("monthYear", "October 2026"),
    ];
    assert_eq!(said, want.iter().map(|(f, t)| (*f, t.to_string())).collect::<Vec<_>>());
    assert_eq!(said.len(), DATE_TIME_FORMATS.len());
    assert_eq!(date_time_text(&s, "nonsense", s.now()), None);
}

#[test]
fn the_date_is_in_the_interface_language_and_its_clock() {
    let mut s = session();
    s.interface_language = Lang::French;
    s.prefs.twelve_hour = false;
    assert_eq!(date_time_text(&s, "longDate", s.now()).unwrap(), "14 octobre 2026");
    assert_eq!(date_time_text(&s, "numeric", s.now()).unwrap(), "14/10/2026");
    assert_eq!(date_time_text(&s, "time", s.now()).unwrap(), "16:05");
    // ISO is the same in every language.
    assert_eq!(date_time_text(&s, "iso", s.now()).unwrap(), "2026-10-14");
}

fn issue<'a>(r: &'a Value, word: &str) -> &'a Value {
    r["issues"].as_array().unwrap().iter().find(|issue| issue["word"] == word).unwrap_or_else(|| panic!("no {word} in {r}"))
}
