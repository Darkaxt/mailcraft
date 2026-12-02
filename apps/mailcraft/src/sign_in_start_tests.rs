// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The start at sign-in's command line (fork): this program, what it carries on, and `--hidden`.

use std::ffi::OsString;
use std::path::Path;

use crate::sign_in_start::{command_line, names};

const PROGRAM: &str = r"C:\Program Files\MailCraft\mailcraft.exe";

#[test]
fn the_line_quotes_each_part_and_starts_hidden() {
    let args: Vec<OsString> =
        ["--mailbox", r"D:\Mail\my mailbox.mailcraft", "--control", "47123", "--control-agents-only"].map(OsString::from).into();
    assert_eq!(
        command_line(Path::new(PROGRAM), &args).as_deref(),
        Some(
            r#""C:\Program Files\MailCraft\mailcraft.exe" "--mailbox" "D:\Mail\my mailbox.mailcraft" "--control" "47123" "--control-agents-only" --hidden"#
        )
    );
    assert_eq!(command_line(Path::new(PROGRAM), &[]).as_deref(), Some(r#""C:\Program Files\MailCraft\mailcraft.exe" --hidden"#));
}

#[test]
fn a_quote_in_a_part_writes_nothing() {
    assert_eq!(command_line(Path::new(PROGRAM), &[OsString::from("a\"b")]), None);
}

#[test]
fn only_a_line_starting_this_program_is_ours_to_remove() {
    let program = Path::new(PROGRAM);
    let ours = command_line(program, &[]).unwrap();
    assert!(names(&ours, program));
    assert!(!names(r#""D:\Portable\MailCraft\mailcraft.exe" --hidden"#, program));
    assert!(!names(r#""C:\Program Files\MailCraft\mailcraft.exe.old" --hidden"#, program));
    assert!(!names(r"C:\Program Files\MailCraft\mailcraft.exe --hidden", program));
}
