// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use proptest::prelude::*;

use super::*;
use crate::Calendar;

#[test]
fn https_and_webcal_addresses_are_taken_as_https() {
    let a = check_address("  webcal://Cal.Example.org/private/abc123/basic.ics ").unwrap();
    assert_eq!((a.url.as_str(), a.host.as_str()), ("https://Cal.Example.org/private/abc123/basic.ics", "cal.example.org"));
    assert_eq!(check_address("HTTPS://cal.example.org:8443/x.ics?t=1#top").unwrap().host, "cal.example.org");
    assert_eq!(check_address("webcals://[2001:db8::1]:443/x.ics").unwrap().host, "2001:db8::1");
    assert_eq!(check_address("https://cal.example.org./x.ics").unwrap().host, "cal.example.org");
}

#[test]
fn what_is_not_taken_says_why() {
    assert_eq!(check_address("  "), Err(AddressProblem::Empty));
    assert_eq!(check_address("http://cal.example.org/x.ics"), Err(AddressProblem::Plain));
    assert_eq!(check_address("HTTP://cal.example.org/x.ics"), Err(AddressProblem::Plain));
    assert_eq!(check_address("ftp://cal.example.org/x.ics"), Err(AddressProblem::NotWeb));
    assert_eq!(check_address("cal.example.org/x.ics"), Err(AddressProblem::NotWeb));
    assert_eq!(check_address("https://user:pw@cal.example.org/x.ics"), Err(AddressProblem::UserInfo));
    assert_eq!(check_address("https://user@cal.example.org/x.ics"), Err(AddressProblem::UserInfo));
    assert_eq!(check_address("https:///x.ics"), Err(AddressProblem::Malformed));
    assert_eq!(check_address("https://cal.example.org:0/x.ics"), Err(AddressProblem::Malformed));
    assert_eq!(check_address("https://cal.example.org:99999/x.ics"), Err(AddressProblem::Malformed));
    assert_eq!(check_address("https://cal.example.org:80a/x.ics"), Err(AddressProblem::Malformed));
    assert_eq!(check_address("https://cal.example.org/a b.ics"), Err(AddressProblem::Malformed));
    assert_eq!(check_address("https://cal.example.org/a\r\nHost: x"), Err(AddressProblem::Malformed));
    let long = format!("https://cal.example.org/{}", "a".repeat(MAX_ADDRESS));
    assert_eq!(check_address(&long), Err(AddressProblem::TooLong));
    let edge = format!("https://cal.example.org/{}", "a".repeat(MAX_ADDRESS - "https://cal.example.org/".len()));
    assert!(check_address(&edge).is_ok());
}

#[test]
fn the_address_never_shows_in_debug_output() {
    let a = check_address("https://cal.example.org/private/SECRET-TOKEN/x.ics").unwrap();
    assert!(!format!("{a:?}").contains("SECRET"));
    let outcome = SubscriptionOutcome::Changed { text: "SECRET-TOKEN".into(), etag: String::new(), last_modified: String::new() };
    assert!(!format!("{outcome:?}").contains("SECRET"));
}

#[test]
fn a_subscribed_calendar_is_read_only_whatever_its_file_says() {
    let calendar = Calendar { id: 3, name: "Fixtures".into(), subscription: Some(Subscription::new("cal.example.org", 5)), ..Default::default() };
    assert!(!calendar.can_edit() && calendar.is_subscribed());
    let json = serde_json::to_string(&calendar).unwrap();
    assert!(json.contains("cal.example.org") && !json.contains("https"), "{json}");
    // A file that says Edit, or nothing about rights, still reads as read-only.
    let edit = json.replace("\"subscription\"", "\"rights\":\"edit\",\"subscription\"");
    for text in [json, edit] {
        let read: Calendar = serde_json::from_str(&text).unwrap();
        assert!(!read.can_edit(), "{text}");
        assert_eq!(read.subscription.as_ref().map(|s| s.host.as_str()), Some("cal.example.org"));
    }
    // Something odd in place of the subscription is no subscription.
    let odd: Calendar = serde_json::from_str(r#"{"id":1,"name":"x","subscription":42}"#).unwrap();
    assert!(odd.subscription.is_none());
}

proptest! {}
