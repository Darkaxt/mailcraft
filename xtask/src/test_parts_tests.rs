// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

/// Cargo only warns about an `--exclude` it doesn't know, so a renamed package would be left
/// out of its part and tested in `rest` unnoticed.
#[test]
fn every_named_package_is_in_the_workspace_and_in_one_part() {
    let root = crate::root();
    let known: Vec<String> = crate::affected::packages(&crate::metadata().unwrap(), &root).unwrap().into_iter().map(|p| p.name).collect();
    let mut named: Vec<&str> = NAMED.iter().flat_map(|(_, packages)| packages.iter().copied()).collect();
    for p in &named {
        assert!(known.iter().any(|k| k == p), "{p} is not a package of the workspace");
    }
    let count = named.len();
    named.sort_unstable();
    named.dedup();
    assert_eq!(named.len(), count, "a package is in two parts");
}
