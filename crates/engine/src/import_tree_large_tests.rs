// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A folder of mbox files of any size (`file.importFolderTree`, #3368): read a message at a time,
//! the content of what is read on disk beside the mailbox file, no cap on the size of a file or of
//! the folder where there is somewhere to put it, and what a cap left out said as such. The caps
//! are made small in tests, so that none writes gigabytes.

use serde_json::json;

use crate::Session;
use crate::import_pst_memory_tests::{Temp, noise, now};

fn plain_session() -> Session {
    Session::at(mailcraft_model::Mailbox::with_local_account("", ""), now(), 0)
}

/// A mailbox kept in a file in `dir`.
fn kept_session(dir: &Temp) -> Session {
    let mut s = plain_session();
    s.run("file.save", &json!({"path": dir.mailbox()})).unwrap();
    s
}

/// `n` messages of about 3 KB of attachment each, tagged `tag`.
fn mbox(n: usize, tag: &str) -> Vec<u8> {
    let mut out = String::new();
    for i in 0..n {
        let file = crate::cmd::base64_encode(&noise(i as u64 + 1, 3_000));
        out.push_str(&format!(
            "From a@example.org Mon Oct 12 10:00:00 2026\nFrom: a@example.org\nTo: b@example.org\nSubject: {tag} {i}\nMessage-ID: <{tag}-{i}@example.org>\nDate: Mon, 12 Oct 2026 10:00:00 +0000\nContent-Type: multipart/mixed; boundary=\"b\"\n\n--b\nContent-Type: text/plain\n\nBody {i}\n--b\nContent-Type: application/octet-stream; name=\"f.bin\"\nContent-Transfer-Encoding: base64\nContent-Disposition: attachment; filename=\"f.bin\"\n\n{file}\n--b--\n\n"
        ));
    }
    out.into_bytes()
}

fn tree(dir: &Temp, files: &[(&str, usize)]) -> String {
    let root = dir.0.join("Mail");
    std::fs::create_dir_all(&root).unwrap();
    for (name, n) in files {
        std::fs::write(root.join(name), mbox(*n, name)).unwrap();
    }
    root.display().to_string()
}

#[test]
fn a_tree_read_for_one_mailbox_file_is_not_put_into_another() {
    let dir = Temp::new("tree-moved");
    let root = tree(&dir, &[("A", 40)]);
    let mut s = kept_session(&dir);
    let room = crate::import_tree::Room::of(&s).unwrap();
    let parsed = crate::import_tree::load_path(&root, None, false, &room, &crate::import_tree::Progress::default()).unwrap();
    s.path = Some(dir.0.join("other.mailcraft"));
    let e = crate::import_tree::finish(&mut s, parsed, false).unwrap_err().to_string();
    assert!(e.contains("moved to another file"), "{e}");
    assert!(s.mailbox.messages.is_empty());
}

#[test]
fn a_cancelled_tree_changes_nothing() {
    let dir = Temp::new("tree-cancel");
    let root = tree(&dir, &[("A", 40)]);
    let s = kept_session(&dir);
    let progress = crate::import_tree::Progress::default();
    progress.cancel();
    let room = crate::import_tree::Room::of(&s).unwrap();
    assert!(crate::import_tree::load_path(&root, None, false, &room, &progress).is_err());
    assert!(s.mailbox.messages.is_empty());
}

#[test]
fn a_disk_that_cannot_take_the_content_fails_the_tree_and_changes_nothing() {
    let dir = Temp::new("tree-nodisk");
    let root = tree(&dir, &[("A", 40)]);
    let mut s = kept_session(&dir);
    let blobs = crate::store::blob_dir(&dir.mailbox());
    let _ = std::fs::remove_dir_all(&blobs);
    std::fs::write(&blobs, b"in the way").unwrap();
    assert!(s.run("file.importFolderTree", &json!({"path": root})).is_err());
    assert!(s.mailbox.messages.is_empty());
    assert!(s.mailbox.folders.iter().all(|f| f.name != "Mail"));
}

/// Whether a file under `dir` holds `bytes`.
fn anywhere_in(dir: &std::path::Path, bytes: &[u8]) -> bool {
    std::fs::read_dir(dir).unwrap().flatten().any(|e| match e.file_type().unwrap().is_dir() {
        true => anywhere_in(&e.path(), bytes),
        false => std::fs::read(e.path()).unwrap().windows(bytes.len()).any(|w| w == bytes),
    })
}

/// Content written while a folder is read outlives a save, a sweep and an undo until a redo wants it,
/// goes along with Save As, and is never in the clear beside an encrypted mailbox.
#[test]
fn what_went_to_disk_is_there_after_undo_a_sweep_and_save_as_and_encrypted_with_the_mailbox() {
    use crate::store::{self, convert, seal};
    let whole = |s: &mut Session| {
        let ids: Vec<_> = s.mailbox.messages.keys().copied().collect();
        ids.len() == 40 && ids.into_iter().all(|id| s.loaded_message(id).is_ok_and(|m| m.attachments[0].data.len() == 3_000))
    };
    let sweep = |path: &std::path::Path| store::sweep(path, std::time::Duration::ZERO).unwrap();
    for encrypted in [false, true] {
        let dir = Temp::new(if encrypted { "tree-sealed" } else { "tree-swept" });
        let root = tree(&dir, &[("A", 40)]);
        let mut s = kept_session(&dir);
        if encrypted {
            let (id, key) = (seal::MailboxId::random().unwrap(), seal::MailboxKey::random().unwrap());
            convert::encrypt(&dir.mailbox(), id, &key, &convert::Agreed::default(), &convert::ConvertProgress::default()).unwrap();
            s = Session::at(store::open(&dir.mailbox()).unwrap().mailbox, now(), 0);
            s.path = Some(dir.mailbox());
        }
        s.run("file.importFolderTree", &json!({"path": root})).unwrap();
        assert!(dir.blobs() > 0, "content is on disk already");
        // (Its beginning as it is in the clear: the first of the messages' attachments.)
        let plain = noise(1, 3_000);
        assert_eq!(anywhere_in(&dir.0, &plain[..64]), !encrypted, "in the clear on disk");
        sweep(&dir.mailbox());
        s.run("file.save", &json!({"path": dir.mailbox()})).unwrap();
        s.run("edit.undo", &json!({})).unwrap();
        s.run("file.save", &json!({"path": dir.mailbox()})).unwrap();
        sweep(&dir.mailbox());
        s.run("edit.redo", &json!({})).unwrap();
        assert!(whole(&mut s), "encrypted: {encrypted}");
        if !encrypted {
            s.run("file.saveAs", &json!({"path": dir.0.join("copy.mailcraft")})).unwrap();
            assert_eq!(crate::io::open_path(&dir.0.join("copy.mailcraft")).unwrap().messages.len(), 40);
        }
    }
}
