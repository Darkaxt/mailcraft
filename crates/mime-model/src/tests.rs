// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Whole-message tests through the conversion: any message of the mailbox that is written reads
//! back, and nothing that is read can panic. The format itself (names, encodings, boundaries, line
//! lengths, message by message) is tested where it is written and read, in `mailcraft-mime`'s
//! `tests.rs`: a case about the bytes belongs there, not here again.

use std::sync::Arc;

use mailcraft_model::{Address, Attachment, Body, FlagStatus, Importance, Message};
use proptest::prelude::*;

use crate::{WriteOptions, parse, parse_mbox, write};

fn a(name: &str, email: &str) -> Address {
    Address { name: name.into(), email: email.into() }
}

fn file(name: &str, mime: &str, data: &[u8]) -> Attachment {
    Attachment { name: name.into(), mime: mime.into(), data: Arc::new(data.to_vec()), ..Default::default() }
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
        received: m.date,
        body: Body { text, html },
        attachments,
        read: m.read,
        flag: m.flag,
        importance: m.importance,
        categories: m.categories.clone(),
        answered: m.answered,
        headers: mailcraft_model::headers::split(m.all_headers()).0,
        header_block: mailcraft_model::headers::split(m.all_headers()).1,
        hops_kept: true,
        results_ends_kept: true,
        results_asides_kept: true,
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
        ..Default::default()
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
            written_id: String::new(),
            in_reply_to,
            references,
            from,
            reply_to,
            to,
            cc,
            bcc,
            subject,
            date,
            // Not carried by the format: must not come back.
            received: date.wrapping_add(99),
            body: Body { text, html },
            hidden_text: String::new(),
            attachments,
            read,
            flag,
            importance,
            read_receipt: false,
            writing_style: String::new(),
            // Not a header: a delivery receipt asked for here must not come back from the bytes.
            delivery_receipt: true,
            reaction: false,
            categories,
            answered,
            headers,
            header_block: Default::default(),
            read_header: "X-Priority: 9 (not carried)\n".into(),
            read_header_cut: false,
            fresh_stamps: false,
            sent_clear: false,
            sent_kept: false,
            sent_kept_by: None,
            sent_moved_from: None,
            hops_kept: false,
            results_ends_kept: false,
            results_asides_kept: false,
            id: 7,
            account: 3,
            folder: 5,
            filing_source_account: 9,
            filing_source_alias: Some("private-alias@example.org".into()),
            filing_source_vouched: true,
            filing_override: Some(15),
            rule_processing: Some(Box::new(mailcraft_model::RuleProcessing::WaitingForContent)),
            uid: 11,
            draft: true,
            draft_plain: true,
            agent_started: true,
            pinned: true,
            snooze: Some(mailcraft_model::Snooze { until: 1_900_000_000, after_id: 5, from: 7, ..Default::default() }),
            warnings_dismissed: vec!["external".into()],
            forwarded: true,
            flag_due: Some(1),
            follow_up: None,
            link_opened: None,
            synced: Some(mailcraft_model::sync::RemoteFlags { uid: 11, read: true, ..Default::default() }),
            keywords: mailcraft_model::keywords::ServerKeywords { words: vec!["not-carried".into()], ..Default::default() },
            not_downloaded: 62_914_560,
            gmail_category: Some(mailcraft_model::GmailCategory::Social),
            gmail_synced: Some(mailcraft_model::GmailCategory::Updates),
            gmail_refusals: 0,
            gmail_id: 42,
            gmail_labels: vec!["Not/Carried".into()],
            server: Some(mailcraft_model::sync::ServerMessage { id: "AAMkAGI2-not-carried".into(), ..Default::default() }),
            unfetched: false,
            refetch: false,
            refetched: false,
            attachments_on_server: false,
            // What the server it was on couldn't say (#1520): not carried, it comes back as any message.
            parts_sealed: true,
            sealed_listing: mailcraft_model::SealedListing { from: mailcraft_model::Listed::Whole, ..Default::default() },
            server_attachments: Some(true),
            attachments_changed_here: Some(true),
            moving_out: None,
            returned: 0,
            placed: String::new(),
            sent_signed: false,
            vanished: false,
            incomplete: false,
            headers_cut: false,
            parts_cut: false,
            categories_cut: false,
            stale: false,
            refresh_wanted: false,
            rules_waiting: None,
            server_draft: None,
            held: String::new(),
            held_unsent: false,
            send_at: None,
            sending: false,
            sign: None,
            sign_with: None,
            unsigned_at_send: false,
            signature: Some(Box::new(mailcraft_model::KeptSignature { html: "<p>not carried</p>".into(), at: 3 })),
            encrypt: None,
            encrypt_with: None,
            blind_copies: Vec::new(),
            blind_sent: Vec::new(),
            sealed: Default::default(),
            sealed_draft: false,
            local_only: false,
            sent_here: false,
            answers: None,
            kept: None,
            rule_alert: false,
            original: None,
            parts_removed: false,
            original_wanted: false,
            original_asked: false,
            original_tries: 0,
            original_refused: 0,
            original_retry: 0,
            original_no_room: 0,
            original_placed: 0,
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
    fn a_damaged_message_parses(m in message(), edits in proptest::collection::vec((any::<usize>(), any::<u8>(), any::<u8>()), 1..8)) {
        let bytes = mutate(write(&m, &WriteOptions { include_bcc: true, offset_minutes: 0 }), &edits);
        let back = parse(&bytes);
        // What comes back can be written and read again.
        let _ = parse(&write(&back, &WriteOptions::default()));
        let _ = parse_mbox(&bytes);
    }
}

// ---- caps on lists and header bytes ----

/// A rule with words in the message header finds them in any line of it as it came: those kept,
/// those read into the message itself (the date, the priority, the content type and the like),
/// and References and Bcc written again from the message (#566).
#[test]
fn a_header_rule_finds_a_word_in_any_line_of_the_header() {
    let raw = b"From: Ann <ann@example.org>\r\nTo: bo@example.org\r\nBcc: cy@example.org\r\nSubject: hello\r\nDate: Tue, 10 Nov 2026 10:00:00 +0000\r\nX-Priority: 1 (Highest)\r\nImportance: high\r\nReferences: <first@example.org>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=koi8-r\r\nContent-Language: ru\r\nX-Mailer: Example\r\n\r\nbody\r\n";
    let m = parse(raw);
    let header = |word: &str| mailcraft_model::Condition::HeaderContains(vec![word.into()]);
    let words = [
        "x-mailer: example",
        "importance: high",
        "references: <first@example.org>",
        "bcc: cy@example.org",
        "x-priority: 1",
        "highest",
        "charset=koi8-r",
        "content-language: ru",
        "mime-version",
        "date: tue",
    ];
    let missed: Vec<&str> = words.into_iter().filter(|w| !header(w).matches(&m) || header(w).unread_in(&m)).collect();
    assert!(missed.is_empty(), "a header rule doesn't find these lines: {missed:?}");
    assert!(!header("x-spam-flag: yes").unread_in(&m) && !header("x-spam-flag: yes").matches(&m));
    // Never written into the message again.
    let written = String::from_utf8(write(&m, &WriteOptions::default())).unwrap();
    assert!(!written.contains("Content-Language") && !written.contains("koi8-r"), "{written}");
}

/// "Except if the header contains X-Priority: 1" leaves such a message alone: a rule that deletes
/// doesn't act on it.
#[test]
fn a_header_exception_on_a_line_not_kept_leaves_the_message_alone() {
    let raw = b"From: ann@example.org\r\nTo: bo@example.org\r\nSubject: hello\r\nX-Priority: 1 (Highest)\r\n\r\nbody\r\n";
    let m = parse(raw);
    let rule = mailcraft_model::Rule {
        enabled: true,
        conditions: vec![mailcraft_model::Condition::SubjectContains(vec!["hello".into()])],
        exceptions: vec![mailcraft_model::Condition::HeaderContains(vec!["x-priority: 1".into()])],
        actions: vec![mailcraft_model::Action::Delete],
        ..Default::default()
    };
    assert!(!rule.matches(&m), "the rule acts on a message its exception was to leave alone");
}

/// A reaction (#1544) goes out with its part marked, and what is read back is an ordinary message
/// whose text is the emoji: the mark is never read into the model, so mail that comes in is not
/// taken for a reaction.
#[test]
fn a_reaction_is_written_marked_and_read_back_as_plain_text() {
    let m = Message {
        from: a("", "ada@example.org"),
        to: vec![a("", "bo@example.org")],
        subject: "RE: Plans".into(),
        in_reply_to: "plans@example.org".into(),
        body: Body { text: "\u{1F44D}".into(), html: None },
        reaction: true,
        ..Default::default()
    };
    let bytes = write(&m, &WriteOptions::default());
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert_eq!(text.matches("Content-Disposition: reaction").count(), 1, "{text}");
    let back = parse(&bytes);
    assert_eq!(back.body.text, "\u{1F44D}");
    assert!(back.attachments.is_empty());
    assert!(!back.reaction);
    // Not marked, not written as one.
    assert!(!String::from_utf8(write(&Message { reaction: false, ..m }, &WriteOptions::default())).unwrap().contains("reaction"));
}

#[test]
fn a_message_read_here_is_split_with_its_hops_kept() {
    // Its verdict is then believed by where it stands among its hops (#2059).
    let raw = "Received: from mx.example.org by imap.example.org with LMTP id 1; Tue, 3 Nov 2026 10:00:02 +0000\r\n\
               Authentication-Results: mx.example.org; dmarc=pass header.from=bank.example\r\n\
               Received: from mail.bank.example by mx.example.org with ESMTP id 2; Tue, 3 Nov 2026 10:00:01 +0000\r\n\
               From: alerts@bank.example\r\nSubject: Hi\r\n\r\nBody\r\n";
    let m = parse(raw.as_bytes());
    assert!(m.hops_kept && m.results_ends_kept);
    assert_eq!(m.headers.iter().filter(|(name, _)| name == "Received").count(), 2);
    assert!(parse_mbox(format!("From x Tue Nov  3 10:00:00 2026\n{raw}").as_bytes()).iter().all(|m| m.hops_kept));
}
