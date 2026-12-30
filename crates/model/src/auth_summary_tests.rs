// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What an agent is told of a message's SPF, DKIM and DMARC checks (#1472): only from the
//! `Authentication-Results` the account's own server wrote (#3252), and only as short
//! plain words. Invented hosts and addresses.

use crate::auth_results::{Summary, summary};
use crate::{Account, AccountKind, Address, Message, Security, Server};

/// An account at a plain IMAP host; its server's authserv-id is one under `example.org`.
fn imap() -> Account {
    Account {
        kind: AccountKind::Imap,
        email: "ada@example.org".into(),
        incoming: Some(Server { host: "imap.example.org".into(), port: 993, security: Security::Tls }),
        ..Account::default()
    }
}

fn message(headers: &[&str]) -> Message {
    // Above the hop at which the server took the message in, where it writes its own.
    let intake =
        ("Received".to_string(), "from mail.sender.example (mail.sender.example [198.51.100.7]) by mx.example.org with ESMTPS id 1".to_string());
    let headers = headers.iter().map(|v| ("Authentication-Results".to_string(), (*v).to_string())).chain([intake]).collect();
    Message { from: Address::new("", "alerts@sender.example"), uid: 3, headers, hops_kept: true, ..Message::default() }
}

fn of(headers: &[&str]) -> Option<Summary> {
    summary(Some(&imap()), &message(headers))
}

fn words(spf: &str, dkim: &str, dmarc: &str) -> Summary {
    let some = |w: &str| (!w.is_empty()).then(|| w.to_string());
    Summary { spf: some(spf), dkim: some(dkim), dkim_domain: None, dmarc: some(dmarc) }
}

#[test]
fn pass_fail_and_none_are_read_as_the_server_wrote_them() {
    let pass =
        "mx.example.org; spf=pass smtp.mailfrom=sender.example; dkim=pass header.d=sender.example header.s=s1; dmarc=pass header.from=sender.example";
    assert_eq!(of(&[pass]), Some(Summary { dkim_domain: Some("sender.example".into()), ..words("pass", "pass", "pass") }));
    let fail = "mx.example.org; spf=softfail smtp.mailfrom=sender.example; dkim=fail header.d=sender.example; dmarc=fail header.from=sender.example";
    assert_eq!(of(&[fail]), Some(words("softfail", "fail", "fail")));
    // A DKIM that did not pass names no signer.
    let none = "mx.example.org; spf=none; dkim=none header.d=none; dmarc=none";
    assert_eq!(of(&[none]), Some(words("none", "none", "none")));
}

#[test]
fn only_the_servers_own_headers_are_read_and_a_forged_lower_one_is_ignored() {
    let ours = "mx.example.org; spf=fail; dkim=none; dmarc=fail";
    let forged = "mx.example.org; spf=pass; dkim=pass header.d=sender.example; dmarc=pass";
    // (What a sender wrote came with the message: it lies below the hop at which the server took it in.)
    let with_forged = |own: &str| {
        let mut m = message(&[own]);
        m.headers.push(("Authentication-Results".into(), forged.into()));
        summary(Some(&imap()), &m)
    };
    assert_eq!(with_forged(ours), Some(words("fail", "none", "fail")));
    // A forged one on top, in another server's name, is not the account's server's.
    let other = "mx.evil.example; spf=pass; dkim=pass header.d=sender.example; dmarc=pass";
    assert_eq!(of(&[other, ours]), None);
    // The server's saying nothing of the three is not made up from one below.
    assert_eq!(with_forged("mx.example.org; auth=pass"), None);
    // Two the server wrote above its hop are both its word (#3252), the topmost first.
    let second = "mx.example.org; spf=pass; dmarc=fail";
    assert_eq!(of(&["mx.example.org; spf=softfail; dkim=none", second]), Some(words("softfail", "none", "fail")));
}

#[test]
fn no_header_a_stranger_or_a_message_from_a_file_gives_nothing() {
    assert_eq!(of(&[]), None);
    let m = message(&["mx.example.org; spf=pass"]);
    assert_eq!(summary(None, &m), None);
    assert_eq!(summary(Some(&imap()), &Message { uid: 0, ..m }), None);
}
