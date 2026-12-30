// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use proptest::prelude::*;

use crate::{WebLink, without_tracking_codes};

fn cleaned(url: &str) -> Option<String> {
    without_tracking_codes(&WebLink::parse(url).unwrap()).map(WebLink::into_string)
}

#[test]
fn only_what_was_taken_off_goes() {
    for (from, to) in [
        ("https://u@shop.example:8443/a/b?utm_source=1&q=a+b&&x", "https://u@shop.example:8443/a/b?q=a+b&&x"),
        ("https://shop.example/a?q=1&utm_source=1", "https://shop.example/a?q=1"),
        ("http://shop.example/a?gclid#part", "http://shop.example/a#part"),
        ("https://shop.example/a?utm_source=1&", "https://shop.example/a"),
        ("https://shop.example/a?utm_source=1#top", "https://shop.example/a#top"),
        ("https://shop.example/a#utm_source=1&utm_medium=2", "https://shop.example/a"),
        ("https://shop.example/a?q=1#tab=2&fbclid=3", "https://shop.example/a?q=1#tab=2"),
        ("https://shop.example/a#/page?utm_source=1", "https://shop.example/a#/page"),
        ("https://shop.example/a#/page?x=1&utm_source=1", "https://shop.example/a#/page?x=1"),
        // Before a `?` in the fragment too, so that once is enough.
        ("https://a.example/#utm_id=1?gclid=1", "https://a.example/"),
        ("https://a.example/#utm_id=1&q=2?gclid=1", "https://a.example/#q=2"),
        ("https://a.example/#tab=1&utm_id=2?x=1&gclid=3", "https://a.example/#tab=1?x=1"),
        ("https://a.example/#utm_id=1?x=2", "https://a.example/#?x=2"),
        // A code's own value is no route that signs in.
        ("https://a.example/?mc_eid=7#utm_source=sale/login", "https://a.example/"),
        ("https://a.example/#utm_source=sale/login&tab=2", "https://a.example/#tab=2"),
        ("https://a.example/#utm_source=a!oauth", "https://a.example/"),
    ] {
        assert_eq!(cleaned(from).as_deref(), Some(to), "{from}");
        assert_eq!(cleaned(to), None, "{from}");
    }
}

proptest! {
    #[test]
    fn junk_addresses_never_panic(text in "\\PC{0,200}") {
        for url in [text.clone(), format!("https://a.example/?{text}"), format!("https://a.example/#{text}")] {
            if let Some(link) = WebLink::parse(&url) {
                let _ = without_tracking_codes(&link);
            }
        }
    }
}
