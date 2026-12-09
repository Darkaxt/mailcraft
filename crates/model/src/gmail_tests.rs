// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Gmail's inbox categories (#911).

use crate::sync::{FolderDelta, GmailSorted};
use crate::*;

#[test]
fn codes_read_back_and_only_four_are_searched() {
    for c in GmailCategory::ALL {
        assert_eq!(GmailCategory::parse(c.code()), Some(c));
        assert_eq!(GmailCategory::parse(&format!(" {} ", c.code().to_uppercase())), Some(c));
        assert_eq!(serde_json::to_value(c).ok(), Some(serde_json::json!(c.code())));
    }
    assert_eq!(GmailCategory::parse("personal"), None);
    assert_eq!(GmailCategory::parse(""), None);
    assert_eq!(GmailCategory::Primary.query(), None);
    let searched: Vec<&str> = GmailCategory::SEARCHED.iter().filter_map(|c| c.query()).collect();
    assert_eq!(searched, ["category:social", "category:promotions", "category:updates", "category:forums"]);
}

#[test]
fn gmail_is_known_by_its_server() {
    for host in ["imap.gmail.com", "IMAP.GMAIL.COM.", " imap.googlemail.com ", "gmail.com"] {
        assert!(is_gmail_host(host), "{host}");
    }
    for host in ["", "imap.gmail.com.example.org", "notgmail.com", "imap.example.org", "gmail.co", "outlook.office365.com"] {
        assert!(!is_gmail_host(host), "{host}");
    }
    let mut account = Account { incoming: Some(Server { host: "imap.gmail.com".into(), ..Default::default() }), ..Default::default() };
    assert!(account.is_gmail() && account.shows_gmail_categories());
    account.hide_gmail_categories = true;
    assert!(account.is_gmail() && !account.shows_gmail_categories());
    let other = Account { incoming: Some(Server { host: "imap.example.org".into(), ..Default::default() }), ..Default::default() };
    assert!(!other.is_gmail() && !other.shows_gmail_categories());
    assert!(!Account::default().is_gmail());
}

#[test]
fn a_delta_says_categories_only_when_it_has_them() {
    let delta = FolderDelta { remote: "INBOX".into(), ..Default::default() };
    assert!(!serde_json::to_string(&delta).unwrap().contains("gmail"));
    let delta = FolderDelta { gmail: vec![GmailSorted { uid: 4, category: GmailCategory::Social, id: 77 }], ..delta };
    let back: FolderDelta = serde_json::from_str(&serde_json::to_string(&delta).unwrap()).unwrap();
    assert_eq!(back.gmail, delta.gmail);
}

#[test]
fn only_a_gmail_account_signed_in_with_google_moves_between_categories() {
    let server = |host: &str| Some(Server { host: host.into(), port: 993, security: Security::Tls });
    let google = Some(OAuth { provider: OAuthProvider::Google, ..Default::default() });
    let gmail = Account { incoming: server("imap.gmail.com"), ..Default::default() };
    assert!(!gmail.moves_gmail_categories(), "an app password");
    assert!(Account { oauth: google.clone(), ..gmail.clone() }.moves_gmail_categories());
    let microsoft = Some(OAuth { provider: OAuthProvider::Microsoft, ..Default::default() });
    assert!(!Account { oauth: microsoft, ..gmail }.moves_gmail_categories());
    assert!(!Account { incoming: server("imap.mail.example"), oauth: google, ..Default::default() }.moves_gmail_categories());
}

#[test]
fn a_move_waits_while_the_category_here_isnt_what_gmail_said() {
    let m = Message { gmail_category: Some(GmailCategory::Social), gmail_synced: Some(GmailCategory::Primary), gmail_id: 7, ..Default::default() };
    assert_eq!(m.gmail_move_waiting(), Some(GmailCategory::Social));
    // Not without Gmail's id, nor once the two agree, nor before Gmail has said anything.
    assert_eq!(Message { gmail_id: 0, ..m.clone() }.gmail_move_waiting(), None);
    assert_eq!(Message { gmail_synced: Some(GmailCategory::Social), ..m.clone() }.gmail_move_waiting(), None);
    assert_eq!(Message { gmail_synced: None, ..m.clone() }.gmail_move_waiting(), None);
    // Leaving the Inbox forgets it.
    let mut left = m;
    left.left_gmail_inbox();
    assert_eq!((left.gmail_category, left.gmail_synced, left.gmail_id), (None, None, 0));
}
