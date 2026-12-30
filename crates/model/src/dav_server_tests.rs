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
        send_calendars: Some(true),
        send_contacts: Some(false),
        collections: vec![DavCollectionState {
            href: "https://dav.example.org/cal/ada/work/".into(),
            name: "Work".into(),
            color: Some(Rgb(1, 2, 3)),
            components: vec!["VEVENT".into()],
            sync_token: "TOKEN-1".into(),
            ctag: "CTAG-1".into(),
            ..Default::default()
        }],
        documents_by_etag: true,
        reader: 1,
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

/// Only what was under a home that went goes, and everything under another sign-in.
#[test]
fn what_a_change_of_the_settings_leaves() {
    let state = |href: &str, contacts: bool| crate::DavCollectionState { href: href.into(), contacts, ..Default::default() };
    let (cal, card, odd) = ("https://dav.example.org/cal/ada/work/", "https://dav.example.org/card/ada/people/", "https://dav.example.org/shared/x/");
    let was = DavServer {
        calendar_homes: vec!["https://dav.example.org/cal/ada/".into(), "https://dav.example.org/cal/team/".into()],
        contact_homes: vec!["https://dav.example.org/card/ada/".into()],
        collections: vec![state(cal, false), state(odd, false), state(card, true)],
        ..Default::default()
    };
    let now = |calendars: &[&str], contacts: &[&str]| DavServer {
        calendar_homes: calendars.iter().map(|h| h.to_string()).collect(),
        contact_homes: contacts.iter().map(|h| h.to_string()).collect(),
        ..Default::default()
    };
    let (ada, team, book) = ("https://dav.example.org/cal/ada", "https://dav.example.org/cal/team/", "https://dav.example.org/card/ada/");
    assert!(was.left_by(&now(&[team, ada], &[book])).is_empty(), "the same homes");
    assert!(was.left_by(&now(&[team, ada, "https://b.example.org/"], &[book])).is_empty(), "one more");
    assert_eq!(was.left_by(&now(&[ada], &[book])), [odd], "nothing says whose home it was in");
    assert_eq!(was.left_by(&now(&[team], &[book])), [cal, odd]);
    assert_eq!(was.left_by(&now(&["https://dav.example.org/cal/ad", team], &[book])), [cal, odd], "a home ends at a segment");
    assert_eq!(was.left_by(&now(&[ada, team], &[])), [card]);
    let over = "https://dav.example.org/card/";
    assert!(was.left_by(&now(&[ada, team], &[over])).is_empty(), "under a home that came");
    assert_eq!(was.left_by(&now(&[ada, team, over], &[])), [card], "of its own kind");
    assert_eq!(was.left_by(&DavServer { username: "eve".into(), ..now(&[ada, team], &[book]) }).len(), 3);
    assert_eq!(was.left_by(&DavServer { trusted: "ab".into(), ..now(&[ada, team], &[book]) }).len(), 3);
}

/// One home written another way is the same home: the server's name in capitals, its own port, a
/// dot after it, escapes the path doesn't need, dot segments.
#[test]
fn a_home_written_another_way_is_the_same_home() {
    let book = "https://dav.example.org/card/ada/people/";
    let was = |home: &str| DavServer {
        contact_homes: vec![home.into(), "https://cards.example.net/ada/".into()],
        collections: vec![crate::DavCollectionState { href: book.into(), contacts: true, ..Default::default() }],
        ..Default::default()
    };
    let now = |home: &str| DavServer { contact_homes: vec![home.into()], ..Default::default() };
    let ways = [
        "https://dav.example.org/card/ada/",
        "https://DAV.example.org/card/ada",
        "https://dav.example.org:443/card/ada/",
        "https://dav.example.org/card/",
        "https://dav.example.org/card/%61da/",
        "https://dav.example.org/x/../card/./ada/",
    ];
    for a in ways {
        for b in ways {
            assert!(was(a).left_by(&now(b)).is_empty(), "{a} {b}");
        }
        for other in [
            "https://dav.example.org:8443/card/ada/",
            "https://dav.example.org/Card/ada/",
            "https://cards.example.org/card/ada/",
            "https://dav.example.org/card/ada%2Fpeople/",
            "https://dav.example.org/other/?x=/../../card/ada/",
            "https://dav.example.org?x=/card/ada/",
        ] {
            assert_eq!(was(a).left_by(&now(other)), [book], "{a} {other}");
        }
    }
}

/// A home typed with `@` holds what its server lists under `%40`, and the other way round (#2956).
#[test]
fn a_home_spelled_otherwise_than_its_collections_keeps_them() {
    let team = "https://dav.example.org/team/";
    for (home, held) in [("o@example.org", "o%40example.org"), ("o%40example.org", "o@example.org"), ("a+b@example.org", "a%2bb%40example.org")] {
        let work = format!("https://dav.example.org/{held}/work/");
        let was = DavServer {
            calendar_homes: vec![format!("https://dav.example.org/{home}/"), team.into()],
            collections: vec![crate::DavCollectionState { href: work.clone(), ..Default::default() }],
            ..Default::default()
        };
        let now = |homes: &[&str]| DavServer {
            calendar_homes: homes.iter().map(|h| format!("https://dav.example.org/{h}/")).collect(),
            ..Default::default()
        };
        assert!(was.left_by(&now(&[home])).is_empty(), "{home}: another home taken away");
        assert!(was.left_by(&now(&[held])).is_empty(), "{home}: written the other way");
        assert!(was.left_by(&now(&[&format!("{home}/work")])).is_empty(), "{home}: narrowed to it");
        assert_eq!(was.left_by(&now(&["team"])), [work.as_str()]);
        assert_eq!(was.left_by(&now(&["o%2540example.org"])), [work.as_str()], "an escaped percent sign is another name");
    }
}

/// A query's escapes are written in several ways too, as the reader takes them: what one stands for
/// is undone only where it means the same, and dot segments and slashes are text there.
#[test]
fn a_query_written_another_way_is_the_same_query() {
    let at = |query: &str| DavServer {
        contact_homes: vec![format!("https://dav.example.org/card/{query}")],
        collections: vec![crate::DavCollectionState { href: "https://dav.example.org/card/people/".into(), contacts: true, ..Default::default() }],
        ..Default::default()
    };
    let gone = |a: &str, b: &str| !at(a).left_by(&at(b)).is_empty();
    for (a, b) in [("?x=a", "?x=%61"), ("?x=%2f", "?x=%2F"), ("?x=\"", "?x=%22"), ("?%7Ex=./a", "?~x=%2E/a")] {
        assert!(!gone(a, b) && !gone(b, a), "{a} {b}");
    }
    for (a, b) in [
        ("?x=a", "?x=b"),
        ("?x=a&y=b", "?x=a%26y=b"),
        ("?x=a", "?x%3Da"),
        ("?x=a/b", "?x=a%2Fb"),
        ("?x=a+b", "?x=a%2Bb"),
        ("?x=?", "?x=%3F"),
        ("?x=%", "?x=%25"),
        ("?x=a#b", "?x=a%23b"),
        ("?x=b/../a", "?x=a"),
        ("?x=./a", "?x=a"),
        ("?x=a/", "?x=a"),
        ("?x=%2561", "?x=%61"),
    ] {
        assert!(gone(a, b) && gone(b, a), "{a} {b}");
    }
}

/// A home can itself be the address book or calendar: it
/// stays while that home does, and when a wider home is narrowed to it.
#[test]
fn a_home_that_is_itself_a_collection_keeps_it() {
    let (people, work) = ("https://dav.example.org/ada/people/", "https://dav.example.org/ada/work/");
    for contacts in [true, false] {
        let with = |homes: &[&str]| {
            let homes: Vec<String> = homes.iter().map(|h| h.to_string()).collect();
            let collections =
                [people, work].iter().map(|href| crate::DavCollectionState { href: href.to_string(), contacts, ..Default::default() }).collect();
            if contacts {
                DavServer { contact_homes: homes, collections, ..Default::default() }
            } else {
                DavServer { calendar_homes: homes, collections, ..Default::default() }
            }
        };
        for now in [people, "https://dav.example.org/ada/people"] {
            assert_eq!(with(&[people, work]).left_by(&with(&[now])), [work], "one of two taken away");
            assert_eq!(with(&["https://dav.example.org/ada/"]).left_by(&with(&[now])), [work], "narrowed to one");
        }
        assert_eq!(with(&[people, work]).left_by(&with(&["https://dav.example.org/ada/peop"])), [people, work], "no part of a name");
    }
}

/// Without a user name the account's address signs in: another address is another place, and with
/// one it isn't.
#[test]
fn another_address_is_another_place_only_where_it_signs_in() {
    let bare = DavServer::default();
    assert!(bare.is_another_place("ada@example.org", &bare, "eve@example.org"));
    assert!(!bare.is_another_place("ada@example.org", &bare, " Ada@Example.org"));
    let named = DavServer { username: "ada".into(), ..Default::default() };
    assert!(!named.is_another_place("ada@example.org", &named, "eve@example.org"));
    assert!(named.is_another_place("ada@example.org", &bare, "ada@example.org"));
}

/// A file's settings on an account that may have none go, and its server's calendars are the mailbox's
/// own then, also one that the settings don't list.
#[test]
fn a_repair_keeps_the_calendars_of_dropped_settings_as_the_mailboxes_own() {
    let mut mailbox = crate::Mailbox::with_local_account("", "");
    let account = mailbox.accounts[0].id;
    mailbox.accounts[0].dav = Some(server());
    assert!(!mailbox.accounts[0].may_have_dav());
    for (id, name) in [(900, "work"), (901, "trips")] {
        let origin = crate::Origin { account, id: format!("https://dav.example.org/cal/ada/{name}/"), ..Default::default() };
        mailbox.calendars.push(crate::Calendar { id, name: name.into(), origin, rights: crate::Rights::Read, ..Default::default() });
    }
    mailbox.repair();
    assert!(mailbox.accounts[0].dav.is_none());
    for name in ["work", "trips"] {
        let calendar = mailbox.calendars.iter().find(|c| c.name == name).unwrap();
        assert!(calendar.origin.is_local() && calendar.can_edit(), "{name}: {calendar:?}");
    }
}
