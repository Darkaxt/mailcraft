// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

fn o() -> Origin {
    Origin::parse("https://dav.example.org").unwrap()
}
const BASE: &str = "https://dav.example.org/cal/owner/";
const NS: &str = "xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\" xmlns:card=\"urn:ietf:params:xml:ns:carddav\" xmlns:a=\"http://apple.com/ns/ical/\" xmlns:cs=\"http://calendarserver.org/ns/\"";

fn ms(inner: &str) -> Multistatus {
    Multistatus::parse(format!("<d:multistatus {NS}>{inner}</d:multistatus>").as_bytes(), &o(), BASE).unwrap()
}
fn prop(href: &str, props: &str) -> String {
    format!("<d:response><d:href>{href}</d:href><d:propstat><d:prop>{props}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>")
}

#[test]
fn reads_a_calendar_collection() {
    let m = ms(&prop(
        "/cal/owner/work/",
        "<d:resourcetype><d:collection/><c:calendar/></d:resourcetype><d:displayname>  Work </d:displayname><a:calendar-color>#FF8800FF</a:calendar-color>\
         <c:supported-calendar-component-set><c:comp name=\"vevent\"/><c:comp name=\"VTODO\"/></c:supported-calendar-component-set>\
         <d:supported-report-set><d:supported-report><d:report><d:sync-collection/></d:report></d:supported-report><d:supported-report><d:report><c:calendar-multiget/></d:report></d:supported-report></d:supported-report-set>\
         <d:current-user-privilege-set><d:privilege><d:read/></d:privilege><d:privilege><d:write-content/></d:privilege></d:current-user-privilege-set>\
         <cs:getctag>ct-1</cs:getctag><d:sync-token>tok-9</d:sync-token>",
    ));
    let e = m.entries.first().unwrap();
    assert_eq!(e.href, "https://dav.example.org/cal/owner/work/");
    assert!(e.is_collection && e.is_calendar && !e.is_addressbook && e.holds_events() && e.supports_sync());
    assert_eq!((e.display_name.as_deref(), e.color), (Some("Work"), Some([255, 136, 0])));
    assert_eq!(e.components.as_deref(), Some(&["VEVENT".to_owned(), "VTODO".to_owned()][..]));
    assert_eq!((e.read_only, e.ctag.as_deref(), e.sync_token.as_deref()), (Some(false), Some("ct-1"), Some("tok-9")));
}

#[test]
fn off_origin_responses_are_skipped_and_counted() {
    let m = ms(&format!(
        "{}{}{}",
        prop("https://evil.example.net/cal/owner/x.ics", "<d:getetag>\"1\"</d:getetag>"),
        prop("/cal/owner/a.ics", "<d:getetag>\"2\"</d:getetag>"),
        prop("/../x", "<d:getetag>\"3\"</d:getetag>")
    ));
    assert_eq!(m.entries.len(), 1);
    assert_eq!(m.skipped, 2);
    assert_eq!(m.entries[0].etag.as_deref(), Some("\"2\""));
}

#[test]
fn hostile_documents_are_refused_whole() {
    let o = o();
    for doc in [
        "",
        "not xml",
        "<d:multistatus xmlns:d=\"DAV:\"><d:response>",
        "<!DOCTYPE x [<!ENTITY a \"b\">]><d:multistatus xmlns:d=\"DAV:\"/>",
        "<d:propfind xmlns:d=\"DAV:\"/>",
    ] {
        assert!(Multistatus::parse(doc.as_bytes(), &o, BASE).is_err(), "{doc:?}");
    }
    assert!(Multistatus::parse(b"<d:multistatus xmlns:d=\"DAV:\"/>", &o, "https://evil.example.net/").is_err());
    assert!(status_code("HTTP/1.1 700 x").is_none() && status_code("200").is_none());
}
