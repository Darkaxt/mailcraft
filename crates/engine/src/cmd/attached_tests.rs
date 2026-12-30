// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The files inside an attached message (#3026): marked by `mail.get` and listed by it with
//! `index`, saved and opened by `inner`, saved all at once by `index`, and refused for anything
//! else.
//!
//! The people, hosts and files are invented.

use mailcraft_model::{Address, Attachment, Id, Mailbox, Message};
use serde_json::{Value, json};

use crate::{CmdError, Session};

/// The bytes of a PDF of Bo's plans (not a real one: only its start is a PDF's).
pub(crate) fn plans_pdf() -> Vec<u8> {
    let mut pdf = b"%PDF-1.4\n".to_vec();
    pdf.extend((0..3_000u32).map(|i| (i % 251) as u8));
    pdf
}

/// A message from Bo, as it is forwarded as an attachment: its text, then `plans.pdf`, a program
/// and a file whose name tries to leave the folder it is saved in.
pub(crate) fn forwarded(pdf: &[u8]) -> Vec<u8> {
    let encoded = mailcraft_charset::base64::STANDARD.encode(pdf);
    let lines: Vec<&str> = encoded.as_bytes().chunks(76).filter_map(|c| std::str::from_utf8(c).ok()).collect();
    format!(
        "From: Bo Brandt <bo@example.org>\r\n\
         To: Ada <ada@example.org>\r\n\
         Subject: The plans\r\n\
         Date: Tue, 3 Nov 2026 10:00:00 +0000\r\n\
         Message-ID: <plans@example.org>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"inner\"\r\n\
         \r\n\
         --inner\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         \r\n\
         The plans are attached.\r\n\
         --inner\r\n\
         Content-Type: application/pdf; name=\"plans.pdf\"\r\n\
         Content-Disposition: attachment; filename=\"plans.pdf\"\r\n\
         Content-Transfer-Encoding: base64\r\n\
         \r\n\
         {}\r\n\
         --inner\r\n\
         Content-Type: application/x-msdownload; name=\"setup.exe\"\r\n\
         Content-Disposition: attachment; filename=\"setup.exe\"\r\n\
         Content-Transfer-Encoding: base64\r\n\
         \r\n\
         TVqQAAMAAAAEAAAA\r\n\
         --inner\r\n\
         Content-Type: text/plain; name=\"notes.txt\"\r\n\
         Content-Disposition: attachment; filename=\"../../notes.txt\"\r\n\
         \r\n\
         Bring the drawings.\r\n\
         --inner--\r\n",
        lines.join("\r\n")
    )
    .into_bytes()
}

/// Ada's mailbox with one message in its Inbox: Bo's message attached (0) and a cover PDF (1).
fn session() -> (Session, Id) {
    let mut mb = Mailbox::with_local_account("Ada", "ada@example.org");
    let inbox = mb.inbox().unwrap();
    let m = Message {
        folder: inbox,
        subject: "Fw: The plans".into(),
        from: Address::new("Cy Cole", "cy@example.net"),
        to: vec![Address::new("Ada", "ada@example.org")],
        date: 1_790_000_000,
        attachments: vec![
            Attachment::new("The plans.eml", "Message/RFC822; charset=utf-8", forwarded(&plans_pdf())),
            Attachment::new("cover.pdf", "application/pdf", b"%PDF-1.4 cover".to_vec()),
        ],
        ..Default::default()
    };
    let id = mb.add_message(m).unwrap();
    (Session::new(mb), id)
}

fn data(v: &Value) -> Vec<u8> {
    crate::cmd::base64_decode(v["data"].as_str().unwrap()).unwrap()
}

/// A folder of its own under the system's temporary one, removed when the test is over.
struct Temp(std::path::PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("mailcraft-attached-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The files inside a list of their own: `mail.get` only marks an attached message, and lists
/// what is inside it when asked by `index` (benandez on #3078).
fn listed(s: &mut Session, id: Id, index: Value) -> Value {
    s.run("mail.get", &json!({"id": id, "index": index})).unwrap()
}

/// A message to attach (`message/rfc822`) of `parts` text files.
fn of_parts(n: usize, parts: usize) -> Vec<u8> {
    let mut raw = format!(
        "From: Bo Brandt <bo@example.org>\r\n\
         Subject: Batch {n}\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"b{n}\"\r\n\
         \r\n"
    )
    .into_bytes();
    for i in 0..parts {
        raw.extend_from_slice(
            format!("--b{n}\r\nContent-Type: text/plain; name=\"part-{i}.txt\"\r\nContent-Disposition: attachment; filename=\"part-{i}.txt\"\r\n\r\nPart {i}.\r\n").as_bytes(),
        );
    }
    raw.extend_from_slice(format!("--b{n}--\r\n").as_bytes());
    raw
}

/// #3139, benandez on #3078: an attached message with more parts than the reader takes is refused by
/// `mail.get` with `index`, never listed in part. Save All saves what was read and says that others
/// may be missing; one file named by its number, and the attached message whole, are saved as ever.
#[test]
fn an_attached_message_cut_short_is_refused_never_listed_in_part() {
    let mut mb = Mailbox::with_local_account("Ada", "ada@example.org");
    let inbox = mb.inbox().unwrap();
    let whole = of_parts(1, 1_200);
    // Nothing but parts nested past the limit: none of its files is reached.
    let mut deep = b"Subject: Deep\r\n".to_vec();
    for i in 0..40 {
        deep.extend_from_slice(format!("Content-Type: multipart/mixed; boundary=\"d{i}\"\r\n\r\n--d{i}\r\n").as_bytes());
    }
    deep.extend_from_slice(b"Content-Type: text/plain; name=\"a.txt\"\r\nContent-Disposition: attachment\r\n\r\nx\r\n");
    let attachments = vec![
        Attachment::new("Many.eml", "message/rfc822", whole.clone()),
        Attachment::new("Few.eml", "message/rfc822", of_parts(2, 3)),
        Attachment::new("Deep.eml", "message/rfc822", deep),
    ];
    let id = mb.add_message(Message { folder: inbox, subject: "Fw: many".into(), attachments, ..Default::default() }).unwrap();
    let mut s = Session::new(mb);
    for index in [0, 2] {
        let e = s.run("mail.get", &json!({"id": id, "index": index})).unwrap_err().to_string();
        assert!(e.contains("more parts than MailCraft reads"), "{index}: {e}");
        assert!(s.attached_files(id, index).unwrap().cut);
    }
    assert_eq!(listed(&mut s, id, json!(1))["attachments"].as_array().unwrap().len(), 3, "one read whole is listed");
    assert!(!s.attached_files(id, 1).unwrap().cut);
    // The message they are attached to was read whole, and says nothing of the kind.
    assert!(s.run("mail.get", &json!({"id": id})).unwrap().get("partsCut").is_none());
    let all = s.run("mail.saveAllAttachments", &json!({"id": id, "index": 0})).unwrap();
    assert_eq!((all["partsCut"].as_bool(), all["saved"].as_u64().is_some_and(|n| n > 900 && n < 1_200)), (Some(true), true));
    let few = s.run("mail.saveAllAttachments", &json!({"id": id, "index": 1})).unwrap();
    assert_eq!((few.get("partsCut"), few["saved"].as_u64()), (None, Some(3)));
    let none = s.run("mail.saveAllAttachments", &json!({"id": id, "index": 2})).unwrap_err().to_string();
    assert!(none.contains("may be missing") && !none.contains("no files"), "{none}");
    let one = s.run("mail.saveAttachment", &json!({"id": id, "index": 0, "inner": 5})).unwrap();
    assert_eq!((one["name"].as_str(), data(&one)), (Some("part-5.txt"), b"Part 5.".to_vec()));
    assert_eq!(data(&s.run("mail.saveAttachment", &json!({"id": id, "index": 0})).unwrap()), whole);
}

#[test]
fn a_file_inside_is_saved_by_its_number_under_a_safe_name() {
    let (mut s, id) = session();
    let saved = s.run("mail.saveAttachment", &json!({"id": id, "index": 0, "inner": 0})).unwrap();
    assert_eq!((saved["name"].as_str(), data(&saved)), (Some("plans.pdf"), plans_pdf()));
    // The answer names the file it is, for an agent's bridge to check (CodeRabbit on #3078).
    assert_eq!(saved["inner"], 0);
    // The name the sender wrote doesn't leave the folder.
    let notes = s.run("mail.saveAttachment", &json!({"id": id, "index": 0, "inner": 2})).unwrap();
    assert_eq!((notes["name"].as_str(), data(&notes)), (Some("notes.txt"), b"Bring the drawings.".to_vec()));
    let tmp = Temp::new("one");
    let path = tmp.0.join("plans.pdf");
    let written = s.run("mail.saveAttachment", &json!({"id": id, "index": 0, "inner": 0, "path": path})).unwrap();
    assert_eq!(written["inner"], 0);
    assert_eq!(std::fs::read(&path).unwrap(), plans_pdf());
    // Without `inner`, the attached message is saved whole, as before.
    let whole = s.run("mail.saveAttachment", &json!({"id": id, "index": 0})).unwrap();
    assert_eq!(data(&whole), forwarded(&plans_pdf()));
    assert!(whole.get("inner").is_none());
}

#[test]
fn anything_but_a_file_inside_an_attached_message_is_refused() {
    let (mut s, id) = session();
    let refused = |s: &mut Session, command: &str, params: Value| s.run(command, &params).is_err();
    // A PDF has nothing inside it.
    assert!(refused(&mut s, "mail.saveAttachment", json!({"id": id, "index": 1, "inner": 0})));
    assert!(refused(&mut s, "mail.saveAllAttachments", json!({"id": id, "index": 1})));
    assert!(s.attached_files(id, 1).unwrap_err().to_string().contains("isn't an attached message"));
    // No such file inside, nor such attachment.
    assert!(refused(&mut s, "mail.saveAttachment", json!({"id": id, "index": 0, "inner": 3})));
    assert!(refused(&mut s, "mail.openAttachment", json!({"id": id, "index": 0, "inner": 3})));
    assert!(refused(&mut s, "mail.saveAttachment", json!({"id": id, "index": 2, "inner": 0})));
    assert!(refused(&mut s, "mail.saveAllAttachments", json!({"id": id, "index": 2})));
    // `inner` and `index` that aren't whole numbers are refused, never taken for the message.
    for junk in [json!(null), json!("0"), json!(-1), json!(0.5), json!([0]), json!(true)] {
        let e = s.run("mail.saveAttachment", &json!({"id": id, "index": 0, "inner": junk})).unwrap_err();
        assert!(matches!(e, CmdError::Params(_)), "{junk}: {e}");
        assert!(refused(&mut s, "mail.openAttachment", json!({"id": id, "index": 0, "inner": junk})), "{junk}");
        assert!(refused(&mut s, "mail.saveAllAttachments", json!({"id": id, "index": junk})), "{junk}");
    }
}

/// Review of #3078: an attached message larger than MAX_ATTACHED_MESSAGE is marked, its list is
/// refused, never given as having no files, and nothing inside it is saved.
#[test]
fn an_attached_message_too_large_to_read_is_refused_never_listed_as_empty() {
    let (mut s, id) = session();
    let big = vec![b'a'; crate::cmd::mail::attached::MAX_ATTACHED_MESSAGE + 1];
    s.mailbox.message_mut(id).unwrap().attachments[0] = Attachment::new("big.eml", "message/rfc822", big);
    let got = s.run("mail.get", &json!({"id": id})).unwrap();
    assert_eq!(got["attachments"][0]["attachedMessage"], true);
    let e = s.run("mail.get", &json!({"id": id, "index": 0})).unwrap_err();
    assert!(e.to_string().contains("larger than 64 MB"), "{e}");
    let err = s.run("mail.saveAttachment", &json!({"id": id, "index": 0, "inner": 0})).unwrap_err();
    assert!(err.to_string().contains("larger than 64 MB"), "{err}");
}
