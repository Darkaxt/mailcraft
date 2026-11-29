// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The fork's changelog in the update window (0.12.51): of a newer release's notes, the entries
//! of the versions newer than the one running. The fork's notes keep every version's entry, each
//! starting with a line `**MailCraft X.Y.Z …**`; the newest comes first. The text is the
//! server's and is only ever shown as plain text.

use mailcraft_model::update::Version;

/// The version a line opens an entry for: `**MailCraft 0.12.50** — …` or
/// `**MailCraft 0.12.14 in short** — …`.
fn entry_version(line: &str) -> Option<Version> {
    let rest = line.trim_start().strip_prefix("**MailCraft ")?;
    let end = rest.find(|c: char| c == ' ' || c == '*').unwrap_or(rest.len());
    Version::parse(rest.get(..end)?)
}

/// The lines of the entries newer than `running`, `**` markers taken out, blank lines at the
/// ends dropped. Empty when the notes have no entry newer than it.
pub(crate) fn newer_than(notes: &str, running: &Version) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut taking = false;
    for line in notes.lines() {
        if let Some(version) = entry_version(line) {
            if !version.is_newer_than(running) {
                break;
            }
            taking = true;
        }
        if taking {
            lines.push(line.replace("**", "").trim_end().to_string());
        }
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines
}

#[cfg(test)]
#[path = "update_changelog_tests.rs"]
mod tests;
