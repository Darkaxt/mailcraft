// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use crate::*;

#[test]
fn entries_are_addresses_or_domains_in_lower_case() {
    assert_eq!(junk_entry("  Ada@Example.ORG "), Some("ada@example.org".into()));
    assert_eq!(junk_entry("<ada@example.org>"), Some("ada@example.org".into()));
    assert_eq!(junk_entry("@Example.org"), Some("@example.org".into()));
    assert_eq!(junk_entry("example.org"), Some("@example.org".into()));
    assert_eq!(junk_entry("*@example.org"), Some("@example.org".into()));
    assert_eq!(junk_entry("example.org."), Some("@example.org".into()));
    assert_eq!(junk_entry("bücher.example"), Some("@bücher.example".into()));
    for bad in [
        "",
        "   ",
        "@",
        "ada@",
        "ada",
        "a@@example.org",
        "a b@example.org",
        "ada@-x.example",
        "a@b..example",
        "x\u{0}@example.org",
        "a,b@example.org",
    ] {
        assert_eq!(junk_entry(bad), None, "{bad:?}");
    }
    assert_eq!(junk_entry(&format!("a@{}.example", "x".repeat(300))), None);
    assert_eq!(junk_entry(&"\u{202e}é\n@".repeat(100_000)), None);
}

#[test]
fn an_address_matches_itself_and_a_domain_its_own_mail_only() {
    let mut l = JunkLists::default();
    assert_eq!(l.verdict("ada@example.org"), None);
    assert!(matches!(l.add(JunkList::Blocked, "spam@example.net"), Added::Added(_)));
    assert!(matches!(l.add(JunkList::Blocked, "@offers.example"), Added::Added(_)));
    assert_eq!(l.verdict("SPAM@Example.NET"), Some(JunkList::Blocked));
    assert_eq!(l.verdict("other@example.net"), None);
    assert_eq!(l.verdict("anyone@offers.example"), Some(JunkList::Blocked));
    // Not a subdomain, nor a domain that ends the same way.
    assert_eq!(l.verdict("anyone@mail.offers.example"), None);
    assert_eq!(l.verdict("anyone@myoffers.example"), None);
    assert_eq!(l.verdict(""), None);
    assert_eq!(l.verdict("no-at-sign"), None);
    // Safe wins over blocked.
    assert!(matches!(l.add(JunkList::Safe, "friend@offers.example"), Added::Added(_)));
    assert_eq!(l.verdict("friend@offers.example"), Some(JunkList::Safe));
    assert_eq!(l.verdict("stranger@offers.example"), Some(JunkList::Blocked));
}

#[test]
fn arriving_mail_is_sorted_by_the_lists() {
    let mut mb = Mailbox::with_local_account("Ada Lovelace", "ada@example.org");
    let account = mb.accounts[0].id;
    let inbox = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let junk = mb.folder_of_kind(account, FolderKind::Junk).unwrap();
    let mail = |folder, from: &str| Message { folder, from: Address::new("", from), subject: "Hello".into(), ..Default::default() };
    let blocked = mb.add_message(mail(inbox, "spam@example.net")).unwrap();
    let safe = mb.add_message(mail(junk, "friend@example.com")).unwrap();
    // No lists: nothing moves.
    assert!(!mb.sort_junk(blocked) && !mb.sort_junk(safe));
    mb.junk_lists_mut(account).add(JunkList::Blocked, "spam@example.net");
    mb.junk_lists_mut(account).add(JunkList::Safe, "@example.com");
    assert!(mb.sort_junk(blocked));
    assert_eq!(mb.message(blocked).unwrap().folder, junk);
    assert!(mb.sort_junk(safe));
    assert_eq!(mb.message(safe).unwrap().folder, inbox);
    // Only from the Inbox to Junk and back: a blocked sender's mail elsewhere stays.
    let sent = mb.folder_of_kind(account, FolderKind::Sent).unwrap();
    let elsewhere = mb.add_message(mail(sent, "spam@example.net")).unwrap();
    assert!(!mb.sort_junk(elsewhere));
    assert!(!mb.sort_junk(9_999_999));
}

/// A sender that a server which stores messages encrypted didn't list (#1520) is the encrypted message's
/// header's word, which neither list goes by; one it listed is sorted as any other.
#[test]
fn a_sealed_message_is_sorted_only_by_a_sender_its_server_listed() {
    let mut mb = Mailbox::with_local_account("Ada Lovelace", "ada@example.org");
    let account = mb.accounts[0].id;
    let inbox = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let junk = mb.folder_of_kind(account, FolderKind::Junk).unwrap();
    mb.junk_lists_mut(account).add(JunkList::Blocked, "spam@example.net");
    mb.junk_lists_mut(account).add(JunkList::Safe, "friend@example.com");
    for (from, here, there) in [("spam@example.net", inbox, junk), ("friend@example.com", junk, inbox)] {
        for (listed, moves) in [(Listed::Nothing, false), (Listed::Part, true), (Listed::Whole, true)] {
            let id = mb
                .add_message(Message {
                    folder: here,
                    from: Address::new("", from),
                    parts_sealed: true,
                    sealed_listing: SealedListing { from: listed, ..Default::default() },
                    ..Default::default()
                })
                .unwrap();
            assert_eq!(mb.sort_junk(id), moves, "{from} {listed:?}");
            assert_eq!(mb.message(id).unwrap().folder, if moves { there } else { here }, "{from} {listed:?}");
        }
    }
}

#[test]
fn a_shared_mailbox_s_mail_is_never_sorted() {
    let mut mb = Mailbox::with_local_account("Ada Lovelace", "ada@example.org");
    let account = mb.accounts[0].id;
    let inbox = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
    mb.junk_lists_mut(account).add(JunkList::Blocked, "@vendor.example");
    let id = mb.add_message(Message { folder: inbox, from: Address::new("", "sales@vendor.example"), ..Default::default() }).unwrap();
    mb.accounts[0].shared_of = Some(9_999);
    assert!(!mb.sort_junk(id));
    assert_eq!(mb.message(id).unwrap().folder, inbox);
    mb.accounts[0].shared_of = None;
    assert!(mb.sort_junk(id));
}

/// AU3-12: a safe sender's address in `From:` is the sender's word. Mail in the server's Junk
/// E-mail whose own server says it failed DMARC (or SPF) for that domain stays there; the same
/// address with mail the server passed, or says nothing of, moves to the Inbox.
#[test]
fn a_safe_senders_address_takes_mail_out_of_junk_only_when_its_server_finds_no_failure() {
    let mut mb = Mailbox::with_local_account("Avery Quinn", "avery@lumen.example");
    let account = mb.accounts[0].id;
    mb.accounts[0].kind = AccountKind::Imap;
    mb.accounts[0].incoming = Some(Server { host: "imap.lumen.example".into(), port: 993, security: Security::Tls });
    let inbox = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let junk = mb.folder_of_kind(account, FolderKind::Junk).unwrap();
    mb.junk_lists_mut(account).add(JunkList::Safe, "friend@bank.example");
    let mut arrived = |results: Option<&str>| {
        let mut m = Message { folder: junk, from: Address::new("Friend", "friend@bank.example"), uid: 7, subject: "Hi".into(), ..Default::default() };
        m.headers = results.map(|value| vec![("Authentication-Results".to_string(), value.to_string())]).unwrap_or_default();
        mb.add_message(m).unwrap()
    };
    let dmarc = arrived(Some("mx.lumen.example; spf=fail smtp.mailfrom=attacker.example; dmarc=fail header.from=bank.example"));
    let spf = arrived(Some("mx.lumen.example; spf=fail smtp.mailfrom=bank.example"));
    let passed = arrived(Some("mx.lumen.example; spf=pass smtp.mailfrom=bank.example; dmarc=pass header.from=bank.example"));
    let silent = arrived(None);
    for (id, moves) in [(dmarc, false), (spf, false), (passed, true), (silent, true)] {
        assert_eq!(mb.sort_junk(id), moves, "{id}");
        assert_eq!(mb.message(id).unwrap().folder, if moves { inbox } else { junk });
    }
}
