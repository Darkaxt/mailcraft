// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

fn pkg(name: &str, dir: &str, deps: &[&str], dev: &[&str]) -> Package {
    let build_deps: Vec<String> = deps.iter().map(|d| d.to_string()).collect();
    let mut all = build_deps.clone();
    all.extend(dev.iter().map(|d| d.to_string()));
    Package { name: name.into(), dir: dir.into(), deps: all, build_deps }
}

/// A small workspace: model at the bottom, i18n beside it, engine on model, the binding on engine,
/// the UI and the CLI on top, and xtask.
fn workspace() -> Vec<Package> {
    vec![
        pkg("mailcraft-model", "crates/model", &[], &[]),
        pkg("mailcraft-i18n", "crates/i18n", &[], &[]),
        pkg("mailcraft-mime", "crates/mime", &[], &[]),
        pkg("mailcraft-smime", "crates/smime", &[], &[]),
        pkg("mailcraft-engine", "crates/engine", &["mailcraft-model", "mailcraft-i18n", "mailcraft-smime"], &[]),
        pkg("mailcraft-mobile", "crates/mobile", &["mailcraft-engine"], &[]),
        pkg("mailcraft-ui-egui", "crates/ui-egui", &["mailcraft-engine"], &[]),
        pkg("mailcraft-cli", "apps/mailcraft-cli", &["mailcraft-engine"], &["mailcraft-ui-egui"]),
        pkg("xtask", "xtask", &["mailcraft-i18n"], &[]),
    ]
}

fn files(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn pr(list: &[&str]) -> Plan {
    plan("pull_request", false, Some(&files(list)), &workspace())
}

const LINUX_ONLY: &str = r#"[{"os":"ubuntu-24.04","part":"all"}]"#;
/// A pull request's: Windows in parts.
const NO_MACOS: &str = concat!(
    r#"[{"os":"ubuntu-24.04","part":"all"},"#,
    r#"{"os":"windows-latest","part":"core"},{"os":"windows-latest","part":"ui"},{"os":"windows-latest","part":"rest"}]"#
);
/// A push to main's or a run's by hand: nothing in parts.
const WHOLE: &str = r#"[{"os":"ubuntu-24.04","part":"all"},{"os":"windows-latest","part":"all"}]"#;
const ALL_OS: &str = concat!(
    r#"[{"os":"ubuntu-24.04","part":"all"},"#,
    r#"{"os":"macos-latest","part":"core"},{"os":"macos-latest","part":"ui"},{"os":"macos-latest","part":"rest"},"#,
    r#"{"os":"windows-latest","part":"core"},{"os":"windows-latest","part":"ui"},{"os":"windows-latest","part":"rest"}]"#
);

fn always() -> String {
    TREE_WIDE.iter().map(|(_, t)| *t).collect::<Vec<_>>().join(" | ")
}

#[test]
fn a_leaf_crate_runs_its_own_tests_and_its_dependents() {
    let p = pr(&["crates/ui-egui/src/reading.rs", "docs/gaps.md"]);
    assert_eq!(p.full, None);
    assert_eq!(p.selected, ["mailcraft-ui-egui"]);
    assert_eq!(p.filter(), format!("rdeps(=mailcraft-ui-egui) | {}", always()));
    assert!(p.rust && !p.linux_only);
    assert_eq!(p.matrix(), NO_MACOS);
    // The UI isn't part of the phone binding.
    assert!(!p.android_rust && !p.android_app);
    assert!(p.why.iter().any(|w| w == "crates/ui-egui/src/reading.rs -> mailcraft-ui-egui"), "{:?}", p.why);
}

#[test]
fn the_root_manifest_and_other_global_files_run_everything() {
    for f in [
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        ".cargo/config.toml",
        ".config/nextest.toml",
        "xtask/src/main.rs",
        ".github/workflows/ci.yml",
        ".github/scripts/apt-mirrors.sh",
    ] {
        let p = pr(&["crates/ui-egui/src/a.rs", f]);
        assert!(p.full.as_deref().is_some_and(|r| r.contains(f)), "{f}: {:?}", p.full);
        assert_eq!(p.filter(), "", "{f}");
        assert_eq!(p.matrix(), NO_MACOS, "{f}");
        assert!(p.rust && p.android_rust, "{f}");
    }
    // A member's own manifest is that member's.
    assert_eq!(pr(&["crates/engine/Cargo.toml"]).selected, ["mailcraft-engine"]);
}

#[test]
fn a_missing_or_empty_diff_runs_everything() {
    let p = plan("pull_request", false, None, &workspace());
    assert!(p.full.as_deref().is_some_and(|r| r.contains("could not be read")));
    assert_eq!(p.filter(), "");
    assert!(p.rust && p.android_app && p.android_rust);
    assert!(plan("pull_request", false, Some(&[]), &workspace()).full.is_some());
}

#[test]
fn documentation_alone_runs_no_rust() {
    let p = pr(&[
        "docs/gaps.md",
        "README.md",
        "docs/log.d/ROADMAP/progress/1.md",
        "packaging/release-notes.d/fixes/1.md",
        ".github/ISSUE_TEMPLATE/bug.yml",
    ]);
    assert!(p.full.is_none() && !p.rust && !p.android_app && !p.android_rust);
    assert_eq!(p.filter(), "");
}

#[test]
fn test_data_read_by_another_package_selects_that_package_too() {
    let p = pr(&["crates/smime/testdata/opaque.eml"]);
    assert_eq!(p.selected, ["mailcraft-mime", "mailcraft-smime"]);
}

#[test]
fn a_nested_package_wins_over_its_parent_folder() {
    let mut ws = workspace();
    ws.push(pkg("inner", "crates/engine/inner", &[], &[]));
    let p = plan("pull_request", false, Some(&files(&["crates/engine/inner/src/a.rs", "crates/engineer.rs"])), &ws);
    // `crates/engineer.rs` is not inside `crates/engine`.
    assert!(p.full.as_deref().is_some_and(|r| r.contains("crates/engineer.rs")));
    let p = plan("pull_request", false, Some(&files(&["crates/engine/inner/src/a.rs"])), &ws);
    assert_eq!(p.selected, ["inner"]);
}

/// Every test that reads the whole tree's source (it walks the root it finds two folders up) is in
/// `TREE_WIDE`, so a pull request that changes some other package still runs it.
#[test]
fn every_test_that_reads_the_whole_tree_is_known() {
    let root = crate::root();
    let mut found = Vec::new();
    for top in ["crates", "apps"] {
        walk(&root.join(top), &mut |path| {
            let Ok(text) = std::fs::read_to_string(path) else { return };
            if text.contains(r#"env!("CARGO_MANIFEST_DIR")).join("../..")"#) {
                let rel = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                found.push(rel);
            }
        });
    }
    found.sort();
    let mut known: Vec<String> = TREE_WIDE.iter().map(|(f, _)| f.to_string()).collect();
    known.sort();
    assert_eq!(found, known, "a test that reads the whole tree: add it to affected::TREE_WIDE");
}

fn walk(dir: &Path, f: &mut dyn FnMut(&Path)) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name();
        if path.is_dir() {
            if name != "target" && name != "mailcraft-android" {
                walk(&path, f);
            }
        } else if path.extension().is_some_and(|x| x == "rs") {
            f(&path);
        }
    }
}
