// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A copy of a mailbox that is without a file of it says so on the error stream and in the exit
//! status, whichever way the command line writes it, and never replaces a file; a whole one says
//! nothing of the kind. Every address is invented.
#![cfg(not(target_arch = "wasm32"))]

use std::path::{Path, PathBuf};
use std::process::Command;

use mailcraft_engine::Session;
use mailcraft_model::{Attachment, Mailbox, Message};
use serde_json::json;

/// A folder of this test's own in the system's temporary folder, removed afterwards.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("mailcraft-cli-copy-with-missing-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn name(&self, n: &str) -> String {
        self.0.join(n).to_string_lossy().into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Whether `mailcraft-cli args` succeeds, and what it says on its error stream.
fn says(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_mailcraft-cli")).args(args).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// `file.saveAs` to `path`, as `run --cmd` takes it.
fn save_as(path: &str) -> String {
    format!("file.saveAs={}", json!({"path": path}))
}

/// A mailbox with one message, Plans, and its one attachment, kept at `home`; the message's id.
fn mailbox_at(home: &str) -> u64 {
    let mut mb = Mailbox::with_local_account("Avery Quinn", "avery@example.org");
    let mut m = Message { folder: mb.inbox().unwrap(), subject: "Plans".into(), ..Default::default() };
    m.attachments.push(Attachment::new("plans.bin", "application/octet-stream", vec![7; 100_000]));
    let id = mb.add_message(m).unwrap();
    Session::new(mb).run("file.save", &json!({"path": home})).unwrap();
    id
}

fn remove_files(dir: &Path) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.file_type().unwrap().is_dir() {
            remove_files(&e.path());
        } else {
            std::fs::remove_file(e.path()).unwrap();
        }
    }
}

#[test]
fn a_copy_without_a_file_says_so_and_fails_and_never_replaces_a_whole_one() {
    let dir = Scratch::new("ways");
    let name = |n: &str| dir.name(n);
    let (home, good) = (name("home.mailcraft"), name("good.mailcraft"));
    mailbox_at(&home);

    let not_whole = "the copy is not complete: 1 file of the mailbox couldn't be read";
    let (fine, said) = says(&["export", &home, &good]);
    assert!(fine && !said.contains("not complete"), "{said}");
    remove_files(&dir.0.join("home.mailcraft.blobs"));
    let kept = std::fs::read(&good).unwrap();
    for (i, way) in ["export", "convert", "--save", "--cmd"].into_iter().enumerate() {
        let run = |to: &str| match way {
            "--save" => says(&["run", "--file", &home, "--save", to]),
            "--cmd" => says(&["run", "--file", &home, "--cmd", &save_as(to)]),
            _ => says(&[way, &home, to]),
        };
        let (fine, said) = run(&good);
        assert!(!fine && said.contains("is already there"), "{way}: {said}");
        assert!(std::fs::read(&good).unwrap() == kept, "{way}");
        let new = name(&format!("copy-{i}.mailcraft"));
        let (fine, said) = run(&new);
        assert!(!fine && said.contains(not_whole), "{way}: {said}");
        assert!(Path::new(&new).is_file(), "{way}");
    }
    // Whoever reads what `run --print` prints may have gone: the copy is no less incomplete.
    let args = ["run", "--file", &home, "--cmd", &save_as(&name("closed.mailcraft")), "--print"];
    let (reads, writes) = std::io::pipe().unwrap();
    drop(reads);
    let out = Command::new(env!("CARGO_BIN_EXE_mailcraft-cli")).args(args).stdout(writes).output().unwrap();
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains(not_whole), "{out:?}");
}
