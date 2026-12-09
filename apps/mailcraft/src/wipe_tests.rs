// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Removing everything MailCraft keeps on this computer (#177): the host's part, in folders of
//! their own in the system's temporary folder (never the real settings).

use super::*;

/// A scratch folder of this test's own in the system's temporary folder (never the real
/// settings): `<tmp>/mailcraft-wipe-<name>-<pid>/`.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("mailcraft-wipe-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
    fn join(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }
    fn file(&self, p: &str, text: &str) -> PathBuf {
        let path = self.join(p);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn roots(scratch: &Scratch) -> Roots {
    let settings = scratch.join("config/mailcraft");
    let attachments = scratch.join("cache/MailCraft/Attachments");
    Roots {
        list: vec![
            Root { path: settings.clone(), name: "mailcraft", itself: true },
            Root { path: attachments.clone(), name: "Attachments", itself: true },
        ],
        parents: vec![Root { path: scratch.join("cache/MailCraft"), name: "MailCraft", itself: true }],
        settings: Some(settings),
    }
}

fn fill(scratch: &Scratch) {
    scratch.file("config/mailcraft/mailbox.mailcraft", "headers");
    scratch.file("config/mailcraft/mailbox.mailcraft.blobs/3f/3f2a", "body");
    scratch.file("config/mailcraft/mailbox.mailcraft.words", "w");
    scratch.file("config/mailcraft/mailbox.mailcraft.dav/7/ab12", "a calendar server's document");
    scratch.file("config/mailcraft/ui.json", "{}");
    scratch.file("config/mailcraft/logs/mailcraft.log", "log");
    scratch.file("config/mailcraft/pictures/ab/abcd", "png");
    scratch.file("cache/MailCraft/Attachments/123-1-0/1/report.pdf", "pdf");
}

#[test]
fn everything_in_the_known_folders_goes_and_nothing_outside_them() {
    let scratch = Scratch::new("all");
    fill(&scratch);
    // Neighbours that are not MailCraft's.
    let other_config = scratch.file("config/other-app/settings", "keep");
    let other_cache = scratch.file("cache/other-app/data", "keep");
    let mine = scratch.file("Documents/export.mailcraft", "the owner's own file");

    let report = erase(&roots(&scratch), None);

    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(report.left.is_empty());
    assert!(!scratch.join("config/mailcraft").exists());
    assert!(!scratch.join("cache/MailCraft").exists());
    assert!(other_config.exists() && other_cache.exists() && mine.exists());
    assert!(report.removed >= 7);
}

#[cfg(unix)]
#[test]
fn a_link_pointing_outside_is_removed_but_never_followed() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new("link");
    fill(&scratch);
    let outside = scratch.file("elsewhere/precious/file.txt", "keep me");
    // A link to a folder and a link to a file, inside the settings folder.
    symlink(scratch.join("elsewhere/precious"), scratch.join("config/mailcraft/logs/dir-link")).unwrap();
    symlink(&outside, scratch.join("config/mailcraft/file-link")).unwrap();
    // And a dangling one.
    symlink(scratch.join("elsewhere/nothing"), scratch.join("config/mailcraft/dangling")).unwrap();

    let report = erase(&roots(&scratch), None);

    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(outside.exists(), "what a link led to was removed");
    assert_eq!(fs::read_to_string(&outside).unwrap(), "keep me");
    assert!(!scratch.join("config/mailcraft").exists());
}

#[cfg(unix)]
#[test]
fn a_root_that_is_itself_a_link_is_left_entirely_alone() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new("rootlink");
    let target = scratch.file("dotfiles/mailcraft/ui.json", "{}");
    fs::create_dir_all(scratch.join("config")).unwrap();
    symlink(scratch.join("dotfiles/mailcraft"), scratch.join("config/mailcraft")).unwrap();

    let report = erase(&roots(&scratch), None);

    assert!(target.exists());
    assert!(report.failed.iter().any(|(_, why)| *why == Why::IsLink), "{:?}", report.failed);
}

#[test]
fn a_root_that_is_not_named_as_ours_is_refused() {
    let scratch = Scratch::new("name");
    let precious = scratch.file("home/Documents/letter.txt", "dear…");
    let wrong = Root { path: scratch.join("home"), name: "mailcraft", itself: true };
    let relative = Root { path: PathBuf::from("mailcraft"), name: "mailcraft", itself: true };
    let up = Root { path: scratch.join("home/../home/mailcraft"), name: "mailcraft", itself: true };
    let roots = Roots { list: vec![wrong, relative, up], ..Default::default() };

    let report = erase(&roots, None);

    assert!(precious.exists());
    assert!(report.failed.len() >= 2, "{:?}", report.failed);
    assert_eq!(report.removed, 0);
}

// ---- the review of #294 ----

#[test]
fn the_mailbox_file_goes_before_its_content_and_word_index() {
    assert_eq!(tier("mailbox.mailcraft", false), 0);
    assert_eq!(tier("mailbox.mailcraft.format2", false), 0);
    assert_eq!(tier("mailbox.mailcraft.blobs", true), 1);
    assert_eq!(tier("mailbox.mailcraft.words", false), 1);
    assert_eq!(tier("ui.json", false), 2);
    assert_eq!(tier("logs", true), 2);
    // Sorted, as `clear` does: file, then content, then the rest.
    let mut names = [(tier("ui.json", false), "ui.json"), (tier("mailbox.mailcraft.blobs", true), "b"), (tier("mailbox.mailcraft", false), "m")];
    names.sort();
    assert_eq!(names.iter().map(|n| n.1).collect::<Vec<_>>(), ["m", "b", "ui.json"]);
}

#[cfg(unix)]
#[test]
fn a_mailbox_file_that_cannot_go_keeps_its_content_so_nothing_dangles() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new("dangling");
    fill(&scratch);
    let settings = scratch.join("config/mailcraft");
    // The folder can't be changed: no file in it can be removed (as a locked file would be).
    fs::set_permissions(&settings, fs::Permissions::from_mode(0o500)).unwrap();
    let denied = fs::remove_file(settings.join("mailbox.mailcraft")).is_err();

    let report = erase(&roots(&scratch), None);

    // As root nothing was denied and the folder is gone with the rest.
    let _ = fs::set_permissions(&settings, fs::Permissions::from_mode(0o700));
    if denied {
        assert!(settings.join("mailbox.mailcraft").exists());
        // Its content is still there: the mailbox that stays is whole.
        assert!(settings.join("mailbox.mailcraft.blobs/3f/3f2a").exists(), "content went while its mailbox stayed");
        assert!(report.failed.iter().any(|(_, why)| *why == Why::MailboxStays), "{:?}", report.failed);
    }
}
