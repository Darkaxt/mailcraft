// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::href::TrustedOrigin;
use crate::http::Method;
use crate::http::Secret;

const COLL: &str = "https://dav.example.org/cal/owner/work/";

fn ep() -> Endpoint {
    Endpoint::new(TrustedOrigin::from_account_settings("https://dav.example.org").unwrap(), Some(Secret::basic("u", "p").unwrap().into()))
}

#[test]
fn no_request_is_built_for_another_origin_so_no_credential_leaves() {
    let e = ep();
    for url in ["https://evil.example.net/", "http://dav.example.org/", "https://dav.example.org:8443/"] {
        assert!(e.propfind_principal(url).is_err(), "{url}");
        assert!(e.get(url).is_err());
        assert!(e.options(url).is_err());
    }
    assert!(e.put_change(Kind::Calendar, COLL, "https://evil.example.net/cal/owner/work/a.ics", "\"1\"", "x").is_err());
    assert!(e.delete(COLL, "/cal/owner/other/a.ics", "\"1\"").is_err());
    assert!(e.put_create(Kind::Calendar, "https://evil.example.net/cal/owner/work/", "a", "x").is_err());
}

#[test]
fn changes_and_deletes_carry_if_match_and_checked_etags() {
    let e = ep();
    let longest = format!("\"{}\"", "x".repeat(MAX_TOKEN - 2));
    for etag in ["\"abc\"", "W/\"abc\"", "\"a,b\"", "\"\"", "\"é\"", "\"\u{85}\"", longest.as_str()] {
        let r = e.put_change(Kind::Calendar, COLL, "/cal/owner/work/a.ics", etag, "BEGIN:VCALENDAR").unwrap();
        assert_eq!(r.field("if-match"), Some(etag), "{etag:?}");
        assert!(r.field("if-none-match").is_none());
        let d = e.delete(COLL, "/cal/owner/work/a.ics", etag).unwrap();
        assert_eq!((d.method(), d.field("if-match")), (Method::Delete, Some(etag)), "{etag:?}");
    }

    let too_long = format!("\"{}\"", "x".repeat(MAX_TOKEN - 1));
    for etag in [
        "",
        "*",
        "\"stale\", *",
        "\"one\", \"two\"",
        "abc",
        "\"abc",
        "abc\"",
        "\"a\"b\"",
        "w/\"abc\"",
        " W/\"abc\"",
        "W/\"abc\" ",
        "\"a b\"",
        "\"a\r\nb\"",
        "\"a\0b\"",
        too_long.as_str(),
    ] {
        assert_eq!(
            e.put_change(Kind::Calendar, COLL, "/cal/owner/work/a.ics", etag, "x").unwrap_err(),
            RequestError::Invalid,
            "PUT accepted {etag:?}"
        );
        assert_eq!(e.delete(COLL, "/cal/owner/work/a.ics", etag).unwrap_err(), RequestError::Invalid, "DELETE accepted {etag:?}");
    }

    let big = "a".repeat(MAX_RESOURCE + 1);
    assert_eq!(e.put_change(Kind::Calendar, COLL, "/cal/owner/work/a.ics", "\"1\"", &big).unwrap_err(), RequestError::TooLarge);
}
