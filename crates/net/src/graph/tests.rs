// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Microsoft Graph against a stand-in on loopback. Nothing here leaves this machine.

use std::sync::Arc;

use mailcraft_model::Body;
use mailcraft_model::remote::{EventReminder, EventRepeat, EventWall};
use mailcraft_time::Date;
use proptest::prelude::*;
use serde_json::json;

use super::*;
use crate::fake::{FakeHttp, json_answer};

const TOKEN: &str = "graph.acc-ess_tok.en-0123456789";
/// What Graph says to a message it takes.
const ACCEPTED: &[u8] = b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
const ASTRAY: &str = "Microsoft Graph named a next page that can't be followed";

fn at(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> Timestamp {
    DateTime::new(Date::new(year, month, day).unwrap(), hour, minute, 0).unwrap().to_timestamp(0)
}

/// The stretch of the calendar the tests ask for: October 2026.
fn october() -> (Timestamp, Timestamp) {
    (at(2026, 10, 1, 0, 0), at(2026, 11, 1, 0, 0))
}

fn message() -> Message {
    Message {
        message_id: "mc.1.1@example.org".into(),
        from: Address::new("Ada Lovelace", "ada@example.org"),
        to: vec![Address::new("Bo Marsh", "bo@example.org")],
        cc: vec![Address::new("", "cy@example.org")],
        subject: "Tea on Thursday?".into(),
        date: at(2026, 10, 12, 8, 0),
        body: Body { text: "Four o'clock, the usual place.\n".into(), html: None },
        ..Default::default()
    }
}

/// An answer with a JSON body, and more headers when there are any (each ending in CRLF).
fn answer(status: &str, headers: &str, body: &str) -> Vec<u8> {
    format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
        .into_bytes()
}

/// A refusal as Graph words it.
fn graph_error(code: &str, message: &str) -> String {
    json!({"error": {"code": code, "message": message, "innerError": {"date": "2026-10-12T08:00:00", "request-id": "1234"}}}).to_string()
}

/// One page of a list, naming the next one when there is one.
fn page(entries: Vec<Value>, next: Option<String>) -> Vec<u8> {
    let mut page = json!({"@odata.context": "https://graph.example.org/v1.0/$metadata#users('ada')/calendarView", "value": entries});
    if let Some(next) = next {
        page["@odata.nextLink"] = json!(next);
    }
    json_answer("200 OK", &page.to_string())
}

/// An event with no more than it needs.
fn event(id: &str, subject: &str) -> Value {
    json!({
        "id": id,
        "subject": subject,
        "start": {"dateTime": "2026-10-12T13:00:00.0000000", "timeZone": "UTC"},
        "end": {"dateTime": "2026-10-12T14:00:00.0000000", "timeZone": "UTC"},
    })
}

/// The message in a request to send: what its body is the base64 of.
fn sent_message(request: &str) -> Vec<u8> {
    STANDARD.decode(request.split_once("\r\n\r\n").unwrap().1).unwrap()
}

/// Nothing of the token in what an error says, whole or in pieces.
fn assert_no_token(error: &NetError) {
    let shown = format!("{error} {error:?}");
    assert!((0..TOKEN.len() - 8).all(|from| !shown.contains(&TOKEN[from..from + 8])), "{shown}");
}

#[test]
fn a_message_goes_to_graph_in_base64() {
    let server = FakeHttp::answering(ACCEPTED.to_vec());
    send_at(&server.url(""), TOKEN, &message(), &SendOptions { offset_minutes: Some(120) }).unwrap();
    assert_eq!(server.asked(), 1);
    let request = server.request(0);
    assert!(request.starts_with("POST /v1.0/me/sendMail HTTP/1.1\r\n"), "{request}");
    let (head, body) = request.split_once("\r\n\r\n").unwrap();
    for header in [
        format!("Host: 127.0.0.1:{}", server.port),
        format!("Authorization: Bearer {TOKEN}"),
        "Accept: application/json".into(),
        "Content-Type: text/plain".into(),
        format!("Content-Length: {}", body.len()),
        "User-Agent: MailCraft".into(),
        // Graph's connections are kept open (#276); a send still has a new one of its own.
        "Connection: keep-alive".into(),
    ] {
        assert!(head.contains(&format!("\r\n{header}")), "{header}: {head}");
    }
    // The body is base64 and nothing else: of the message exactly as it is written for the wire.
    assert!(!body.is_empty() && body.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)), "{body}");
    let sent = sent_message(&request);
    assert_eq!(sent, mailcraft_mime_model::write(&message(), &WriteOptions { include_bcc: true, offset_minutes: 120 }));
    let text = String::from_utf8(sent.clone()).unwrap();
    assert!(text.starts_with("Date: Mon, 12 Oct 2026 10:00:00 +0200\r\n") && text.contains("\r\nSubject: Tea on Thursday?\r\n"), "{text}");
    // Nobody gets a blind copy: no such field.
    assert!(!text.to_lowercase().contains("\r\nbcc:"), "{text}");
    let read = mailcraft_mime_model::parse(&sent);
    assert_eq!(
        (read.subject.as_str(), read.from.email.as_str(), read.message_id.as_str()),
        ("Tea on Thursday?", "ada@example.org", "mc.1.1@example.org")
    );
    assert_eq!((read.to, read.cc, read.bcc), (message().to, message().cc, Vec::new()));
    assert_eq!(read.body.text.trim(), "Four o'clock, the usual place.");

    // A message that was never dated is dated as it goes.
    let before = mailcraft_time::now();
    send_at(&server.url(""), TOKEN, &Message { date: 0, ..message() }, &SendOptions::default()).unwrap();
    let dated = mailcraft_mime_model::parse(&sent_message(&server.request(1))).date;
    assert!((before..=mailcraft_time::now()).contains(&dated), "{dated}");
}

#[test]
fn blind_copies_are_named_to_graph_in_the_message() {
    let server = FakeHttp::answering(ACCEPTED.to_vec());
    let blind = vec![Address::new("Eve Hart", "eve@example.org"), Address::new("", "dee@example.org")];
    let message = Message { bcc: blind.clone(), ..message() };
    send_at(&server.url(""), TOKEN, &message, &SendOptions::default()).unwrap();
    // Graph has no envelope: the field is the only way it learns who else the message is for.
    let sent = sent_message(&server.request(0));
    let text = String::from_utf8(sent.clone()).unwrap();
    assert!(text.contains("\r\nBcc: ") && text.contains("eve@example.org") && text.contains("dee@example.org"), "{text}");
    let read = mailcraft_mime_model::parse(&sent);
    assert_eq!((read.to, read.cc, read.bcc), (message.to.clone(), message.cc.clone(), blind.clone()));
    // Once, to everybody: not a second time for those it names.
    assert_eq!(server.asked(), 1);

    // A message for blind copies alone can be sent.
    let only = Message { to: Vec::new(), cc: Vec::new(), ..message };
    send_at(&server.url(""), TOKEN, &only, &SendOptions::default()).unwrap();
    let read = mailcraft_mime_model::parse(&sent_message(&server.request(1)));
    assert_eq!((read.to.len(), read.cc.len(), read.bcc), (0, 0, blind));
}

#[test]
fn nothing_that_was_sent_comes_back_in_an_error() {
    // A careless server: it writes back the token it was shown and the message it was sent, as
    // the name of its refusal and in what it says about it.
    let careless = |n: usize, request: &str| {
        let (head, body) = request.split_once("\r\n\r\n").unwrap();
        let token = head.lines().find_map(|line| line.strip_prefix("Authorization: Bearer ")).unwrap();
        // `RGF0ZTog` is how every message starts: the base64 of `Date: `.
        let code = match n {
            0 => token.to_string(),
            1 => body.get(..8).unwrap().to_string(),
            2 => body.get(..40).unwrap().to_string(),
            3 => "has spaces".to_string(),
            4 => "x".repeat(MAX_CODE + 1),
            5 => "Bcc:eve".to_string(),
            _ => "ErrorAccessDenied".to_string(),
        };
        answer("403 Forbidden", "", &json!({"error": {"code": code, "message": format!("{token} may not send {body}")}}).to_string())
    };
    let server = FakeHttp::start(careless);
    let secret = Message { bcc: vec![Address::new("", "eve@example.org")], subject: "The secret plan".into(), ..message() };
    for n in 0..7 {
        let error = send_at(&server.url(""), TOKEN, &secret, &SendOptions::default()).unwrap_err();
        let named = if n == 6 { " (ErrorAccessDenied)" } else { "" };
        assert_eq!(error, NetError::Forbidden(format!("this account may not send through Microsoft Graph{named}")), "{n}");
        assert_no_token(&error);
    }
    assert!(server.request(1).split_once("\r\n\r\n").unwrap().1.starts_with("RGF0ZTog"));
    // The same of a list, where only the token went out.
    let server = FakeHttp::start(careless);
    let (from, to) = october();
    let error = events_at(&server.url(""), TOKEN, from, to).unwrap_err();
    assert_eq!(error, NetError::Forbidden("this account may not read its calendar through Microsoft Graph".into()));
    assert_no_token(&error);
}

#[test]
fn only_graph_itself_is_ever_followed_to() {
    let graph = Graph::at(GRAPH, TOKEN).unwrap();
    assert_eq!((graph.base.host.as_str(), graph.base.secure, graph.base.port), ("graph.microsoft.com", true, 0));
    assert_eq!(graph.url(SEND_MAIL), Url { host: "graph.microsoft.com".into(), port: 0, secure: true, path: "/v1.0/me/sendMail".into() });
    let current = graph.url("/v1.0/me/contacts?$top=50");
    let next = |link: &Value| graph.next_page(link, &current);

    let followed = next(&json!("https://graph.microsoft.com/v1.0/me/contacts?%24top=50&%24skip=50")).unwrap();
    assert_eq!(
        (followed.host.as_str(), followed.secure, followed.path.as_str()),
        ("graph.microsoft.com", true, "/v1.0/me/contacts?%24top=50&%24skip=50")
    );
    assert!(next(&json!("https://GRAPH.Microsoft.com:443/v1.0/users('ada')/contacts?$skiptoken=abc")).is_ok());
    assert!(next(&json!(format!("https://graph.microsoft.com/v1.0/me/contacts?$skiptoken={}", "a".repeat(5_000)))).is_ok());

    for astray in [
        json!("https://graph.microsoft.com.evil.example/v1.0/me/contacts?$skip=50"),
        json!("https://evil.example/v1.0/me/contacts?$skip=50"),
        json!("https://graph.microsoft.com@evil.example/v1.0/me/contacts?$skip=50"),
        json!("https://evil.example/https://graph.microsoft.com/v1.0/me/contacts"),
        json!("https://evil.example/?https://graph.microsoft.com/v1.0/me/contacts"),
        json!("https://graph.microsoft.com:8443/v1.0/me/contacts?$skip=50"),
        json!("https://graph.microsoft.com./v1.0/me/contacts?$skip=50"),
        json!("https://xgraph.microsoft.com/v1.0/me/contacts?$skip=50"),
        json!("https://microsoft.com/v1.0/me/contacts?$skip=50"),
        // Not encrypted, even to the right name.
        json!("http://graph.microsoft.com/v1.0/me/contacts?$skip=50"),
        json!("http://127.0.0.1/v1.0/me/contacts?$skip=50"),
        json!("http://localhost:443/v1.0/me/contacts?$skip=50"),
        // Not a whole address.
        json!("//evil.example/v1.0/me/contacts"),
        json!("/v1.0/me/contacts?$skip=50"),
        json!("graph.microsoft.com/v1.0/me/contacts?$skip=50"),
        json!("javascript:alert(1)"),
        json!(""),
        // The page it stands on: a list that goes in a circle.
        json!("https://graph.microsoft.com/v1.0/me/contacts?$top=50"),
        // Nothing that could say more than an address.
        json!("https://graph.microsoft.com/v1.0/me/contacts?$skip=50\r\nHost: evil.example"),
        json!("https://graph.microsoft.com/v1.0/me/contacts?$skip=50 HTTP/1.1"),
        json!("https://graph.microsoft.com/v1.0/me/contacts?x=é"),
        json!(format!("https://graph.microsoft.com/v1.0/me/contacts?$skiptoken={}", "a".repeat(http::MAX_LONG_URL))),
        // Not text at all.
        json!(42),
        json!(true),
        json!(["https://graph.microsoft.com/v1.0/me/contacts?$skip=50"]),
        json!({"href": "https://graph.microsoft.com/v1.0/me/contacts?$skip=50"}),
    ] {
        assert_eq!(next(&astray), Err(nonsense(ASTRAY)), "{astray}");
    }
}

/// A meeting with everything about it that is read.
fn meeting() -> Value {
    json!({
        "@odata.etag": "W/\"ZlnW4RIAV06KYYwlrfNZvQAALfZeRQ==\"",
        "id": "AAMkAGI1-meeting_1=",
        "iCalUId": "040000008200E00074C5B7101A82E00800000000",
        "changeKey": "ZlnW4RIAV06KYYwlrfNZvQAALfZeRQ==",
        "subject": "Budget review",
        "bodyPreview": "Agenda: 1. Numbers",
        "body": {"contentType": "text", "content": "Agenda:\r\n1. Numbers\r\n2. Questions\r\n"},
        "start": {"dateTime": "2026-10-12T13:00:00.0000000", "timeZone": "UTC"},
        "end": {"dateTime": "2026-10-12T14:30:00.0000000", "timeZone": "UTC"},
        "isAllDay": false,
        "isCancelled": false,
        "location": {"displayName": "Room 4", "locationType": "default", "uniqueId": "Room 4"},
        "organizer": {"emailAddress": {"name": "Bo Marsh", "address": "bo@example.org"}},
        "attendees": [
            {"type": "required", "status": {"response": "none", "time": "0001-01-01T00:00:00Z"}, "emailAddress": {"name": "Ada Lovelace", "address": "ada@example.org"}},
            {"type": "optional", "status": {"response": "tentativelyAccepted", "time": "2026-10-02T09:00:00Z"}, "emailAddress": {"name": "Cy", "address": "cy@example.org"}},
            {"type": "required", "status": {"response": "declined"}, "emailAddress": {"name": "Dee", "address": "dee@example.org"}},
            {"type": "resource", "status": {"response": "accepted"}, "emailAddress": {"name": "Room 4", "address": "room4@example.org"}},
            {"type": "required", "status": {"response": "notResponded"}, "emailAddress": {"name": "Bo Marsh", "address": "bo@example.org"}},
        ],
        "responseStatus": {"response": "accepted", "time": "2026-10-01T08:00:00Z"},
        "showAs": "tentative",
        "sensitivity": "private",
        "type": "occurrence",
        "seriesMasterId": "AAMkAGI1-series=",
        "lastModifiedDateTime": "2026-10-01T08:00:05.1234567Z",
        "isReminderOn": true,
        "reminderMinutesBeforeStart": 15,
        "webLink": "https://outlook.example.org/owa/?itemid=AAMk",
    })
}

/// JSON of any shape, with the names Graph uses among its keys and the words it uses among its values.
fn any_json() -> impl Strategy<Value = Value> {
    let name = prop_oneof![
        proptest::sample::select(vec![
            "value",
            "@odata.nextLink",
            "@odata.etag",
            "error",
            "code",
            "message",
            "id",
            "iCalUId",
            "changeKey",
            "subject",
            "bodyPreview",
            "body",
            "contentType",
            "content",
            "start",
            "end",
            "dateTime",
            "timeZone",
            "isAllDay",
            "isCancelled",
            "location",
            "displayName",
            "organizer",
            "attendees",
            "emailAddress",
            "name",
            "address",
            "type",
            "status",
            "response",
            "responseStatus",
            "showAs",
            "sensitivity",
            "seriesMasterId",
            "lastModifiedDateTime",
            "isReminderOn",
            "reminderMinutesBeforeStart",
            "givenName",
            "surname",
            "emailAddresses",
            "businessPhones",
            "homePhones",
            "mobilePhone",
            "businessAddress",
            "homeAddress",
            "otherAddress",
            "street",
            "city",
            "state",
            "postalCode",
            "countryOrRegion",
            "birthday",
            "personalNotes",
            "businessHomePage",
        ])
        .prop_map(str::to_string),
        "\\PC{0,6}",
    ];
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<u64>().prop_map(Value::from),
        any::<f64>().prop_map(|number| json!(number)),
        any::<String>().prop_map(Value::from),
        "[0-9]{1,5}-[0-9]{1,3}-[0-9]{1,3}[T ][0-9]{1,3}:[0-9]{1,3}(:[0-9]{1,3})?(\\.[0-9]{0,9})?(Z|[+-][0-9]{1,4}(:[0-9]{1,3})?)?"
            .prop_map(Value::from),
        proptest::sample::select(vec![
            "UTC",
            "utc",
            "Pacific Standard Time",
            "text",
            "html",
            "accepted",
            "declined",
            "tentativelyAccepted",
            "optional",
            "private",
            "oof",
            "occurrence",
            "seriesMaster",
            "e-1",
            "ada@example.org",
            "2026-10-12T13:00:00.0000000",
            "2026-10-12T14:00:00Z",
            "2026-10-12",
            "https://graph.microsoft.com/v1.0/me/contacts?$skip=50",
            "https://evil.example/next",
        ])
        .prop_map(Value::from),
    ];
    leaf.prop_recursive(5, 64, 8, move |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
            proptest::collection::vec((name.clone(), inner), 0..10).prop_map(|members| Value::Object(members.into_iter().collect())),
        ]
    })
}

proptest! {
    #[test]
    fn arbitrary_pages_never_panic(page in any_json(), noise in proptest::collection::vec(any::<u8>(), 0..300)) {
        let _ = page_of(&noise);
        let graph = Graph::at(GRAPH, TOKEN).unwrap();
        if let Ok(page) = page_of(page.to_string().as_bytes()) {
            for entry in &page.entries {
                let _ = event_of(entry);
                let _ = contact_of(entry);
            }
            // Whatever a page names as the next one, only Graph is followed to.
            if let Some(Ok(next)) = page.next.as_ref().map(|link| graph.next_page(link, &graph.url(CONTACTS))) {
                prop_assert!(next.secure && next.host.eq_ignore_ascii_case("graph.microsoft.com") && matches!(next.port, 0 | 443));
            }
        }
    }

    #[test]
    fn any_next_page_is_on_graph_or_refused(link in "(https?://)?(graph\\.microsoft\\.com|GRAPH\\.Microsoft\\.COM|evil\\.example|127\\.0\\.0\\.1|localhost)?(\\.evil\\.example|@evil\\.example|:443|:80|:8443|\\.)?(/v1\\.0/me/contacts)?(\\?\\$skip=[0-9]{1,3})?\\PC{0,8}") {
        let graph = Graph::at(GRAPH, TOKEN).unwrap();
        if let Ok(next) = graph.next_page(&json!(link), &graph.url(CONTACTS)) {
            prop_assert!(next.secure && next.host.eq_ignore_ascii_case("graph.microsoft.com") && matches!(next.port, 0 | 443), "{}", link);
            prop_assert!(link.to_ascii_lowercase().starts_with("https://graph.microsoft.com"), "{}", link);
        }
    }
}

/// What a request's body says, as JSON.
fn body_of(request: &str) -> Value {
    serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
}

/// A mark as a new event is sent with.
const MARK: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

fn create(fields: EventFields) -> EventOp {
    EventOp { kind: EventChangeKind::Create, event: 7, token: MARK.into(), fields, ..Default::default() }
}

fn update(remote: &str, fields: EventFields) -> EventOp {
    EventOp { kind: EventChangeKind::Update, event: 8, remote: remote.into(), fields, ..Default::default() }
}

fn delete(remote: &str) -> EventOp {
    EventOp { kind: EventChangeKind::Delete, event: 9, remote: remote.into(), ..Default::default() }
}

fn upload(ops: Vec<EventOp>) -> EventsUpload {
    EventsUpload { account: 3, email: "ada@example.org".into(), ops, ..Default::default() }
}

/// What Graph says to a deletion it carried out.
const DELETED: &[u8] = b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n";

#[test]
fn events_made_changed_and_deleted_here_are_written_to_graph() {
    let server = FakeHttp::start(|n, _| {
        match n {
        0 => json_answer(
            "201 Created",
            &json!({"@odata.etag": "W/\"ck-new==\"", "id": "AAMk-new=", "changeKey": "ck-new==", "iCalUId": "0400-uid", "subject": "Lunch", "transactionId": MARK})
                .to_string(),
        ),
        1 => json_answer("200 OK", &json!({"@odata.etag": "W/\"ck-2==\"", "id": "AAMk/1+x=", "subject": "Budget review"}).to_string()),
        _ => DELETED.to_vec(),
    }
    });
    // 16:00 to 16:30 UTC, which is noon in New York in October.
    let lunch = EventFields {
        title: Some("Lunch".into()),
        location: Some("Canteen".into()),
        description: Some("Bring\nthe numbers.".into()),
        time: Some(EventTime { start: at(2026, 10, 15, 16, 0), end: at(2026, 10, 15, 16, 30), all_day: false }),
        show_as: Some(ShowAs::Busy),
        private: Some(false),
        reminder: Some(EventReminder { on: true, minutes: 15 }),
        ..Default::default()
    };
    let moved =
        EventFields { time: Some(EventTime { start: at(2026, 10, 14, 13, 0), end: at(2026, 10, 14, 14, 0), all_day: false }), ..Default::default() };
    let ops = vec![create(lunch), update("AAMk/1+x=", moved), delete("AAMk-2=")];
    let uploaded = push_events_at(&server.url(""), TOKEN, &upload(ops.clone()), &EventOptions::default());
    assert_eq!((uploaded.account, uploaded.email.as_str(), uploaded.token_refused, server.asked()), (3, "ada@example.org", false, 3));

    // A new event: everything about it, with the mark that keeps a second try from making a second one.
    let request = server.request(0);
    assert!(request.starts_with("POST /v1.0/me/events HTTP/1.1\r\n"), "{request}");
    for header in [
        format!("Authorization: Bearer {TOKEN}\r\n"),
        "Accept: application/json\r\n".into(),
        "Content-Type: application/json\r\n".into(),
        "Prefer: outlook.timezone=\"UTC\", outlook.body-content-type=\"text\"\r\n".into(),
    ] {
        assert!(request.contains(&header), "{header:?}: {request}");
    }
    assert_eq!(
        body_of(&request),
        json!({
            "subject": "Lunch",
            "location": {"displayName": "Canteen"},
            "body": {"contentType": "text", "content": "Bring\nthe numbers."},
            "start": {"dateTime": "2026-10-15T16:00:00", "timeZone": "UTC"},
            "end": {"dateTime": "2026-10-15T16:30:00", "timeZone": "UTC"},
            "isAllDay": false,
            "showAs": "busy",
            "sensitivity": "normal",
            "isReminderOn": true,
            "reminderMinutesBeforeStart": 15,
            "transactionId": MARK,
        })
    );
    // A change: to the event by its id (as part of an address), and only what changed.
    let request = server.request(1);
    assert!(request.starts_with("PATCH /v1.0/me/events/AAMk%2F1%2Bx%3D HTTP/1.1\r\n"), "{request}");
    assert_eq!(
        body_of(&request),
        json!({"start": {"dateTime": "2026-10-14T13:00:00", "timeZone": "UTC"}, "end": {"dateTime": "2026-10-14T14:00:00", "timeZone": "UTC"}, "isAllDay": false})
    );
    // A deletion: nothing but the event's id.
    let request = server.request(2);
    assert!(request.starts_with("DELETE /v1.0/me/events/AAMk-2%3D HTTP/1.1\r\n"), "{request}");
    assert!(request.ends_with("\r\n\r\n") && !request.to_lowercase().contains("content-length") && !request.contains("Content-Type"), "{request}");

    // What Graph said: the new event's id, change key and UID; the changed one's new change key.
    let said: Vec<_> =
        uploaded.outcomes.iter().map(|o| (o.result, o.remote.as_str(), o.change_key.as_str(), o.uid.as_str(), o.error.as_str())).collect();
    assert_eq!(
        said,
        [
            (EventResult::Done, "AAMk-new=", "ck-new==", "0400-uid", ""),
            (EventResult::Done, "AAMk/1+x=", "W/\"ck-2==\"", "", ""),
            (EventResult::Done, "", "", "", ""),
        ]
    );
    // Each outcome carries what was asked, for the mailbox to tell what it was about.
    assert_eq!(uploaded.outcomes.iter().map(|o| o.op.clone()).collect::<Vec<_>>(), ops);
}

/// A series as Graph has it, repeating as `recurrence` says.
fn series(id: &str, subject: &str, recurrence: Value) -> Value {
    let mut entry = event(id, subject);
    entry["type"] = json!("seriesMaster");
    entry["recurrence"] = recurrence;
    entry
}

/// One occurrence of the series `of`, an hour from `hour` on a day of October 2026.
fn occurrence(id: &str, of: &str, day: u8, hour: u8, kind: &str) -> Value {
    json!({
        "id": id,
        "subject": "Stand-up",
        "type": kind,
        "seriesMasterId": of,
        "start": {"dateTime": format!("2026-10-{day:02}T{hour:02}:00:00.0000000"), "timeZone": "UTC"},
        "end": {"dateTime": format!("2026-10-{day:02}T{:02}:00:00.0000000", hour + 1), "timeZone": "UTC"},
        "originalStart": format!("2026-10-{day:02}T13:00:00Z"),
        "categories": ["Team", "Team", 7, " Red category "],
    })
}

fn weekly() -> Value {
    json!({
        "pattern": {"type": "weekly", "interval": 2, "daysOfWeek": ["wednesday", "monday"], "firstDayOfWeek": "sunday", "index": "first", "month": 0, "dayOfMonth": 0},
        "range": {"type": "endDate", "startDate": "2026-10-05", "endDate": "2026-12-23", "recurrenceTimeZone": "Eastern Standard Time", "numberOfOccurrences": 0},
    })
}

#[test]
fn meetings_series_and_answers_are_written_as_graph_takes_them() {
    let server = FakeHttp::start(|n, _| match n {
        0 | 1 => json_answer("201 Created", r#"{"id":"made","changeKey":"ck"}"#),
        2 | 5 => json_answer("200 OK", r#"{"id":"e-1","changeKey":"ck"}"#),
        _ => ACCEPTED.to_vec(),
    });
    let day = Date::new(2026, 10, 12).unwrap();
    let clock = |hour: u8| DateTime::new(day, hour, 0, 0).unwrap();
    let invited = vec![
        Attendee { address: Address::new("Bo Marsh", "bo@example.org"), ..Default::default() },
        Attendee { address: Address::new("", "cy@example.org"), optional: true, response: Response::Accepted },
        // Nobody is invited twice, and somebody without an address can't be.
        Attendee { address: Address::new("Bo again", "BO@example.org"), ..Default::default() },
        Attendee { address: Address::new("Room 4", ""), ..Default::default() },
    ];
    let meeting = EventFields {
        title: Some("Sync".into()),
        time: Some(EventTime { start: at(2026, 10, 12, 16, 0), end: at(2026, 10, 12, 17, 0), all_day: false }),
        wall: Some(EventWall { start: clock(9), end: clock(10) }),
        repeat: Some(EventRepeat { rule: Some(Recurrence { freq: Freq::Weekly, interval: 1, ..Default::default() }), first: day }),
        attendees: Some(invited),
        categories: Some(vec!["Team".into(), " team ".into(), "Red category".into()]),
        ..Default::default()
    };
    let respond = |response: Response, send: bool| EventOp {
        kind: EventChangeKind::Respond,
        event: 9,
        remote: "e-9".into(),
        response,
        send,
        comment: "Running late".into(),
        ..Default::default()
    };
    let ops = vec![
        create(meeting.clone()),
        EventOp { calendar: "cal/2=".into(), ..create(EventFields { title: Some("Elsewhere".into()), ..Default::default() }) },
        update("e-1", EventFields { repeat: Some(EventRepeat { rule: None, first: day }), attendees: Some(Vec::new()), ..Default::default() }),
        EventOp { cancel: true, comment: "Sorry,\nsomething came up.".into(), ..delete("e-2") },
        respond(Response::Accepted, true),
        update("e-1", EventFields { categories: Some(Vec::new()), ..Default::default() }),
        respond(Response::Tentative, true),
        respond(Response::Declined, false),
        respond(Response::None, true),
    ];
    let options = EventOptions { zone: "Pacific Standard Time".into(), ..Default::default() };
    let uploaded = push_events_at(&server.url(""), TOKEN, &upload(ops), &options);
    assert_eq!(server.asked(), 8);
    // A series with people invited: by the clock in the owner's zone, with its rule and who is asked.
    assert_eq!(
        body_of(&server.request(0)),
        json!({
            "subject": "Sync",
            "start": {"dateTime": "2026-10-12T09:00:00", "timeZone": "Pacific Standard Time"},
            "end": {"dateTime": "2026-10-12T10:00:00", "timeZone": "Pacific Standard Time"},
            "isAllDay": false,
            "recurrence": {
                "pattern": {"type": "weekly", "interval": 1, "daysOfWeek": ["monday"], "firstDayOfWeek": "monday"},
                "range": {"type": "noEnd", "startDate": "2026-10-12", "recurrenceTimeZone": "Pacific Standard Time"},
            },
            "attendees": [
                {"emailAddress": {"address": "bo@example.org", "name": "Bo Marsh"}, "type": "required"},
                {"emailAddress": {"address": "cy@example.org", "name": ""}, "type": "optional"},
            ],
            "categories": ["Team", "Red category"],
            "transactionId": MARK,
        })
    );
    // In another calendar of the account.
    assert!(server.request(1).starts_with("POST /v1.0/me/calendars/cal%2F2%3D/events HTTP/1.1\r\n"), "{}", server.request(1));
    // No longer a series, and nobody invited any more.
    assert_eq!(body_of(&server.request(2)), json!({"recurrence": null, "attendees": []}));
    // Called off, with the owner's note; answered, with or without telling the organizer.
    assert!(server.request(3).starts_with("POST /v1.0/me/events/e-2/cancel HTTP/1.1\r\n"), "{}", server.request(3));
    assert_eq!(body_of(&server.request(3)), json!({"comment": "Sorry,\nsomething came up."}));
    assert!(server.request(4).starts_with("POST /v1.0/me/events/e-9/accept HTTP/1.1\r\n"), "{}", server.request(4));
    assert_eq!(body_of(&server.request(4)), json!({"comment": "Running late", "sendResponse": true}));
    assert_eq!(body_of(&server.request(5)), json!({"categories": []}));
    assert!(server.request(6).starts_with("POST /v1.0/me/events/e-9/tentativelyAccept HTTP/1.1\r\n"), "{}", server.request(6));
    assert!(server.request(7).starts_with("POST /v1.0/me/events/e-9/decline HTTP/1.1\r\n"), "{}", server.request(7));
    assert_eq!(body_of(&server.request(7)), json!({"comment": "", "sendResponse": false}));
    let said: Vec<_> = uploaded.outcomes.iter().map(|o| o.result).collect();
    assert_eq!(said[..8], [EventResult::Done; 8]);
    // An answer that is none is no question Graph can be asked.
    assert_eq!((said[8], uploaded.outcomes[8].error.as_str()), (EventResult::Refused, "the change doesn't say which event it is about"));

    // A rule Graph has no way of saying is refused before anything is sent; so nobody is written to.
    let odd = EventRepeat { rule: Some(Recurrence { freq: Freq::Monthly, interval: 1, nth: Some(5), ..Default::default() }), first: day };
    let server = FakeHttp::answering(json_answer("201 Created", r#"{"id":"made"}"#));
    let uploaded = push_events_at(&server.url(""), TOKEN, &upload(vec![create(EventFields { repeat: Some(odd), ..meeting.clone() })]), &options);
    assert_eq!((server.asked(), uploaded.outcomes[0].result), (0, EventResult::Refused));
    assert_eq!(uploaded.outcomes[0].error, "it repeats in a way Microsoft 365 has no way of keeping");
    // A zone Graph doesn't know: once more by the instant, in UTC.
    let server = FakeHttp::start(|n, _| match n {
        0 => answer("400 Bad Request", "", &graph_error("TimeZoneNotSupportedException", "A valid TimeZone value must be specified.")),
        _ => json_answer("201 Created", r#"{"id":"made"}"#),
    });
    let uploaded =
        push_events_at(&server.url(""), TOKEN, &upload(vec![create(meeting)]), &EventOptions { zone: "Nowhere/Land".into(), ..Default::default() });
    assert_eq!((server.asked(), uploaded.outcomes[0].result), (2, EventResult::Done));
    let again = body_of(&server.request(1));
    assert_eq!(again["start"], json!({"dateTime": "2026-10-12T16:00:00", "timeZone": "UTC"}));
    assert_eq!(again["recurrence"]["range"]["recurrenceTimeZone"], "UTC");
}

// ---- time zones ----

fn clock(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> DateTime {
    DateTime::new(Date::new(year, month, day).unwrap(), hour, minute, 0).unwrap()
}

/// Graph's requests go on connections kept open (#276): reads one after another on one, and
/// what would happen twice on a new one of its own, with the token on every request.
#[test]
fn graph_requests_reuse_their_connection() {
    use crate::fake::{FakeKeptHttp, Kept, kept_answer};

    let server = FakeKeptHttp::start(|_, _, _| Kept::Answer(kept_answer("200 OK", r#"{"value":[]}"#)));
    let graph = Graph::at(&server.url(""), TOKEN).unwrap();
    for _ in 0..4 {
        assert_eq!(graph.ask(&graph.url(CONTACTS), "GET", &[], None, ASK_TIMEOUT, MAX_PAGE).unwrap().status, 200);
    }
    assert_eq!((server.connections(), server.asked()), (1, 4));
    graph.ask(&graph.url(SEND_MAIL), "POST", &[("Content-Type", "text/plain")], Some("aGk="), SEND_TIMEOUT, MAX_PAGE).unwrap();
    assert_eq!(server.connections(), 2, "a send has a connection of its own");
    // By the ground rules of mail a $batch of reads may go on one that waited; a move may not.
    let read = graph.call(pace::Kind::Read, &graph.url("/v1.0/$batch"), "POST", &[], Some("{}"), ASK_TIMEOUT, MAX_PAGE).unwrap();
    assert_eq!((read.status, server.connections()), (200, 2));
    graph.call(pace::Kind::Once, &graph.url("/v1.0/me/messages/AAMk/move"), "POST", &[], Some("{}"), ASK_TIMEOUT, MAX_PAGE).unwrap();
    assert_eq!(server.connections(), 3);
    assert_eq!(graph.requests_asked(), 7);
    for n in 0..7 {
        assert!(server.request(n).contains(&format!("Authorization: Bearer {TOKEN}\r\n")), "{}", server.request(n));
    }
}

#[test]
fn an_encrypted_message_with_a_bcc_recipient_who_has_no_message_of_their_own_is_refused() {
    // (#2222: checked whole, as SMTP and Exchange do, before anything goes.)
    use mailcraft_model::digital_signature::SignatureFormat;
    use mailcraft_model::encrypting::{BlindCopy, EncryptTo, Encryption};
    let server = FakeHttp::answering(ACCEPTED.to_vec());
    let sealed = || mailcraft_model::Original::new(mailcraft_mime::smime_enveloped(&[0x30, 0x03, 0x02, 0x01, 0x01]).unwrap()).unwrap();
    let message = Message {
        bcc: vec![Address::new("", "erin@example.org"), Address::new("", "finn@example.org")],
        encrypt: Some(true),
        encrypt_with: Some(Encryption {
            format: SignatureFormat::Smime,
            recipients: vec![EncryptTo { address: "bo@example.org".into(), fingerprint: "AB".into(), key: Arc::new(vec![1]), own: false }],
            own_address: "owner@example.org".into(),
        }),
        original: Some(sealed()),
        blind_copies: vec![BlindCopy { address: "erin@example.org".into(), original: sealed() }],
        ..message()
    };
    match send_at(&server.url(""), TOKEN, &message, &SendOptions::default()) {
        Err(NetError::Config(why)) => assert!(why.to_string().contains("Encrypted"), "{why}"),
        other => panic!("expected it refused, got {other:?}"),
    }
}
