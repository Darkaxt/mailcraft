// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

fn o() -> Origin {
    Origin::parse("https://dav.example.org").unwrap()
}
const BASE: &str = "https://dav.example.org/cal/owner/work/";

#[test]
fn refuses_what_is_off_origin() {
    let o = o();
    for href in [
        "https://evil.example.net/cal/",
        "http://dav.example.org/cal/",
        "https://dav.example.org:8443/cal/",
        "https://dav.example.org.evil.net/",
        "//evil.example.net/",
        "https://owner:pw@dav.example.org/",
        "https://dav.example.org@evil.net/",
        "ftp://dav.example.org/",
    ] {
        assert!(o.resolve(BASE, href).is_err(), "{href}");
    }
    assert_eq!(o.resolve(BASE, "https://evil.example.net/"), Err(HrefError::OffOrigin));
    assert_eq!(o.resolve("https://evil.example.net/", "x"), Err(HrefError::OffOrigin));
}

#[test]
fn encoded_separators_and_dot_segments_with_parameters_are_refused() {
    let o = o();
    for href in [
        "/cal/owner/work/..%2F..%2Fother/a.ics",
        "/cal/owner/work/..%2f..%2fother/a.ics",
        "/cal/owner/work/a%5Cb",
        "/cal/owner/work/a%5cb",
        "/cal/owner/work/a%00b",
        "/cal/owner/work/%2e%2e%2Fx",
    ] {
        assert_eq!(o.resolve(BASE, href), Err(HrefError::Malformed), "{href}");
        assert!(!o.is_within(BASE, href), "{href}");
    }
    for href in ["/cal/owner/work/..;/..;/other/a.ics", "/cal/owner/work/.;x/a.ics", "/cal/owner/work/..;a=b"] {
        assert_eq!(o.resolve(BASE, href), Err(HrefError::Escapes), "{href}");
        assert!(!o.is_within(BASE, href), "{href}");
    }
    // A semicolon elsewhere is an ordinary character, and an encoded slash in a query is left alone.
    assert!(o.resolve(BASE, "a;b.ics").is_ok());
    assert!(o.resolve(BASE, "a.ics?x=%2F").is_ok());
}
