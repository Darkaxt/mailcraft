// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use std::fs;
use std::path::{Path, PathBuf};

use super::{ICONS, icon_path, launcher_path, refresh_in};

/// A data folder of its own for a test (`XDG_DATA_HOME`), empty.
fn data(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mailcraft-desktop-icons-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

#[cfg(unix)]
#[test]
fn an_icon_that_is_a_link_is_left_alone() {
    let dir = data("link");
    put(&launcher_path(&dir), b"[Desktop Entry]\n");
    let elsewhere = dir.join("elsewhere.png");
    put(&elsewhere, b"a package's");
    let icon = icon_path(&dir, "256x256", "png");
    fs::create_dir_all(icon.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &icon).unwrap();
    assert_eq!(refresh_in(&dir).unwrap(), 0);
    assert_eq!(fs::read(&elsewhere).unwrap(), b"a package's");
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_link_left_where_the_new_file_is_written_is_never_followed() {
    let dir = data("planted");
    put(&launcher_path(&dir), b"[Desktop Entry]\n");
    let icon = icon_path(&dir, "256x256", "png");
    put(&icon, b"old picture");
    let elsewhere = dir.join("elsewhere");
    put(&elsewhere, b"not ours");
    let temp = icon.with_file_name("io.github.billsecond.mailcraft.png.new");
    std::os::unix::fs::symlink(&elsewhere, &temp).unwrap();
    assert_eq!(refresh_in(&dir).unwrap(), 1);
    assert_eq!(fs::read(&elsewhere).unwrap(), b"not ours");
    let (_, _, bytes) = ICONS.iter().copied().find(|(size, _, _)| *size == "256x256").unwrap();
    assert_eq!(fs::read(&icon).unwrap(), bytes);
    assert!(fs::symlink_metadata(&temp).is_err(), "nothing left beside it");
    fs::remove_dir_all(&dir).unwrap();
}
