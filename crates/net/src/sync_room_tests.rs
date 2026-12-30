// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a run brings to a device that can't hold a whole mailbox (#2804): no more than the device
//! has room for, the Inbox and the newest mail first, every folder something, and nothing twice.

use std::sync::atomic::{AtomicBool, Ordering};

use mailcraft_model::device_limits::DeviceRoom;
use mailcraft_model::sync::{FolderState, SyncRequest, SyncResult};
use mailcraft_model::{Account, AccountKind, FolderKind, Security, Server};

use crate::fake::{Fake, FakeImap, FakeMailbox, FakeMessage, ImapWorld};

const PASSWORD: &str = "hunter2";

fn eml(subject: &str, more: &str) -> String {
    format!("From: Bob <bob@example.org>\r\nTo: ada@example.org{more}\r\nSubject: {subject}\r\n\r\nHello.\r\n")
}

fn mailbox(raw: &str, count: u32) -> FakeMailbox {
    FakeMailbox::new(raw, "", 11, (1..=count).map(|uid| FakeMessage::new(uid, "", eml(&format!("{raw} {uid}"), ""))).collect())
}

fn server(mailboxes: Vec<FakeMailbox>) -> FakeImap {
    Fake::imap(ImapWorld { user: "ada".into(), password: PASSWORD.into(), mailboxes, ..Default::default() })
}

/// The mailbox as a device has it: what each run brought is taken in piece by piece.
struct Device {
    request: SyncRequest,
    /// What the last complete reading of each folder said isn't here, and of that what is to come.
    not_here: std::collections::HashMap<String, (u32, u32)>,
}

impl Device {
    fn new(imap: &FakeImap, free: u64, most: u64) -> Device {
        let account = Account {
            id: 7,
            email: "ada@example.org".into(),
            kind: AccountKind::Imap,
            username: "ada".into(),
            incoming: Some(Server { host: "127.0.0.1".into(), port: imap.port, security: Security::None }),
            ..Default::default()
        };
        let folders = FolderKind::STANDARD.iter().zip(100..).map(|(kind, id)| FolderState { id, kind: *kind, ..Default::default() }).collect();
        let device = Some(DeviceRoom { free, most });
        Device {
            request: SyncRequest { account, password: PASSWORD.into(), folders, device, max_per_folder: 500, ..Default::default() },
            not_here: Default::default(),
        }
    }

    fn room(&mut self, free: u64, most: u64) {
        self.request.device = Some(DeviceRoom { free, most });
    }

    fn state(&mut self, remote: &str, kind: FolderKind) -> &mut FolderState {
        let folders = &mut self.request.folders;
        let at = folders.iter().position(|f| f.remote == remote || (f.remote.is_empty() && f.kind == kind && kind != FolderKind::Custom));
        let at = at.unwrap_or_else(|| {
            folders.push(FolderState { id: 200 + folders.len() as u64, kind, ..Default::default() });
            folders.len() - 1
        });
        folders[at].remote = remote.into();
        &mut folders[at]
    }

    fn take(&mut self, piece: &SyncResult) -> usize {
        for f in &piece.listed {
            self.state(&f.remote, f.kind);
        }
        for d in &piece.folders {
            let s = self.state(&d.remote, d.kind);
            s.uid_validity = d.uid_validity;
            s.uid_seen = s.uid_seen.max(d.uid_seen);
            if d.uid_from != 0 {
                s.uid_from = d.uid_from;
            }
            if let Some(gaps) = &d.uid_gaps {
                s.uid_gaps.clone_from(gaps);
            }
            s.not_opened = false;
            if d.complete {
                s.status = d.status;
                self.not_here.insert(d.remote.clone(), d.not_here.unwrap());
                let s = self.state(&d.remote, d.kind);
                s.older_there = d.not_here.unwrap().1;
            }
            let s = self.state(&d.remote, d.kind);
            for m in &d.new {
                assert!(!s.known_uids.contains(&m.uid), "{} {} came twice", d.remote, m.uid);
                s.known_uids.push(m.uid);
            }
        }
        for remote in &piece.not_opened {
            self.state(remote, FolderKind::Custom).not_opened = true;
        }
        piece.new_count()
    }

    /// The mail before the newest `keep` left the device, as a trim does it.
    fn trim(&mut self, remote: &str, keep: usize) {
        let known = &mut self.state(remote, FolderKind::Inbox).known_uids;
        known.sort_unstable();
        known.drain(..known.len() - keep);
    }

    /// One run to its end: how many messages came.
    fn run(&mut self) -> usize {
        let result = crate::sync(&self.request);
        assert_eq!(result.errors, Vec::<String>::new());
        self.take(&result)
    }

    fn have(&self, remote: &str) -> Vec<u32> {
        let mut uids = self.request.folders.iter().find(|f| f.remote == remote).map(|f| f.known_uids.clone()).unwrap_or_default();
        uids.sort_unstable();
        uids
    }
}

#[test]
fn new_mail_past_the_room_waits_for_the_next_run_and_is_not_lost() {
    let imap = server(vec![mailbox("INBOX", 5), mailbox("Lists", 10)]);
    let mut device = Device::new(&imap, 1_000, 1_500);
    device.run();
    assert_eq!(device.have("Lists").len(), 10);
    let flood = (11..=70).map(|uid| FakeMessage::new(uid, "", eml(&format!("L{uid}"), "")));
    imap.world().mailboxes[1].messages.extend(flood);
    device.room(0, 25);
    assert_eq!(device.run(), 25);
    assert_eq!(device.have("Lists").last(), Some(&70), "the newest first");
    assert_eq!((device.run(), device.run(), device.run()), (25, 10, 0));
    assert_eq!(device.have("Lists"), (1..=70).collect::<Vec<u32>>());
}

/// A run that is cut off (the app was killed): what came is kept, and the next goes on below it.
#[test]
fn a_run_cut_off_goes_on_where_it_was() {
    let imap = server(vec![mailbox("INBOX", 300)]);
    let mut device = Device::new(&imap, 200, 240);
    let cancel = AtomicBool::new(false);
    let mut pieces = Vec::new();
    crate::sync_with(&device.request, &cancel, &mut |piece| {
        pieces.push(piece);
        if pieces.iter().map(SyncResult::new_count).sum::<usize>() >= 50 {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    // The last pieces never got there.
    let mut first = 0;
    for piece in &pieces {
        first += device.take(piece);
        if first >= 50 {
            break;
        }
    }
    assert!((50..120).contains(&first), "{first}");
    device.room(200 - first as u64, 240 - first as u64);
    let second = device.run();
    assert!(second > 0);
    assert_eq!(device.have("INBOX"), (301 - (first + second) as u32..=300).collect::<Vec<u32>>(), "no hole, nothing twice");
}

/// Second review: a folder the server lists but never lets be read keeps the older mail of the
/// folders before it away for good.
#[test]
fn r2_older_mail_comes_though_a_folder_can_never_be_read() {
    let imap = server(vec![mailbox("INBOX", 5), mailbox("Aaa", 300), mailbox("Zzz", 3)]);
    imap.world().mailboxes[2].refuse_open = true;
    let mut device = Device::new(&imap, 200, 240);
    for _ in 0..5 {
        let result = crate::sync(&device.request);
        device.take(&result);
        device.room(1_000, 1_500);
    }
    assert_eq!(device.have("Aaa").len(), 300);
}
