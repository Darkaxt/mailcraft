// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! `cargo xtask version-code`: the Android version code of the commit checked out, the one place it
//! is worked out (`.github/workflows/android.yml`).
//!
//! Google Play takes each version code once and wants every upload's higher than the last, and
//! Android installs only a higher one over what is there. (The fork: it is `1000000` plus the
//! number of commits up to this one, which rises with every commit on main and has nothing packed
//! into two digits, as our own number in `0.20.0.1` has no end. Upstream packs the version instead;
//! the highest code that gave here was 190399.) A shallow checkout, which doesn't have every commit,
//! is refused, never counted.

use std::path::Path;
use std::process::Command;

/// Google Play's ceiling: a version code is at most this.
pub const PLAY_MAX: u32 = 2_100_000_000;

/// Above every code made from a version before.
const BASE: u32 = 1_000_000;

/// The Android version code of the commit checked out in `root`.
pub fn code(root: &Path) -> Result<u32, String> {
    if git(root, &["rev-parse", "--is-shallow-repository"])? != "false" {
        return Err("no Android version code: this checkout doesn't have every commit (fetch-depth: 0, or git fetch --unshallow)".into());
    }
    let count = git(root, &["rev-list", "--count", "HEAD"])?;
    let count: u32 = count.parse().map_err(|_| format!("git rev-list --count HEAD: `{count}`"))?;
    BASE.checked_add(count).filter(|c| *c <= PLAY_MAX).ok_or_else(|| "over Google Play's ceiling".into())
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let what = args.join(" ");
    let out = Command::new("git").current_dir(root).args(args).output().map_err(|e| format!("git {what}: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {what}: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn run(root: &Path, args: &[&str]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: cargo xtask version-code".into());
    }
    println!("{}", code(root)?);
    Ok(())
}

#[cfg(test)]
#[path = "version_code_tests.rs"]
mod version_code_tests;
