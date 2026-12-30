// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Whole-message tests: what is written reads back, and nothing that is read can panic.

use std::sync::Arc;

use crate::{Address, Attachment, Body, FlagStatus, Importance, Message};
use proptest::prelude::*;

use crate::{WriteOptions, parse, parse_mbox, write, write_mbox};

fn a(name: &str, email: &str) -> Address {
    Address { name: name.into(), email: email.into() }
}

fn file(name: &str, mime: &str, data: &[u8]) -> Attachment {
    Attachment { name: name.into(), mime: mime.into(), content_id: String::new(), inline: false, data: Arc::new(data.to_vec()) }
}

/// What `parse(write(m))` must give: everything the format carries, the rest at its default.
///
/// The few things that are not carried byte for byte: line ends in the body become `\n`, a byte
/// order mark at the start of a body goes, a blank text next to HTML is made from the HTML, inline
/// attachments come before the others when there is HTML, and Bcc is only there when asked for.
fn expected(m: &Message, opts: &WriteOptions) -> Message {
    let lines = |s: &str| s.replace("\r\n", "\n").replace('\r', "\n").trim_start_matches('\u{feff}').to_string();
    let html = m.body.html.as_deref().map(lines);
    let text = lines(&m.body.text);
    let text = match &html {
        Some(html) if text.trim().is_empty() => mailcraft_html::to_text(html),
        _ => text,
    };
    let mut attachments = m.attachments.clone();
    if html.is_some() {
        attachments.sort_by_key(|a| !a.inline);
    }
    // What the HTML hides, with the alt text of a picture the pane draws.
    let hidden_text = html.as_deref().map(|h| mailcraft_html::text_and_hidden(h).1).unwrap_or_default();
    Message {
        hidden_text,
        message_id: m.message_id.clone(),
        in_reply_to: m.in_reply_to.clone(),
        references: m.references.clone(),
        from: m.from.clone(),
        reply_to: m.reply_to.clone(),
        to: m.to.clone(),
        cc: m.cc.clone(),
        bcc: if opts.include_bcc { m.bcc.clone() } else { Vec::new() },
        subject: m.subject.clone(),
        date: m.date,
        body: Body { text, html },
        attachments,
        read: m.read,
        flag: m.flag,
        importance: m.importance,
        categories: m.categories.clone(),
        answered: m.answered,
        headers: m.headers.clone(),
        ..Message::default()
    }
}

/// `m` without the lines of its header read into it ([`Message::read_header`]): those a writer
/// writes (its Date, its MIME-Version, its own boundary) are its, not the message's.
fn unread(m: Message) -> Message {
    Message { read_header: String::new(), ..m }
}

/// Write, read back, and compare with what must come back.
fn round_trip(m: &Message) {
    for opts in [WriteOptions::default(), WriteOptions { include_bcc: true, offset_minutes: -330 }] {
        let bytes = write(m, &opts);
        assert_eq!(unread(parse(&bytes)), expected(m, &opts), "{}", String::from_utf8_lossy(&bytes));
        assert_eq!(write(m, &opts), bytes, "writing is deterministic");
        check_wire_format(&bytes);
    }
}

/// What every written message must look like on the wire.
fn check_wire_format(bytes: &[u8]) {
    let mut previous = 0u8;
    for &b in bytes {
        assert!(b != b'\n' || previous == b'\r', "a bare LF");
        assert!(previous != b'\r' || b == b'\n', "a bare CR");
        previous = b;
    }
    assert!(bytes.ends_with(b"\r\n"));
    let head_end = bytes.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = std::str::from_utf8(&bytes[..head_end]).unwrap();
    for line in head.split("\r\n") {
        assert!(line.len() <= 998, "a header line of {} bytes", line.len());
        assert!(line.starts_with([' ', '\t']) || line.split_once(':').is_some_and(|(name, _)| !name.is_empty() && !name.contains(' ')), "{line}");
    }
    for line in bytes.split(|b| *b == b'\n') {
        assert!(line.len() <= 1000, "a line of {} bytes", line.len());
    }
}

fn base() -> Message {
    Message {
        message_id: "abc.123@example.org".into(),
        from: a("Ada Lovelace", "ada@example.org"),
        to: vec![a("Bob", "bob@example.org")],
        subject: "Lunch on Friday?".into(),
        date: 1_057_049_557,
        body: Body { text: "Hello Bob,\n\nLunch on Friday?\n\nAda".into(), html: None },
        ..Message::default()
    }
}

#[test]
fn a_plain_message_round_trips() {
    round_trip(&base());
    round_trip(&Message::default());
    let mut m = base();
    m.in_reply_to = "parent.1@example.org".into();
    m.references = vec!["root.0@example.org".into(), "parent.1@example.org".into()];
    m.cc = vec![a("Hopper, Grace", "grace@example.org"), a("", "carol@example.org")];
    m.bcc = vec![a("Secret \"S\" Person", "secret@example.org")];
    m.reply_to = vec![a("Replies", "replies@example.org")];
    m.read = true;
    m.answered = true;
    m.flag = FlagStatus::Flagged;
    m.importance = Importance::High;
    m.categories = vec!["Work".into(), "Blue, dark".into(), "Été".into()];
    m.headers = vec![
        ("X-Mailer".into(), "Synthetic 1.0".into()),
        ("List-Id".into(), "Example list <list.example.org>".into()),
        ("Comments".into(), "ünïcode value".into()),
        ("X-Note".into(), "=?not decoded?=".into()),
    ];
    round_trip(&m);
    m.flag = FlagStatus::Complete;
    m.importance = Importance::Low;
    round_trip(&m);
}

#[test]
fn attachments_round_trip() {
    let mut m = base();
    let big: Vec<u8> = (0..5000u32).map(|i| (i * 7 % 256) as u8).collect();
    m.attachments = vec![
        file("report.pdf", "application/pdf", b"%PDF-1.4\n%synthetic\n"),
        file("résumé — «final» €.pdf", "application/pdf", &big),
        file("a \"quoted\" name; with\\specials.txt", "text/plain", b"From the top\r\n--not-a-boundary\r\n"),
        file("=?UTF-8?Q?looks_encoded?=.bin", "application/octet-stream", &[0, 255, 0, 255]),
        file(&"long-name-".repeat(30), "application/zip", b"PK\x03\x04"),
        file(&"ü".repeat(120), "image/jpeg", b"\xff\xd8\xff"),
        file("empty.dat", "application/x-empty", b""),
        file("invite.ics", "text/calendar", b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n"),
        file("page.html", "text/html", b"<p>an attached page</p>"),
        file(" spaced .txt ", "text/plain", b"x"),
    ];
    round_trip(&m);
    m.body.html = Some("<p>See the files.</p>".into());
    round_trip(&m);
}

#[test]
fn an_attached_message_round_trips() {
    let inner = write(
        &Message { subject: "Inner".into(), body: Body { text: "From inside\nline two".into(), html: Some("<p>inside</p>".into()) }, ..base() },
        &WriteOptions::default(),
    );
    let mut m = base();
    m.subject = "Fwd: Inner".into();
    m.attachments = vec![
        file("inner.eml", "message/rfc822", &inner),
        file("unix.eml", "message/rfc822", b"Subject: bare\n\nlf only\n"),
        file("eight.eml", "message/rfc822", "Subject: é\r\n\r\nü".as_bytes()),
    ];
    let bytes = write(&m, &WriteOptions::default());
    let back = parse(&bytes);
    assert_eq!(back.subject, "Fwd: Inner");
    assert_eq!(back.body.text, m.body.text);
    assert_eq!(parse(&back.attachments[0].data).subject, "Inner");
    round_trip(&m);
    // The same through an mbox, where the inner `From ` line is quoted and unquoted.
    let mbox = write_mbox(&[&m], &WriteOptions::default());
    assert_eq!(parse_mbox(&mbox).into_iter().map(unread).collect::<Vec<_>>(), [expected(&m, &WriteOptions::default())]);
}

#[test]
fn a_foreign_message_survives_reading_writing_and_reading() {
    let eml = [
        "Received: from mail.example.org by mx.example.org; Tue, 1 Jul 2003 10:52:40 +0200",
        "Date: Tue, 1 Jul 2003 10:52:37 +0200",
        "From: =?ISO-8859-1?Q?Andr=E9_Dupont?= <andre@example.org>",
        "To: Team: ada@example.org, \"Hopper, Grace\" <grace@example.org>;",
        "Subject: =?UTF-8?B?UsOpdW5pb24gZGUgbHVuZGk=?=",
        "Message-ID: <m1@example.org>",
        "X-Priority: 1 (Highest)",
        "Keywords: Projet, Urgent",
        "Status: RO",
        "MIME-Version: 1.0",
        "Content-Type: multipart/mixed; boundary=\"outer\"",
        "",
        "--outer",
        "Content-Type: multipart/alternative; boundary=\"alt\"",
        "",
        "--alt",
        "Content-Type: text/plain; charset=iso-8859-1",
        "Content-Transfer-Encoding: quoted-printable",
        "",
        "La r=E9union est =E0 10h.",
        "--alt",
        "Content-Type: text/html; charset=iso-8859-1",
        "Content-Transfer-Encoding: quoted-printable",
        "",
        "<p>La r=E9union est =E0 <b>10h</b>.</p>",
        "--alt--",
        "--outer",
        "Content-Type: application/pdf",
        "Content-Disposition: attachment; filename*=iso-8859-1''ordre%20du%20jour%20%E9t%E9.pdf",
        "Content-Transfer-Encoding: base64",
        "",
        "JVBERi0xLjQK",
        "--outer--",
        "",
    ]
    .join("\r\n");
    let first = parse(eml.as_bytes());
    assert_eq!(first.from, a("André Dupont", "andre@example.org"));
    assert_eq!(first.to, [a("", "ada@example.org"), a("Hopper, Grace", "grace@example.org")]);
    assert_eq!(first.subject, "Réunion de lundi");
    assert_eq!(first.body.text, "La réunion est à 10h.");
    assert_eq!(first.body.html.as_deref(), Some("<p>La réunion est à <b>10h</b>.</p>"));
    assert_eq!(first.attachments[0].name, "ordre du jour été.pdf");
    assert_eq!((first.importance, first.read, first.categories.len(), first.headers.len()), (Importance::High, true, 2, 1));
    let opts = WriteOptions { include_bcc: true, offset_minutes: 120 };
    let second = parse(&write(&first, &opts));
    assert_eq!(unread(second), unread(first));
}

#[test]
fn large_and_hostile_input_is_read_quickly() {
    // Megabytes of lines, of header-like lines, of delimiters and of nesting.
    let _ = parse(&b"just a line of text\r\n".repeat(100_000));
    let _ = parse(&b"X-Header: value\r\n".repeat(100_000));
    let _ = parse(&b" continuation\r\n".repeat(100_000));
    let mut m = b"Content-Type: multipart/mixed; boundary=b\r\n\r\n".to_vec();
    m.extend(b"--b\r\n".repeat(200_000));
    let _ = parse(&m);
    let mut m = b"Content-Type: multipart/mixed; boundary=b\r\n\r\n".to_vec();
    m.extend(b"--b\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n".repeat(20_000));
    let _ = parse(&m);
    let mut m = b"To: ".to_vec();
    m.extend(b"a@example.org,".repeat(50_000));
    assert_eq!(parse(&m).to.len(), crate::MAX_RECIPIENTS);
    let mut m = b"Cc: ".to_vec();
    m.extend(b"\"a\" <a@example.org>, (c) ".repeat(50_000));
    assert!(parse(&m).cc.len() > 1_000);
    let mut m = b"Subject: ".to_vec();
    m.extend(b"=?UTF-8?Q?a?= =?x".repeat(50_000));
    let _ = parse(&m);
    let mut m = b"Content-Type: text/html\r\n\r\n".to_vec();
    m.extend(b"<div><table><tr><td><blockquote>".repeat(50_000));
    let _ = parse(&m);
    let mut m = b"Content-Transfer-Encoding: quoted-printable\r\n\r\n".to_vec();
    m.extend(b"= \t".repeat(200_000));
    let _ = parse(&m);
    let _ = parse_mbox(&b"From \r\n".repeat(100_000));
    let _ = parse_mbox(&b">From x 12:34\r\n\r\nFrom y 12:34\r\n".repeat(30_000));
    let _ = crate::count_mbox(&b"From \r\n".repeat(100_000));
}

// ---- generators ----

/// Text for a header: anything but the three characters the writer removes.
fn header_text() -> impl Strategy<Value = String> {
    prop_oneof![any::<String>(), "[ -~]{0,40}", "[a-c =?,;:<>\"\\\\()@.]{0,24}", "\\PC{0,30}"].prop_map(|s| s.replace(['\r', '\n', '\0'], ""))
}

fn email() -> impl Strategy<Value = String> {
    "[a-z0-9]{1,8}(\\.[a-z0-9]{1,5})?@[a-z0-9]{1,8}\\.example\\.org"
}

fn address() -> impl Strategy<Value = Address> {
    (header_text(), email()).prop_map(|(name, email)| Address::new(name, email))
}

fn addresses() -> impl Strategy<Value = Vec<Address>> {
    proptest::collection::vec(address(), 0..3)
}

fn id() -> impl Strategy<Value = String> {
    "[a-z0-9.$_-]{1,16}@[a-z]{1,8}\\.example\\.org"
}

fn body_text() -> impl Strategy<Value = String> {
    prop_oneof![any::<String>(), "[ -~\n]{0,200}", "(From |--|\\.|=|>| |\t|\r\n|\n|\r|x|é){0,60}", Just(String::new()), "\\PC{0,80}"]
}

fn attachment() -> impl Strategy<Value = Attachment> {
    let name = prop_oneof![header_text(), "[a-z]{1,8}\\.(pdf|txt|png)", "[a-zé \"\\\\;=?*'%]{1,24}"].prop_filter("a name", |n| !n.is_empty());
    let mime = proptest::sample::select(vec![
        "application/pdf",
        "image/png",
        "text/plain",
        "text/html",
        "text/calendar",
        "text/x-thing",
        "message/rfc822",
        "application/octet-stream",
        "application/x-custom+zip",
    ]);
    let content_id = prop_oneof![Just(String::new()), "[a-z0-9.]{1,10}@example\\.org"];
    let data = prop_oneof![
        proptest::collection::vec(any::<u8>(), 0..200),
        "([ -~é]{0,60}\r\n){0,4}[ -~]{0,20}".prop_map(String::into_bytes),
        "(From |--=_mc_|--|\r\n|\n|x){0,30}".prop_map(String::into_bytes),
    ];
    (name, mime, content_id, any::<bool>(), data).prop_map(|(name, mime, content_id, inline, data)| Attachment {
        name,
        mime: mime.to_string(),
        content_id,
        inline,
        data: Arc::new(data),
    })
}

fn message() -> impl Strategy<Value = Message> {
    let people = (prop_oneof![address(), Just(Address::default())], addresses(), addresses(), addresses(), addresses());
    let ids = (prop_oneof![id(), Just(String::new())], prop_oneof![id(), Just(String::new())], proptest::collection::vec(id(), 0..4));
    let content = (
        body_text(),
        proptest::option::of(prop_oneof![body_text(), "(<p>|</p>|<b>|<br>|[a-z ]{1,8}|&amp;|\n){0,20}"]),
        proptest::collection::vec(attachment(), 0..4),
    );
    let state = (
        any::<bool>(),
        any::<bool>(),
        proptest::sample::select(vec![FlagStatus::None, FlagStatus::Flagged, FlagStatus::Complete]),
        proptest::sample::select(vec![Importance::Low, Importance::Normal, Importance::High]),
        proptest::collection::vec(header_text().prop_filter("a category", |c| !c.is_empty()), 0..3),
        // Unstructured text comes back whatever it is; another field as it was written, which
        // printable ASCII is (`has_words`).
        proptest::collection::vec(
            prop_oneof![("Comments|Organization|Thread-Topic", header_text()), ("X-Test-[A-Za-z0-9]{1,8}", "([!-~]([ -~]{0,38}[!-~])?)?"),],
            0..3,
        ),
    );
    (people, ids, header_text(), -2_000_000_000i64..4_000_000_000i64, content, state).prop_map(
        |(
            (from, to, cc, bcc, reply_to),
            (message_id, in_reply_to, references),
            subject,
            date,
            (text, html, attachments),
            (read, answered, flag, importance, categories, headers),
        )| Message {
            message_id,
            in_reply_to,
            references,
            from,
            reply_to,
            to,
            cc,
            bcc,
            subject,
            date,
            body: Body { text, html },
            hidden_text: String::new(),
            attachments,
            read,
            flag,
            importance,
            read_receipt: false,
            reaction: false,
            categories,
            answered,
            headers,
            read_header: "X-Priority: 9 (not carried)\n".into(),
            read_header_cut: false,
            fresh_stamps: false,
            results_end_dropped: false,
            results_aside_end_dropped: false,
            draft: true,
            headers_cut: false,
            parts_cut: false,
            original: None,
        },
    )
}

fn options() -> impl Strategy<Value = WriteOptions> {
    (any::<bool>(), -720i32..=840).prop_map(|(include_bcc, offset_minutes)| WriteOptions { include_bcc, offset_minutes })
}

/// Damage bytes: overwrite, insert, delete, cut, or repeat a stretch.
fn mutate(mut bytes: Vec<u8>, edits: &[(usize, u8, u8)]) -> Vec<u8> {
    for &(at, kind, value) in edits {
        if bytes.is_empty() {
            break;
        }
        let i = at % bytes.len();
        match kind % 5 {
            0 => bytes[i] = value,
            1 => bytes.insert(i, value),
            2 => {
                bytes.remove(i);
            }
            3 => bytes.truncate(i),
            _ => {
                let chunk = bytes[i..(i + usize::from(value)).min(bytes.len())].to_vec();
                bytes.splice(i..i, chunk);
            }
        }
    }
    bytes
}

proptest! {
    #[test]
    fn any_message_reads_back_as_written(m in message(), opts in options()) {
        let bytes = write(&m, &opts);
        let mut back = parse(&bytes);
        let want = expected(&m, &opts);
        // The lines read into it are the writer's (its Date, its MIME-Version), never what the
        // message kept of the header it came with.
        prop_assert!(back.read_header.contains("MIME-Version: 1.0") && !back.read_header.contains("not carried"));
        back.read_header.clear();
        // The fields one by one first, for a readable failure.
        prop_assert_eq!(&back.from, &want.from);
        prop_assert_eq!(&back.to, &want.to);
        prop_assert_eq!(&back.cc, &want.cc);
        prop_assert_eq!(&back.bcc, &want.bcc);
        prop_assert_eq!(&back.reply_to, &want.reply_to);
        prop_assert_eq!(&back.subject, &want.subject);
        prop_assert_eq!(back.date, want.date);
        prop_assert_eq!(&back.message_id, &want.message_id);
        prop_assert_eq!(&back.in_reply_to, &want.in_reply_to);
        prop_assert_eq!(&back.references, &want.references);
        prop_assert_eq!(&back.body.text, &want.body.text);
        prop_assert_eq!(&back.body.html, &want.body.html);
        prop_assert_eq!(back.attachments.len(), want.attachments.len());
        for (got, want) in back.attachments.iter().zip(&want.attachments) {
            prop_assert_eq!((&got.name, &got.mime, &got.content_id, got.inline), (&want.name, &want.mime, &want.content_id, want.inline));
            prop_assert_eq!(&got.data, &want.data);
        }
        prop_assert_eq!((back.importance, back.read, back.flag, back.answered), (want.importance, want.read, want.flag, want.answered));
        prop_assert_eq!(&back.categories, &want.categories);
        prop_assert_eq!(&back.headers, &want.headers);
        prop_assert_eq!(back, want);
    }

    #[test]
    fn any_bytes_parse(data in proptest::collection::vec(any::<u8>(), 0..4096)) {
        let m = parse(&data);
        prop_assert!(m.original.is_none());
        let _ = parse_mbox(&data);
    }

    #[test]
    fn a_damaged_message_parses(m in message(), edits in proptest::collection::vec((any::<usize>(), any::<u8>(), any::<u8>()), 1..8)) {
        let bytes = mutate(write(&m, &WriteOptions { include_bcc: true, offset_minutes: 0 }), &edits);
        let back = parse(&bytes);
        // What comes back can be written and read again.
        let _ = parse(&write(&back, &WriteOptions::default()));
        let _ = parse_mbox(&bytes);
    }
}

// ---- caps on lists and header bytes ----

#[test]
fn recipients_and_categories_are_capped_across_the_message() {
    let line = format!("To: {}\r\n", (0..10_000).map(|i| format!("u{i}@example.org")).collect::<Vec<_>>().join(", "));
    let keywords = format!("Keywords: {}\r\n", (0..10_000).map(|i| format!("k{i}")).collect::<Vec<_>>().join(","));
    let mut raw = String::new();
    for _ in 0..10 {
        raw.push_str(&line);
        raw.push_str(&keywords);
    }
    raw.push_str("Cc: c@example.org\r\nReply-To: ");
    raw.push_str(&(0..5000).map(|i| format!("r{i}@example.org")).collect::<Vec<_>>().join(", "));
    raw.push_str("\r\n\r\nbody\r\n");
    let t = std::time::Instant::now();
    let m = parse(raw.as_bytes());
    assert!(t.elapsed().as_secs() < 1, "{:?}", t.elapsed());
    assert_eq!(m.to.len() + m.cc.len() + m.bcc.len(), crate::MAX_RECIPIENTS);
    assert_eq!(m.categories.len(), crate::MAX_CATEGORIES);
    assert_eq!(m.reply_to.len(), crate::MAX_RECIPIENTS);
}

#[test]
fn a_header_block_keeps_a_bounded_number_of_bytes() {
    let mut raw = Vec::new();
    for i in 0..100 {
        raw.extend_from_slice(format!("X-F{i}: ").as_bytes());
        raw.extend_from_slice(&b"a".repeat(100_000));
        raw.extend_from_slice(b"\r\n");
    }
    raw.extend_from_slice(b"\r\nbody");
    let (headers, body) = crate::header::split(&raw, true);
    assert!(headers.0.iter().map(|f| f.name.len() + f.value.len()).sum::<usize>() <= 4 * 1024 * 1024);
    assert!(!headers.0.is_empty() && headers.0.len() < 100);
    assert_eq!(body, b"body");
}

/// A sender who pads a message with headers can't push Exchange's own stamp of where it came from
/// out of what is kept, and a flood of stamps is itself capped.
#[test]
fn exchange_stamps_are_kept_past_the_header_cap() {
    use crate::{AUTH_AS, MAX_AUTH_AS};
    let stamps = |m: &Message| m.headers.iter().filter(|(n, _)| n.eq_ignore_ascii_case(AUTH_AS)).map(|(_, v)| v.clone()).collect::<Vec<_>>();
    let padded = format!(
        "{}{AUTH_AS}: Internal\r\n{}x-ms-exchange-organization-authas: Anonymous\r\n\r\n",
        "X-Pad: 1\r\n".repeat(150),
        "X-Pad: 1\r\n".repeat(150)
    );
    assert_eq!(stamps(&parse(padded.as_bytes())), ["Internal", "Anonymous"]);
    // Read here, so believed (#781): a stamp saved by a build from before is not.
    assert!(parse(padded.as_bytes()).fresh_stamps);
    let flood = format!("{AUTH_AS}: Internal\r\n").repeat(MAX_AUTH_AS + 10);
    assert_eq!(stamps(&parse(flood.as_bytes())).len(), MAX_AUTH_AS);
    // Past the cap on header fields too.
    let padded = format!("{AUTH_AS}: Internal\r\n{}{AUTH_AS}: Anonymous\r\n\r\n", "X-Pad: 1\r\n".repeat(2_500));
    assert_eq!(stamps(&parse(padded.as_bytes())), ["Internal", "Anonymous"]);
    // Past the cap on header bytes too.
    let padded = format!("{AUTH_AS}: Internal\r\n{}{AUTH_AS}: Anonymous\r\n\r\n", format!("X-Pad: {}\r\n", "p".repeat(250_000)).repeat(20));
    assert_eq!(stamps(&parse(padded.as_bytes())), ["Internal", "Anonymous"]);
    // A long value is cut, and never cut down to `Internal`.
    let long = format!("{AUTH_AS}: Internal{}x\r\n\r\n", " ".repeat(10_000));
    let cut = stamps(&parse(long.as_bytes()));
    assert_eq!(cut[0].chars().count(), 65);
    assert_ne!(cut[0].trim(), "Internal");
}

/// #2424: a `From ` or `.` that a soft line break puts at the start of a line is encoded too,
/// so an mbox hop's `>From` quoting can't change signed text.
#[test]
fn qp_line_start_after_a_soft_break_is_encoded() {
    for lead in [&b"From you"[..], b".\n"] {
        // 75 characters fill the line, so the soft break puts `lead` at column 0.
        let mut text = vec![b'a'; 75];
        text.extend_from_slice(lead);
        let out = crate::transfer::qp_encode(&text);
        let rest = out.split(|&b| b == b'\n').nth(1).unwrap_or_default();
        assert!(rest.first().is_some_and(|&b| b == b'='), "{}", String::from_utf8_lossy(&out));
        let back = String::from_utf8_lossy(&crate::transfer::qp_decode(&out)).replace("\r\n", "\n");
        assert_eq!(back.as_bytes(), text);
    }
}
