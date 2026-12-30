// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! `cargo xtask spdx [--fix]`: every Rust and Kotlin (`.kt`, `.kts`) source file and every
//! script (`.sh`, `.py`, `.ps1`) starts with its copyright and licence (REUSE-style SPDX lines; in
//! a script after its `#!` line), so a file copied out of the repository still says whose it is and
//! under what terms (Kotlin only under `apps/mailcraft-android`). `--fix` adds the lines to the
//! files that lack them. (The fork: but for the scripts [`copied_script`] names.)

use std::path::Path;
use std::process::Command;

pub const HEADER: &str = "// SPDX-FileCopyrightText: MailCraft contributors\n// SPDX-License-Identifier: MIT OR Apache-2.0\n";

// These seven imported adapters retain their actual MIT copyright/licence.
// Their exact source and original hashes are recorded in native/craft-content/
// sources.json. No directory or Rust file is exempt from the header check.
fn expected_header(path: &str) -> String {
    if path.starts_with("vendor/winit/") {
        return "// SPDX-FileCopyrightText: The winit contributors\n// SPDX-License-Identifier: Apache-2.0\n".to_owned();
    }
    if path.starts_with("vendor/cosca/") {
        return "// SPDX-FileCopyrightText: Anna Zhukova\n// SPDX-License-Identifier: Apache-2.0\n".to_owned();
    }
    let imported = match path {
        "native/craft-content/adapters/gridcraft/engine.rs" => {
            "// SPDX-FileCopyrightText: 2026 Protagonist Labs, Pathweft and MailCraft contributors\n// SPDX-License-Identifier: MIT\n"
        }
        "native/craft-content/adapters/wordcraft/engine.rs"
        | "native/craft-content/adapters/deckcraft/engine.rs"
        | "native/craft-content/adapters/pdfcraft/engine.rs"
        | "native/craft-content/adapters/photocraft/engine.rs"
        | "native/craft-content/adapters/vectorcraft/engine.rs"
        | "native/craft-content/adapters/figcraft/engine.rs" => {
            "// SPDX-FileCopyrightText: 2026 Protagonist Labs and Pathweft contributors\n// SPDX-License-Identifier: MIT\n"
        }
        _ => return header(path),
    };
    imported.to_owned()
}

/// The endings of the files that carry the lines, as git takes them.
const SOURCES: [&str; 6] = ["*.rs", "*.kt", "*.kts", "*.sh", "*.py", "*.ps1"];

fn is_script(file: &str) -> bool {
    [".sh", ".py", ".ps1"].iter().any(|ext| file.ends_with(ext))
}

/// [`HEADER`] as `file` writes a comment: `#` in a script, `//` in the rest.
fn header(file: &str) -> String {
    if is_script(file) { HEADER.replace("// ", "# ") } else { HEADER.to_owned() }
}

/// A script's `text` cut after its `#!` line, which has to stay the first (empty when it has none;
/// in Rust, `#!` starts an attribute).
fn split_shebang<'a>(file: &str, text: &'a str) -> (&'a str, &'a str) {
    let end = if is_script(file) && text.starts_with("#!") { text.find('\n').map_or(text.len(), |at| at + 1) } else { 0 };
    text.split_at_checked(end).unwrap_or(("", text))
}

/// Whether `text` starts with the lines of [`expected_header`], whatever its line endings (a Windows
/// checkout has CRLF).
fn has_header(file: &str, text: &str) -> bool {
    let mut lines = split_shebang(file, text).1.lines();
    expected_header(file).lines().all(|want| lines.next() == Some(want))
}

/// `text` with the lines of [`expected_header`] put in.
fn with_header(file: &str, text: &str) -> String {
    let (shebang, rest) = split_shebang(file, text);
    let end = if shebang.is_empty() || shebang.ends_with('\n') { "" } else { "\n" };
    format!("{shebang}{end}{}{rest}", expected_header(file))
}

/// The source files and scripts among `files` lacking their exact first-party or preserved
/// imported SPDX header.
pub fn missing(files: &[String], read: impl Fn(&str) -> Option<String>) -> Vec<&str> {
    files.iter().filter(|f| is_source(f)).filter(|f| read(f).is_some_and(|text| !has_header(f, &text))).map(String::as_str).collect()
}

/// (The fork: a script under `vendor/` is copied code, kept as its authors wrote it, and those of
/// `native/craft-content/` are bound byte by byte into the content runtime a release ships: a line
/// added there would need a new runtime. Their Rust files are checked like any other.)
fn copied_script(file: &str) -> bool {
    is_script(file) && (file.starts_with("vendor/") || file.starts_with("native/craft-content/"))
}

fn is_source(file: &str) -> bool {
    !copied_script(file) && SOURCES.iter().any(|glob| file.ends_with(glob.trim_start_matches('*')))
}

pub fn run(root: &Path, fix: bool) -> Result<(), String> {
    let out = Command::new("git")
        .current_dir(root)
        .args(["ls-files", "--cached", "--others", "--exclude-standard"])
        .args(SOURCES)
        .output()
        .map_err(|e| format!("git ls-files: {e}"))?;
    let files: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().filter(|f| is_source(f)).map(str::to_owned).collect();
    let read = |f: &str| std::fs::read_to_string(root.join(f)).ok();
    let miss = missing(&files, read);
    if miss.is_empty() {
        println!("spdx: all {} source files carry their copyright and licence", files.len());
        return Ok(());
    }
    if !fix {
        return Err(format!("{} source file(s) lack the SPDX lines (run `cargo xtask spdx --fix`):\n  {}", miss.len(), miss.join("\n  ")));
    }
    for f in &miss {
        let path = root.join(f);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{f}: {e}"))?;
        std::fs::write(&path, with_header(f, &text)).map_err(|e| format!("{f}: {e}"))?;
    }
    println!("spdx: added the lines to {} file(s)", miss.len());
    Ok(())
}

#[cfg(test)]
#[path = "spdx_import_tests.rs"]
mod import_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_rust_files_without_the_lines() {
        let files = vec!["a.rs".to_string(), "b.rs".into(), "c.md".into(), "gone.rs".into(), "crlf.rs".into()];
        let read = |f: &str| match f {
            "a.rs" => Some(format!("{HEADER}fn a() {{}}\n")),
            "b.rs" => Some("//! b\n".into()),
            "crlf.rs" => Some(HEADER.replace('\n', "\r\n")),
            "c.md" => Some("# c\n".into()),
            _ => None,
        };
        assert_eq!(missing(&files, read), vec!["b.rs"]);
        // (The fork: copied scripts are left out, Rust files beside them and our own scripts not.)
        let files = ["vendor/x/a.py", "native/craft-content/b.ps1", "vendor/x/a.rs", "native/craft-content/b.rs", "packaging/c.py"];
        let files = files.map(str::to_owned);
        assert_eq!(missing(&files, |_| Some("x\n".into())), ["vendor/x/a.rs", "native/craft-content/b.rs", "packaging/c.py"]);
    }

    #[test]
    fn finds_kotlin_files_without_the_lines() {
        let files = vec!["A.kt".to_string(), "B.kt".into(), "build.gradle.kts".into()];
        let read = |f: &str| match f {
            "A.kt" => Some(format!("{HEADER}package x\n")),
            _ => Some("package x\n".into()),
        };
        assert_eq!(missing(&files, read), vec!["B.kt", "build.gradle.kts"]);
    }
}
