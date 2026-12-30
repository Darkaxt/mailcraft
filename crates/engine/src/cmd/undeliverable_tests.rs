// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An address a delivery report says doesn't exist is suggested last (#3178), and a report hides
//! nobody.

use mailcraft_model::{Address, FolderKind, Id, Message};
use mailcraft_time::{Date, DateTime};

use crate::Session;

const HOUR: i64 = 3_600;
const REX: &str = "rex@example.org";

fn now() -> i64 {
    DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0)
}

/// A mailbox with one old message from somebody else of each name asked for here ([`offered`]).
fn session() -> Session {
    let mut s = Session::at(mailcraft_model::Mailbox::with_local_account("Avery Quinn", "avery@lumen.example"), now(), 0);
    for name in ["rex", "rey", "0"] {
        put(&mut s, FolderKind::Inbox, from(&other(name), now() - 9_000 * HOUR));
    }
    s
}

/// Somebody whose address starts with `name`, never written to: after everybody who was, and
/// before an address reported as unknown.
fn other(name: &str) -> String {
    format!("{name}.other@seen.example")
}

fn put(s: &mut Session, kind: FolderKind, mut m: Message) -> Id {
    m.account = s.mailbox.accounts[0].id;
    m.folder = s.mailbox.folder_of_kind(m.account, kind).unwrap();
    let id = s.mailbox.add_message(m).unwrap();
    s.mailbox_changed();
    id
}

/// A message the owner sent, to everybody of `to`.
fn sent(s: &mut Session, message_id: &str, to: &[&str], date: i64) -> Id {
    let m = Message {
        message_id: message_id.into(),
        from: Address::new("Avery Quinn", "avery@lumen.example"),
        to: to.iter().map(|e| Address::new("", *e)).collect(),
        date,
        received: date,
        subject: "Plans".into(),
        ..Default::default()
    };
    put(s, FolderKind::Sent, m)
}

/// The recipient's part of a report: `failed` for good with `status`.
fn failed(address: &str, status: &str) -> String {
    format!("Final-Recipient: rfc822;{address}\r\nAction: failed\r\nStatus: {status}\r\nDiagnostic-Code: smtp;550 {status} not found\r\n")
}

/// A delivery report as an Exchange server writes one, read as mail is, about `original`.
fn report(original: &str, recipients: &str, at: i64) -> Message {
    let padding = "X-Padding: the original is a file of its own, too large for the mailbox file\r\n".repeat(20);
    let raw = format!(
        "From: Microsoft Outlook <MicrosoftExchange0123456789abcdef@lumen.example>\r\n\
         To: avery@lumen.example\r\n\
         Subject: Undeliverable: Plans\r\n\
         Message-ID: <report.{at}@lumen.example>\r\n\
         In-Reply-To: <{original}>\r\n\
         References: <{original}>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/report; report-type=delivery-status; boundary=\"b\"\r\n\r\n\
         --b\r\nContent-Type: text/plain; charset=us-ascii\r\n\r\n\
         Delivery has failed to these recipients.\r\n\
         --b\r\nContent-Type: message/delivery-status\r\n\r\n\
         Reporting-MTA: dns;mail.lumen.example\r\n\
         Arrival-Date: Wed, 14 Oct 2026 12:00:00 +0000\r\n\r\n\
         {recipients}\r\n\
         --b\r\nContent-Type: message/rfc822\r\n\r\n\
         {padding}Message-ID: <{original}>\r\nSubject: Plans\r\n\r\nHello\r\n\
         --b--\r\n"
    );
    let mut m = mailcraft_mime_model::parse(raw.as_bytes());
    (m.date, m.received) = (at, at);
    m
}

fn from(email: &str, at: i64) -> Message {
    Message { from: Address::new("", email), date: at, received: at, subject: "Hello".into(), ..Default::default() }
}

/// Whether `email` is suggested in the place its mail gives it, not last as one that doesn't exist.
/// It is always suggested.
fn offered(s: &Session, email: &str) -> bool {
    let name = email.split('@').next().unwrap();
    let all = super::compose::suggest(s, name, 20);
    let place = |email: &str| all.iter().position(|x| x.email == email).unwrap_or_else(|| panic!("{email} is hidden"));
    let last = place(email) == all.len() - 1;
    let before = place(email) < place(&other(name));
    assert_ne!(before, last, "last, or before those only seen in mail");
    before
}

#[test]
fn a_forged_report_hides_nobody() {
    let unknown = failed(REX, "5.1.1");
    // About a message that was never sent.
    let mut s = session();
    sent(&mut s, "one@lumen.example", &[REX], now() - 4 * HOUR);
    put(&mut s, FolderKind::Inbox, report("made-up@lumen.example", &unknown, now() - 3 * HOUR));
    assert!(offered(&s, REX));
    // About one that was sent, but not to Rex.
    sent(&mut s, "two@lumen.example", &["mallory@example.net"], now() - 4 * HOUR);
    put(&mut s, FolderKind::Inbox, report("two@lumen.example", &unknown, now() - 3 * HOUR));
    assert!(offered(&s, REX));
    // About one that only arrived, or is only being written.
    let arrived =
        Message { message_id: "three@example.net".into(), to: vec![Address::new("", REX)], ..from("mallory@example.net", now() - 4 * HOUR) };
    put(&mut s, FolderKind::Inbox, arrived.clone());
    put(&mut s, FolderKind::Drafts, Message { draft: true, ..arrived });
    put(&mut s, FolderKind::Inbox, report("three@example.net", &unknown, now() - 3 * HOUR));
    assert!(offered(&s, REX));
    // A true one, but in Junk E-mail.
    put(&mut s, FolderKind::Junk, report("one@lumen.example", &unknown, now() - 3 * HOUR));
    assert!(offered(&s, REX));
    // One said to have arrived years from now, which no later mail could ever answer.
    put(&mut s, FolderKind::Inbox, report("one@lumen.example", &unknown, now() + 3_650 * 24 * HOUR));
    assert!(offered(&s, REX));
    // Somebody else that message went to can write a report as good as a server's: that puts Rex
    // last (`offered` finds him), and only while the message is new.
    let mut s = session();
    let forge = |s: &mut Session, about: &str, at: i64| {
        put(s, FolderKind::Inbox, Message { from: Address::new("Mail Delivery", "mallory@example.net"), ..report(about, &unknown, at) });
    };
    sent(&mut s, "old@lumen.example", &[REX, "mallory@example.net"], now() - 30 * 24 * HOUR);
    forge(&mut s, "old@lumen.example", now() - HOUR);
    assert!(offered(&s, REX), "about a message of a month ago");
    sent(&mut s, "new@lumen.example", &[REX, "mallory@example.net"], now() - 4 * HOUR);
    forge(&mut s, "old@lumen.example", now() - HOUR);
    assert!(offered(&s, REX));
    forge(&mut s, "new@lumen.example", now() - HOUR);
    assert!(!offered(&s, REX));
}

proptest::proptest! {
    #[test]
    fn any_bytes_are_read_without_a_panic(bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..1200)) {
        let _ = super::undeliverable::unknown_recipients(&bytes);
    }
}
