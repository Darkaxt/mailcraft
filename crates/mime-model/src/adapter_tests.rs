// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The conversion between `mailcraft-mime`'s messages and the mailbox's (#1235).

use crate::{parse, parse_fetched};

/// A Digitally signed message read as it came keeps its original in the mailbox.
#[test]
fn a_fetched_signed_message_keeps_its_original() {
    let signed = b"Content-Type: multipart/signed; protocol=\"application/pgp-signature\"; boundary=b\r\n\r\n--b\r\n\r\nHi\r\n--b\r\nContent-Type: application/pgp-signature\r\n\r\nsig\r\n--b--\r\n";
    let m = parse_fetched(signed);
    assert_eq!(m.original_bytes(), Some(&signed[..]));
    assert!(m.has_original());
    assert!(parse(signed).original.is_none());
}

/// Every way in that reads bytes into the mailbox's message (one message, one as its server gave
/// it, signed or not, and an mbox read whole or one at a time) brings the reader's cut mark and
/// the lines read into the message, and a rule with an exception on a field past the cap doesn't
/// act on it (#566).
#[test]
fn every_way_in_carries_the_cut_mark_and_the_lines_read() {
    use mailcraft_model::{Action, Condition, Rule};
    let fields = (0..201).map(|i| format!("X-Trace-{i}: hop\r\n")).collect::<String>();
    let head = format!("From: a@example.org\r\nTo: b@example.org\r\nSubject: offer\r\n{fields}X-Gateway: keep-this\r\n");
    let plain = format!("{head}\r\nbody\r\n");
    let signed = format!(
        "{head}Content-Type: multipart/signed; protocol=\"application/pgp-signature\"; boundary=b\r\n\r\n--b\r\n\r\nHi\r\n--b\r\nContent-Type: application/pgp-signature\r\n\r\nsig\r\n--b--\r\n"
    );
    let mbox = format!("From a@example.org Tue Nov 10 10:00:00 2026\r\n{plain}");
    let rule = Rule {
        name: "r".into(),
        enabled: true,
        conditions: vec![Condition::SubjectContains(vec!["offer".into()])],
        exceptions: vec![Condition::Sensitivity(mailcraft_model::Sensitivity::Private)],
        actions: vec![Action::Delete],
        ..Default::default()
    };
    // And one whose exception looks for the word in the line left out.
    let header_rule = Rule { exceptions: vec![Condition::HeaderContains(vec!["keep-this".into()])], ..rule.clone() };
    let read = [
        ("parse", vec![parse(plain.as_bytes())]),
        ("parse_fetched", vec![parse_fetched(plain.as_bytes())]),
        ("parse_fetched, signed", vec![parse_fetched(signed.as_bytes())]),
        ("parse_mbox", crate::parse_mbox(mbox.as_bytes())),
        ("mbox_messages", crate::mbox_messages(mbox.as_bytes()).collect()),
    ];
    for (way, messages) in read {
        assert_eq!(messages.len(), 1, "{way}");
        for m in &messages {
            assert!(m.headers_cut, "{way}: the cut mark is lost");
            assert!(m.read_header.contains("Subject: offer\n"), "{way}: {:?}", m.read_header);
            assert!(!rule.matches(m), "{way}: the rule deletes a message its exception was to leave alone");
            assert!(!header_rule.matches(m), "{way}: the header rule deletes a message its exception was to leave alone");
        }
    }
    // Lines read into the message past the 64 KB kept of them as they came: every way in says
    // so apart, and nothing else is said cut.
    let long = format!("From: a@example.org\r\nSubject: {}\r\n", "a".repeat(70_000));
    let long_mbox = format!("From a@example.org Tue Nov 10 10:00:00 2026\r\n{long}\r\nbody\r\n");
    let read = [
        ("parse", vec![parse(format!("{long}\r\nbody\r\n").as_bytes())]),
        ("parse_fetched", vec![parse_fetched(format!("{long}\r\nbody\r\n").as_bytes())]),
        ("parse_mbox", crate::parse_mbox(long_mbox.as_bytes())),
        ("mbox_messages", crate::mbox_messages(long_mbox.as_bytes()).collect()),
    ];
    for (way, messages) in read {
        assert_eq!(messages.len(), 1, "{way}");
        assert!(messages.iter().all(|m| m.read_header_cut && !m.headers_cut), "{way}");
    }
    // Within the caps, nothing is said cut, by any way in.
    let whole = "From: a@example.org\r\nSubject: offer\r\nX-Gateway: keep-this\r\n\r\nbody\r\n";
    assert!(!parse(whole.as_bytes()).headers_cut && !parse_fetched(whole.as_bytes()).headers_cut);
    assert!(crate::parse_mbox(format!("From a@example.org Tue Nov 10 10:00:00 2026\r\n{whole}").as_bytes()).iter().all(|m| !m.headers_cut));
    // Neither is written: what comes back of a cut message written out is what the bytes say.
    let cut = parse(plain.as_bytes());
    let back = parse(&crate::write(&cut, &crate::WriteOptions::default()));
    assert!(!back.read_header.contains("keep-this") && back.read_header.contains("Subject: offer\n"));
}
