// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The kinds of file that are launchable or ask first (A4-V1, A7-2, A7-3).

use crate::opening::{Chooser, Verdict, is_launchable, verdict, verdict_for};

#[test]
fn more_launchers_are_never_opened() {
    for ext in [
        "wll",
        "ppkg",
        "provxml",
        "job",
        "ops",
        "mof",
        "inx",
        "dqy",
        "oqy",
        "rqy",
        "ica",
        "mobileconfig",
        "mobileprovision",
        "rdg",
        "term",
        "wflow",
        "flatpakrepo",
        "cdxml",
        "swf",
    ] {
        assert_eq!(verdict(&format!("x.{ext}")), Verdict::Blocked, "{ext}");
        assert_eq!(verdict(&format!("X.{}", ext.to_uppercase())), Verdict::Blocked, "{ext}");
        assert!(is_launchable(ext));
    }
}

#[test]
fn legacy_office_binaries_ask_first() {
    for ext in ["doc", "dot", "xls", "xlt", "xlw", "ppt", "pot", "pps", "ppa", "pub", "wbk", "vsd", "vss", "vst", "vdx"] {
        assert_eq!(verdict_for(&format!("invoice.{ext}"), Chooser::Name), Verdict::Macros, "{ext}");
    }
    assert_eq!(verdict("a.docx"), Verdict::Open);
}
