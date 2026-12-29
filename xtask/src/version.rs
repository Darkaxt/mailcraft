// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! `cargo xtask version [set X.Y.Z[.N | -pre]]`: the workspace version, the single source of truth.
//!
//! The version lives in `[workspace.package] version` in the root `Cargo.toml`; every crate
//! inherits it with `version.workspace = true`, and the packaging scripts read it from here.
//!
//! (The fork: our versions are upstream's with a number of our own, `0.20.0.1`. Cargo takes three
//! numbers, so `Cargo.toml` holds `0.20.0+1`; everything else, this command included, says
//! `0.20.0.1`.)

use std::path::Path;
use std::process::Command;

/// Our own number is at most this: Windows Installer and VERSIONINFO hold 16 bits.
const MAX_OWN: u32 = 65_535;

/// The `version = "…"` value inside `[workspace.package]`, in our form (`0.20.0.1`).
pub fn read(manifest: &str) -> Result<String, String> {
    let (_, line) = find_line(manifest)?;
    let v = line.split_once('=').map(|(_, v)| v.trim().trim_matches('"').to_string()).unwrap_or_default();
    if v.is_empty() {
        return Err("empty [workspace.package] version".into());
    }
    Ok(v.replace('+', "."))
}

/// `manifest` with the workspace version replaced by `new` (our form); everything else is byte-for-byte unchanged.
pub fn replace(manifest: &str, new: &str) -> Result<String, String> {
    validate(new)?;
    let (idx, _) = find_line(manifest)?;
    let new = match new.match_indices('.').nth(2) {
        Some((at, _)) if !new.contains('-') => format!("{}+{}", &new[..at], &new[at + 1..]),
        _ => new.to_string(),
    };
    let mut out = String::with_capacity(manifest.len() + 8);
    for (i, line) in manifest.split_inclusive('\n').enumerate() {
        if i == idx {
            let eol = if line.ends_with("\r\n") {
                "\r\n"
            } else if line.ends_with('\n') {
                "\n"
            } else {
                ""
            };
            out.push_str(&format!("version = \"{new}\"{eol}"));
        } else {
            out.push_str(line);
        }
    }
    Ok(out)
}

/// Semver without build metadata: `MAJOR.MINOR.PATCH` plus an optional `-pre.release` tag, or
/// (the fork) a fourth number of our own, 1 to 65535.
pub fn validate(v: &str) -> Result<(), String> {
    let bad = || Err(format!("`{v}` is not a version like 1.2.3, 1.2.3.1 or 1.2.3-rc.1"));
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v, None),
    };
    let mut nums: Vec<&str> = core.split('.').collect();
    if nums.len() == 4 && pre.is_none() {
        let own = nums.pop().unwrap_or_default();
        if own.is_empty() || !own.bytes().all(|b| b.is_ascii_digit()) || own.starts_with('0') {
            return bad();
        }
        if !own.parse::<u32>().is_ok_and(|n| n <= MAX_OWN) {
            return Err(format!("`{v}`: our own number is at most {MAX_OWN} (Windows Installer holds no more)"));
        }
    }
    if nums.len() != 3 || nums.iter().any(|n| n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) || (n.len() > 1 && n.starts_with('0'))) {
        return bad();
    }
    if let Some(p) = pre
        && (p.is_empty() || p.split('.').any(|id| id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')))
    {
        return bad();
    }
    Ok(())
}

/// Index and text of the `version` line in `[workspace.package]`.
fn find_line(manifest: &str) -> Result<(usize, &str), String> {
    let mut in_section = false;
    for (i, line) in manifest.lines().enumerate() {
        let t = line.trim();
        if t.starts_with('[') {
            in_section = t == "[workspace.package]";
            continue;
        }
        if in_section
            && let Some(rest) = t.strip_prefix("version")
            && rest.trim_start().starts_with('=')
        {
            return Ok((i, line));
        }
    }
    Err("no `version = \"…\"` in [workspace.package] of the root Cargo.toml".into())
}

/// The one file that may read the version Cargo gives a crate (`mailcraft_model::update::VERSION`).
const SHOWN_IN: &str = "crates/model/src/update.rs";

/// `cargo xtask version-uses` (the fork): no other Rust file takes Cargo's version, which would
/// show `0.20.0+1` for `0.20.0.1`. An upstream merge can bring such a use back unnoticed.
pub fn check_uses(root: &Path) -> Result<(), String> {
    let out = Command::new("git")
        .current_dir(root)
        .args(["ls-files", "--cached", "--others", "--exclude-standard", "*.rs", ":!vendor"])
        .output()
        .map_err(|e| format!("git ls-files: {e}"))?;
    if !out.status.success() {
        return Err(format!("git ls-files: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let list = String::from_utf8_lossy(&out.stdout);
    // (A file deleted and not yet committed is still listed.)
    let files = list.lines().filter_map(|f| std::fs::read_to_string(root.join(f)).ok().map(|text| (f, text)));
    let found: Vec<String> = files.filter(|(f, text)| *f != SHOWN_IN && uses_cargos(text)).map(|(f, _)| f.to_string()).collect();
    if found.is_empty() {
        println!("version-uses: the version is read in {SHOWN_IN} alone");
        return Ok(());
    }
    Err(format!("take `mailcraft_model::update::VERSION`, not Cargo's version, in:\n  {}", found.join("\n  ")))
}

/// Whether `text` takes the version from Cargo at compile time, however it is spaced.
fn uses_cargos(text: &str) -> bool {
    let text: String = text.split_whitespace().collect();
    text.contains("env!(\"CARGO_PKG_VERSION")
}

pub fn run(root: &Path, args: &[&str]) -> Result<(), String> {
    let path = root.join("Cargo.toml");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    match args {
        [] => {
            println!("{}", read(&text)?);
            Ok(())
        }
        ["set", new] => {
            let old = read(&text)?;
            let updated = replace(&text, new)?;
            // Write atomically: a half-written root manifest breaks every build in the workspace.
            let tmp = root.join("target").join("Cargo.toml.xtask-version");
            std::fs::create_dir_all(root.join("target")).map_err(|e| format!("create target/: {e}"))?;
            std::fs::write(&tmp, updated).map_err(|e| format!("write {}: {e}", tmp.display()))?;
            std::fs::rename(&tmp, &path).map_err(|e| format!("replace {}: {e}", path.display()))?;
            // Refresh the workspace members' entries in Cargo.lock (no dependency upgrades).
            let mut c = crate::cargo();
            c.args(["update", "--workspace", "--offline"]);
            if crate::run(c, "cargo update --workspace --offline").is_err() {
                let mut c = crate::cargo();
                c.args(["update", "--workspace"]);
                crate::run(c, "cargo update --workspace")?;
            }
            println!("version: {old} -> {new}");
            Ok(())
        }
        _ => Err("usage: cargo xtask version [set X.Y.Z[.N | -pre]]".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = "[workspace]\nmembers = [\"a\"]\n\n[workspace.package]\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace.dependencies]\nfoo = { version = \"1\" }\n";

    #[test]
    fn reads_the_workspace_version() {
        assert_eq!(read(MANIFEST).unwrap(), "0.1.0");
        assert!(read("[package]\nversion = \"1.0.0\"\n").is_err());
    }

    #[test]
    fn replaces_only_the_workspace_version() {
        let out = replace(MANIFEST, "1.2.3-rc.1").unwrap();
        assert_eq!(read(&out).unwrap(), "1.2.3-rc.1");
        assert_eq!(out, MANIFEST.replace("version = \"0.1.0\"", "version = \"1.2.3-rc.1\""));
        assert!(out.contains("foo = { version = \"1\" }"));
    }

    /// The fork: our form outside, Cargo's inside.
    #[test]
    fn our_own_number_is_cargos_build_metadata() {
        let out = replace(MANIFEST, "0.20.0.1000").unwrap();
        assert!(out.contains("version = \"0.20.0+1000\""), "{out}");
        assert_eq!(read(&out).unwrap(), "0.20.0.1000");
        assert!(validate("0.20.0.65535").is_ok());
        assert!(validate("0.20.0.65536").unwrap_err().contains("at most 65535"));
        for bad in ["0.20.0+1", "0.20.0.0", "0.20.0.01", "0.20.0.", "0.20.0.1.1", "0.20.0.1-rc.1", "0.20"] {
            assert!(validate(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_use_of_cargos_version_is_found() {
        assert!(uses_cargos("let v = env!(\n    \"CARGO_PKG_VERSION\"\n);"));
        assert!(!uses_cargos("const R: &str = env!(\"CARGO_PKG_REPOSITORY\"); let v = VERSION;"));
    }

    #[test]
    fn keeps_crlf_line_endings() {
        let crlf = MANIFEST.replace('\n', "\r\n");
        let out = replace(&crlf, "2.0.0").unwrap();
        assert_eq!(out, crlf.replace("\"0.1.0\"", "\"2.0.0\""));
    }

    #[test]
    fn the_real_manifest_has_a_valid_version() {
        let text = std::fs::read_to_string(crate::root().join("Cargo.toml")).unwrap();
        validate(&read(&text).unwrap()).unwrap();
    }
}
