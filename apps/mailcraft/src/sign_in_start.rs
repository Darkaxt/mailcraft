// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Start in the tray when the owner signs in to Windows (fork): File › Options › General › Start
//! in the tray when I sign in. A per-user `Run` value starts this program with what this run was
//! started with that matters (the mailbox, the control port, agents-only) and `--hidden`, so the
//! window stays out of sight and nothing comes in front at sign-in (when there is no tray
//! icon after half a minute it is on the taskbar, minimized: `tray::Tray::pump`, #128, #129). Written again at each start
//! while the option is on, so it always names this copy; removed when it is turned off (only a
//! value that names this copy: another copy's is left alone).

use std::ffi::OsString;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

/// The name of the value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
pub const VALUE: &str = "MailCraft";

/// What a start at sign-in carries on from this run; unset for a run that never registers one
/// (headless, the sample, settings not kept).
static ARGS: OnceLock<Vec<OsString>> = OnceLock::new();

/// What was last made of the value: 0 nothing yet, 1 off, 2 on.
static APPLIED: AtomicU8 = AtomicU8::new(0);

/// This run may register a start at sign-in, carrying `args` (only `--mailbox <absolute path>`,
/// `--control <port>` and `--control-agents-only`).
pub fn keep_args(args: Vec<OsString>) {
    let _ = ARGS.set(args);
}

/// The command line the value holds: the program and each argument in quotes, then `--hidden`.
/// `None` when something in it can't be quoted (a quote in a path).
pub fn command_line(program: &Path, args: &[OsString]) -> Option<String> {
    let quoted = |s: &std::ffi::OsStr| -> Option<String> {
        let s = s.to_str()?;
        (!s.contains('"')).then(|| format!("\"{s}\""))
    };
    let mut line = quoted(program.as_os_str())?;
    for arg in args {
        line.push(' ');
        line.push_str(&quoted(arg)?);
    }
    line.push_str(" --hidden");
    Some(line)
}

/// Whether the command line `held` starts this `program`.
pub fn names(held: &str, program: &Path) -> bool {
    program
        .to_str()
        .is_some_and(|p| held.trim_start().strip_prefix('"').and_then(|rest| rest.strip_prefix(p)).is_some_and(|rest| rest.starts_with('"')))
}

/// Make the value say `on` (the option, with Close to system tray): once at the start and then at
/// each change. A value that can't be written is said in the log and not tried again until the
/// option changes.
pub fn follow(on: bool) {
    let Some(args) = ARGS.get() else { return };
    let want = if on { 2 } else { 1 };
    if APPLIED.swap(want, Ordering::Relaxed) == want {
        return;
    }
    let Ok(program) = std::env::current_exe() else { return };
    if let Err(e) = apply(on, &program, args) {
        log::warn!("the start at sign-in couldn't be {}: {e}", if on { "set" } else { "removed" });
    }
}

fn apply(on: bool, program: &Path, args: &[OsString]) -> std::io::Result<()> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
    let (key, _) =
        RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Run", KEY_READ | KEY_SET_VALUE)?;
    let held: Option<String> = key.get_value(VALUE).ok();
    if on {
        let line = command_line(program, args).ok_or_else(|| std::io::Error::other("the program's path can't be quoted"))?;
        if held.as_deref() != Some(line.as_str()) {
            key.set_value(VALUE, &line)?;
        }
    } else if held.is_some_and(|held| names(&held, program)) {
        key.delete_value(VALUE)?;
    }
    Ok(())
}
