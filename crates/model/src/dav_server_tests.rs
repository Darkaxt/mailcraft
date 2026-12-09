// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::{Account, AccountKind};

fn server() -> DavServer {
    DavServer {
        calendar_homes: vec!["https://dav.example.org/cal/ada/".into()],
        contact_homes: vec!["https://dav.example.org/card/ada/".into()],
        username: "ada".into(),
        trusted: "ab".repeat(32),
        separate_password: true,
        collections: vec![DavCollectionState {
            href: "https://dav.example.org/cal/ada/work/".into(),
            name: "Work".into(),
            color: Some(Rgb(1, 2, 3)),
            components: vec!["VEVENT".into()],
            sync_token: "TOKEN-1".into(),
            ctag: "CTAG-1".into(),
            ..Default::default()
        }],
        other: Default::default(),
    }
}

#[test]
fn https_homes_may_be_used() {
    for good in ["https://dav.example.org/cal/", "HTTPS://Dav.Example.org:8443/cal/", "http://localhost:8080/dav/", "https://example.org"] {
        assert_eq!(DavServer::check_home(good), Ok(()), "{good}");
    }
}

#[test]
fn other_homes_are_refused() {
    for bad in [
        "",
        "http://dav.example.org/cal/",
        "ftp://dav.example.org/",
        "https://user:pw@dav.example.org/cal/",
        "https://dav.example.org/a b",
        "https://dav.example.org\\x",
        "https:///cal",
        "https://dav.example.org:0/",
        "https://dav.example.org/\u{0}",
        "https://outlook.office365.com/dav/",
        "https://calendar.hotmail.com/",
        "https://apidata.googleusercontent.com/caldav/v2/",
        "https://www.googleapis.com/carddav/v1/",
    ] {
        assert!(DavServer::check_home(bad).is_err(), "{bad:?}");
    }
    assert!(DavServer::check_home(&format!("https://example.org/{}", "a".repeat(3000))).is_err());
    // A name that only looks like Microsoft's or Google's is somebody else's.
    for ok in ["https://evil-google.com/dav/", "https://outlook.abc.com/dav/", "https://notgmail.com/"] {
        assert!(DavServer::check_home(ok).is_ok(), "{ok}");
    }
}

#[test]
fn a_password_belongs_to_an_origin() {
    assert_eq!(origin_of("https://Dav.Example.org/cal/").as_deref(), Some("https://dav.example.org"));
    assert_eq!(origin_of("https://dav.example.org:443/x").as_deref(), Some("https://dav.example.org"));
    assert_eq!(origin_of("https://dav.example.org:8443/x").as_deref(), Some("https://dav.example.org:8443"));
    assert_eq!(origin_of("https://dav.example.org./x").as_deref(), Some("https://dav.example.org"));
    assert_eq!(origin_of("http://localhost:8080/x").as_deref(), Some("http://localhost:8080"));
    assert_eq!(origin_of("http://[::1]:8080/x").as_deref(), Some("http://[::1]:8080"));
    // Another host, port or scheme is another origin; a lookalike is not the same one.
    assert_ne!(origin_of("https://dav.example.org/"), origin_of("https://dav.example.org:444/"));
    assert_ne!(origin_of("https://dav.example.org/"), origin_of("https://dav.example.org.evil.example/"));
    assert_eq!(origin_of("https://user@dav.example.org/"), None);
    assert_eq!(origin_of("not an address"), None);
}

#[test]
fn debug_output_shows_no_address_name_token_or_fingerprint() {
    let text = format!("{:?}", server());
    for word in ["example", "ada", "abab", "TOKEN", "CTAG", "Work", "ada@"] {
        assert!(!text.contains(word), "{word}: {text}");
    }
    let text = format!("{:?}", server().collections[0]);
    assert!(!text.contains("example") && !text.contains("TOKEN") && !text.contains("Work"), "{text}");
}

#[test]
fn no_origin_exists_for_microsoft_or_google() {
    for address in [
        "https://outlook.office365.com/dav/",
        "https://calendar.hotmail.com/",
        "https://apidata.googleusercontent.com/caldav/v2/",
        "https://www.googleapis.com/carddav/v1/",
        "https://mail.gmail.com/",
    ] {
        assert_eq!(origin_of(address), None, "{address}");
    }
    // A file that names such a home gets no origin from it, so no password is ever held for it.
    let s = DavServer { calendar_homes: vec!["https://www.googleapis.com/x/".into()], ..server() };
    assert_eq!(s.origins(), ["https://dav.example.org"]);
    assert!(origin_of("https://evil-google.com/").is_some());
}

/// An Exchange server account's mail password never goes to a calendar or contacts server, even
/// when its settings (a file's, say) say the servers take it.
#[test]
fn an_exchange_server_accounts_mail_password_never_goes_to_its_calendar_servers() {
    let origin = "https://dav.example.org";
    let mail_password = DavServer { separate_password: false, ..server() };
    let imap = Account { id: 4, email: "ada@example.org".into(), kind: AccountKind::Imap, dav: Some(mail_password.clone()), ..Default::default() };
    assert!(imap.dav_may_use_mail_password(origin));
    assert!(!imap.dav_own_password());
    let exchange = Account { kind: AccountKind::Exchange, ..imap };
    assert!(!exchange.dav_may_use_mail_password(origin));
    assert!(exchange.dav_own_password(), "its servers always want a password of their own");
}

/// #2408: an account whose mail secret is a token (an OAuth sign-in, one GNOME Online Accounts
/// holds), like an Exchange server account's password, never lends it to its calendar servers.
#[test]
fn a_token_sign_in_never_goes_to_its_calendar_servers() {
    let origin = "https://dav.example.org";
    let imap = || Account {
        id: 6,
        email: "ada@example.org".into(),
        kind: AccountKind::Imap,
        dav: Some(DavServer { separate_password: false, ..server() }),
        ..Default::default()
    };
    assert!(!imap().mail_secret_never_to_dav() && imap().dav_may_use_mail_password(origin));
    let oauth = Account { oauth: Some(crate::OAuth::default()), ..imap() };
    let goa = Account { goa: Some(crate::GoaAccount { id: "x".into(), provider: "imap_smtp".into() }), ..imap() };
    for a in [oauth, goa] {
        assert!(a.mail_secret_never_to_dav() && a.dav_own_password() && !a.dav_may_use_mail_password(origin));
    }
}
