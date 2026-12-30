// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

/// Every commit has a higher code than the one before it, all are above those made from a version
/// (190399 at most), and a checkout without every commit has none.
#[test]
fn the_code_rises_with_each_commit_and_a_shallow_checkout_has_none() {
    let dir = std::env::temp_dir().join(format!("mailcraft-version-code-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let whole = dir.join("whole");
    std::fs::create_dir_all(&whole).unwrap();
    git(&whole, &["init", "--quiet"]).unwrap();
    let commit = || {
        let who = ["-c", "user.name=t", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false"];
        git(&whole, &[&who[..], &["commit", "--quiet", "--allow-empty", "-m", "one more"]].concat()).unwrap();
        code(&whole).unwrap()
    };
    let (first, second) = (commit(), commit());
    assert!(190_399 < first && first < second, "{first} {second}");

    let from = format!("file://{}{}", if cfg!(windows) { "/" } else { "" }, whole.display().to_string().replace('\\', "/"));
    git(&dir, &["clone", "--quiet", "--depth", "1", &from, "shallow"]).unwrap();
    assert!(code(&dir.join("shallow")).unwrap_err().contains("doesn't have every commit"));
    let _ = std::fs::remove_dir_all(&dir);
}
