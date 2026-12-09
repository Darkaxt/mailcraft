// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Bcc copies of an Encrypted message (#30 part 7): their Message-IDs, who has had theirs, and
//! the message that goes to everybody else. Every name is invented.

use super::*;

fn message(to: &[&str], bcc: &[&str], sent: &[&str]) -> Message {
    let people = |all: &[&str]| all.iter().map(|a| Address::new("", *a)).collect::<Vec<_>>();
    let body = Original::new(b"Content-Type: application/pkcs7-mime\r\n\r\nx".to_vec()).unwrap_or_default();
    Message {
        message_id: "rota.1@example.org".into(),
        to: people(to),
        bcc: people(bcc),
        blind_copies: bcc.iter().filter(|a| !sent.contains(a)).map(|a| BlindCopy { address: (*a).to_string(), original: body.clone() }).collect(),
        blind_sent: sent.iter().map(|a| (*a).to_string()).collect(),
        ..Message::default()
    }
}

#[test]
fn each_copy_has_a_message_id_of_its_own_and_the_message_keeps_its_own() {
    let m = message(&["zoe@example.org"], &["erin@example.org", "finn@example.org"], &[]);
    let ids: Vec<String> = m.blind_messages(true).into_iter().map(|(_, c)| c.message_id).collect();
    assert_eq!(ids, ["rota.1-b1@example.org", "rota.1-b2@example.org"]);
    assert_eq!(m.message_id, "rota.1@example.org");
    assert_eq!(blind_message_id("", 0), "");
    assert_eq!(blind_message_id("no-host", 1), "no-host-b2");
}

#[test]
fn those_who_had_theirs_are_not_sent_another_and_the_main_message_leaves_the_bcc_line() {
    let m = message(&["zoe@example.org"], &["erin@example.org", "finn@example.org"], &["erin@example.org"]);
    assert_eq!(m.blind_addresses(), ["finn@example.org"]);
    let main = m.for_main();
    assert!(main.bcc.is_empty() && main.blind_copies.is_empty());
}

#[test]
fn a_copy_keeps_its_number_after_a_send_that_stopped_half_way() {
    // Erin's went; Finn's is made again and is never numbered as Erin's was.
    let m = message(&["zoe@example.org"], &["erin@example.org", "finn@example.org"], &["erin@example.org"]);
    let ids: Vec<String> = m.blind_messages(true).into_iter().map(|(_, c)| c.message_id).collect();
    assert_eq!(ids, ["rota.1-b2@example.org"]);
}

/// CodeRabbit on #1116: a copy still kept for a Bcc recipient whose message went in an earlier run
/// (written in another case) is never sent again; the other's still goes.
#[test]
fn a_bcc_recipient_who_had_theirs_is_never_sent_another_even_with_a_copy_kept() {
    let mut m = message(&["zoe@example.org"], &["erin@example.org", "finn@example.org"], &[]);
    m.blind_copies[0].address = " Erin@Example.org".into();
    m.blind_sent = vec!["erin@example.org".into()];
    let to: Vec<String> = m.blind_messages(true).into_iter().map(|(a, _)| a).collect();
    assert_eq!(to, ["finn@example.org"]);
    assert_eq!(m.blind_addresses(), ["finn@example.org"]);
}
