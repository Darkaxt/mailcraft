// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Local archive put away (0.12.30, `crate::parking`): the folders count it as before, and
//! nothing of it is lost to a save, a whole rewrite of the file, a backup or an Undo.

use std::collections::BTreeSet;

use super::*;

/// A mailbox of `n` messages (as [`mailbox`] makes them) whose messages but the first `keep` are
/// in the archive: the twin of its Inbox. The Inbox and the archive folder.
fn archived(n: usize, keep: usize) -> (Mailbox, Id, Id) {
    let mut mb = mailbox(n);
    let inbox = mb.inbox().unwrap();
    let twin = crate::cmd::archive::twin(&mut mb, inbox).unwrap();
    let ids: Vec<Id> = mb.messages.keys().copied().collect();
    for id in ids.iter().skip(keep) {
        Arc::make_mut(mb.messages.get_mut(id).unwrap()).folder = twin;
    }
    (mb, inbox, twin)
}

/// What each folder holds: messages and unread.
fn held(s: &Session, folders: &[Id]) -> Vec<(usize, usize)> {
    folders.iter().map(|f| (s.mailbox.count(*f), s.mailbox.unread_count(*f))).collect()
}

#[test]
fn every_message_packed_comes_back_as_it_was() {
    let tmp = Temp::new("park-round-trip");
    let path = tmp.file();
    let (mb, _, _) = archived(24, 0);
    save(&path, &mb).unwrap();
    clear_cache();
    let s = session_without_bodies(&path);
    assert_eq!(s.mailbox.messages.len(), 24);
    for m in s.mailbox.messages.values() {
        let p = crate::parking::freeze(m).expect("packed");
        assert_eq!(crate::parking::thaw(&p).as_ref(), Some(&**m));
    }
}

#[test]
fn the_archive_put_away_is_counted_kept_by_saves_and_taken_out_whole() {
    let tmp = Temp::new("park-save");
    let path = tmp.file();
    let (mb, inbox, twin) = archived(40, 8);
    save(&path, &mb).unwrap();
    clear_cache();
    let mut s = session_without_bodies(&path);
    let all = s.mailbox.messages.clone();
    let counts = held(&s, &[inbox, twin]);
    let folder_counts = crate::counts::FolderCounts::of(&s.mailbox);
    assert_eq!(s.park_archive(), 32);
    assert_eq!(s.mailbox.messages.len(), 8);
    assert_eq!(s.archive_parked(), 32);
    assert_eq!(held(&s, &[inbox, twin]), counts, "the folders count the archive as before");
    let parked_counts = crate::counts::FolderCounts::of(&s.mailbox);
    for f in [inbox, twin] {
        assert_eq!((parked_counts.total(f), parked_counts.unread(f)), (folder_counts.total(f), folder_counts.unread(f)));
    }
    let local = s.mailbox.local_account();
    assert_eq!(parked_counts.account(local), folder_counts.account(local));
    // The Inbox's list shows its twin: the row at its end takes the archive out.
    s.view.folder = inbox;
    assert_eq!(s.archive_parked_in_view(), 32);

    // A change elsewhere, saved: the file still has every message of the archive.
    let changed = *s.mailbox.messages.keys().next().unwrap();
    Arc::make_mut(s.mailbox.messages.get_mut(&changed).unwrap()).subject = "Changed while the archive was away".into();
    save(&path, &s.mailbox).unwrap();
    clear_cache();
    let expected = whole(&path);
    assert_eq!(expected.messages.len(), 40);
    assert_eq!(expected.message(changed).unwrap().subject, "Changed while the archive was away");

    // The file written whole (as after another program wrote it): the archive goes in as it is.
    lock(&shared(&path).state).disk = None;
    let saved = save(&path, &s.mailbox).unwrap();
    assert!(saved.compacted);
    clear_cache();
    let after = whole(&path);
    assert!(after.messages == expected.messages, "a whole rewrite keeps the archive");

    // Taken out: every message as it was.
    assert_eq!(s.load_archive("a test"), 32);
    assert_eq!(s.archive_parked(), 0);
    assert_eq!(s.mailbox.messages.len(), 40);
    for (id, m) in all.iter() {
        if *id != changed {
            assert_eq!(s.mailbox.message(*id), Some(&**m));
        }
    }
    // And the file is known to have them: the next save writes nothing for them.
    save(&path, &s.mailbox).unwrap();
    clear_cache();
    assert!(whole(&path).messages == expected.messages);
}

#[test]
fn an_undo_after_the_archive_went_away_puts_back_only_what_the_step_changed() {
    let tmp = Temp::new("park-undo");
    let path = tmp.file();
    let (mb, inbox, twin) = archived(20, 5);
    save(&path, &mb).unwrap();
    clear_cache();
    let mut s = session_without_bodies(&path);
    let archived_one = s.mailbox.messages.values().find(|m| m.folder == twin).unwrap().id;
    s.run("mail.markRead", &json!({"id": archived_one})).unwrap();
    assert!(s.mailbox.message(archived_one).unwrap().read);
    save(&path, &s.mailbox).unwrap();
    let before_park = held(&s, &[inbox, twin]);
    assert_eq!(s.park_archive(), 15);
    assert_eq!(held(&s, &[inbox, twin]), before_park);
    // The step lets go of what it didn't change, sharing the rest with the mailbox.
    let step = &s.history.last().unwrap().mailbox;
    let kept: BTreeSet<Id> = step.messages.keys().copied().collect();
    let resident: BTreeSet<Id> = s.mailbox.messages.keys().copied().chain([archived_one]).collect();
    assert_eq!(kept, resident);

    s.run("edit.undo", &json!({})).unwrap();
    let m = s.mailbox.message(archived_one).expect("put back");
    assert!(!m.read, "the step is undone");
    assert!(!s.mailbox.parked.contains(&archived_one));
    assert_eq!(s.archive_parked(), 14);
    assert_eq!(s.mailbox.count(twin), 15);
    assert_eq!(s.mailbox.unread_count(twin), 15);
    // Nothing of the archive is lost to it: taken out, every message is there.
    s.load_archive("a test");
    assert_eq!(s.mailbox.messages.len(), 20);
}

#[test]
fn a_command_naming_a_message_put_away_takes_the_archive_out_first() {
    let tmp = Temp::new("park-command");
    let path = tmp.file();
    let (mb, _, twin) = archived(12, 2);
    save(&path, &mb).unwrap();
    clear_cache();
    let mut s = session_without_bodies(&path);
    let one = s.mailbox.messages.values().find(|m| m.folder == twin).unwrap().id;
    assert_eq!(s.park_archive(), 10);
    s.run("mail.markRead", &json!({"id": one})).unwrap();
    assert_eq!(s.archive_parked(), 0);
    assert!(s.mailbox.message(one).unwrap().read);
    // Undone, it is unread again: the step saw the archive out.
    s.run("edit.undo", &json!({})).unwrap();
    assert!(!s.mailbox.message(one).unwrap().read);
    assert_eq!(s.mailbox.messages.len(), 12);
}

#[test]
fn keeping_mail_offline_leaves_the_archive_put_away() {
    // Taking older mail back to its headers runs as the mailbox opens: it looks at Microsoft and
    // Exchange accounts only, so the archive stays put away (0.12.34).
    let tmp = Temp::new("park-thin");
    let path = tmp.file();
    let (mb, _, _) = archived(12, 2);
    save(&path, &mb).unwrap();
    clear_cache();
    let mut s = session_without_bodies(&path);
    assert_eq!(s.park_archive(), 10);
    for id in ["account.thinOffline", "account.trimDevice"] {
        assert_eq!(s.archive_wanted(id, &json!({"most": 200}), true), None, "{id}");
        let _ = s.run(id, &json!({"most": 200}));
        assert_eq!(s.archive_parked(), 10, "{id}");
    }
    // What does want it says why.
    assert!(s.archive_wanted("file.saveAs", &json!({}), false).is_some_and(|why| why.contains("file.saveAs")));
}

#[test]
fn a_backup_holds_the_archive_put_away() {
    let tmp = Temp::new("park-backup");
    let path = tmp.file();
    let (mb, _, _) = archived(16, 4);
    save(&path, &mb).unwrap();
    clear_cache();
    let mut s = session_without_bodies(&path);
    assert_eq!(s.park_archive(), 12);
    let folder = tmp.0.join("backups");
    fs::create_dir_all(&folder).unwrap();
    let job = crate::backup::Job { mailbox: s.mailbox.clone(), path: path.clone(), folder, now: 1_800_000_000, force: true };
    let report = crate::backup::run(&job).unwrap();
    assert_eq!(report.messages, 16);
}

#[test]
fn only_what_the_file_has_as_it_is_goes_away() {
    let tmp = Temp::new("park-unsaved");
    let path = tmp.file();
    let (mb, _, twin) = archived(10, 0);
    save(&path, &mb).unwrap();
    clear_cache();
    let mut s = session_without_bodies(&path);
    let one = s.mailbox.messages.values().find(|m| m.folder == twin).unwrap().id;
    Arc::make_mut(s.mailbox.messages.get_mut(&one).unwrap()).subject = "Not saved yet".into();
    assert_eq!(s.park_archive(), 9);
    assert_eq!(s.mailbox.message(one).unwrap().subject, "Not saved yet");
    save(&path, &s.mailbox).unwrap();
    assert_eq!(s.park_archive(), 1);
    assert_eq!(s.mailbox.messages.len(), 0);
    clear_cache();
    assert_eq!(whole(&path).message(one).unwrap().subject, "Not saved yet");
}

#[test]
fn nothing_keeps_the_memory_of_a_message_put_away() {
    let tmp = Temp::new("park-weak");
    let path = tmp.file();
    let (mb, _, twin) = archived(10, 2);
    save(&path, &mb).unwrap();
    clear_cache();
    let mut s = session_without_bodies(&path);
    let counted = s.folder_counts().folder(twin);
    let held: Vec<Arc<Message>> = s.mailbox.messages.values().filter(|m| m.folder == twin).cloned().collect();
    assert_eq!(s.park_archive(), 8);
    for m in &held {
        assert_eq!(Arc::strong_count(m), 1, "only this test holds message {}", m.id);
        assert_eq!(Arc::weak_count(m), 0, "nothing points at message {}", m.id);
    }
    // Put away or out, the folder counts the same.
    assert_eq!(s.folder_counts().folder(twin), counted);
    assert_eq!(s.load_archive("a test"), 8);
    assert_eq!(s.folder_counts().folder(twin), counted);
}

/// Whether nothing `parts` names is taken to be in memory.
fn none_held(parts: &Parts) -> bool {
    parts
        .text
        .iter()
        .chain(&parts.html)
        .chain(&parts.hidden)
        .chain(parts.attachments.iter().flatten())
        .chain(&parts.original)
        .chain(&parts.headers)
        .all(|p| !p.held)
}

#[test]
fn a_window_puts_the_archive_away_as_it_reads_the_file() {
    let tmp = Temp::new("park-at-open");
    let path = tmp.file();
    let (mb, inbox, twin) = archived(40, 8);
    save(&path, &mb).unwrap();
    clear_cache();
    let as_read = open_for_headless(&path, &OpenProgress::default()).unwrap().mailbox;
    assert!(as_read.parked.is_empty(), "only a window puts anything away");
    clear_cache();
    let opened = open_for_window(&path, &OpenProgress::default()).unwrap();
    assert_eq!(opened.repaired, 0);
    let mb = opened.mailbox;
    assert_eq!((mb.messages.len(), mb.parked.len()), (8, 32));
    // Each comes back as the file had it, filled in as any opening fills it.
    for (id, p) in mb.parked.iter() {
        assert_eq!(crate::parking::thaw(p).as_ref(), as_read.message(*id), "message {id} comes back as it was read");
    }
    for (id, m) in &mb.messages {
        assert_eq!(m.folder, inbox);
        assert_eq!(m.id, *id);
    }
    // Counted as before.
    let (window, read) = (Session::new(mb.clone()), Session::new(as_read.clone()));
    assert_eq!(held(&window, &[inbox, twin]), held(&read, &[inbox, twin]));
    // Nothing of what it names is taken to be in memory: a save never writes it from nothing.
    {
        let shared = shared(&path);
        let st = lock(&shared.state);
        let disk = st.disk.as_ref().unwrap();
        for id in mb.parked.ids() {
            assert!(none_held(&disk.messages.get(&id).unwrap().parts), "message {id}");
        }
    }
    // A change, saved: the file keeps every message of the archive as it was.
    let mut s = window;
    s.path = Some(path.clone());
    let changed = *s.mailbox.messages.keys().next().unwrap();
    Arc::make_mut(s.mailbox.messages.get_mut(&changed).unwrap()).subject = "Changed with the archive away".into();
    save(&path, &s.mailbox).unwrap();
    clear_cache();
    let after = whole(&path);
    let before = loaded(&path, &as_read);
    assert_eq!(after.messages.len(), 40);
    for (id, m) in &before.messages {
        if *id != changed {
            assert_eq!(after.message(*id), Some(&**m), "message {id} is kept");
        }
    }
    assert_eq!(after.message(changed).unwrap().subject, "Changed with the archive away");
    // Taken out, every message is in memory as it was read.
    assert_eq!(s.load_archive("a test"), 32);
    assert!(s.mailbox.parked.is_empty());
    assert_eq!(s.mailbox.messages.len(), 40);
}

#[test]
fn a_file_put_right_as_it_opens_has_its_archive_taken_out_again() {
    let tmp = Temp::new("park-at-open-repair");
    let path = tmp.file();
    let (mut mb, _, _) = archived(12, 2);
    mb.search_folders.push(mailcraft_model::SearchFolder { id: 0, name: "Unread".into(), query: "is:unread".into(), ..Default::default() });
    save(&path, &mb).unwrap();
    clear_cache();
    let opened = open_for_window(&path, &OpenProgress::default()).unwrap();
    assert!(opened.repaired > 0, "the search folder's id is put right");
    assert!(opened.mailbox.parked.is_empty());
    assert_eq!(opened.mailbox.messages.len(), 12);
    assert!(opened.mailbox.search_folders.iter().all(|f| f.id != 0 && !opened.mailbox.messages.contains_key(&f.id)));
}
