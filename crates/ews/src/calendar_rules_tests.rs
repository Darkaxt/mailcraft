// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The rules a calendar change keeps on its way to an Exchange server: it names the version it
//! was made to, says only what changed, sends mail only with the owner's yes, and a change the
//! server refuses because the item changed there leaves the server's version.

use std::collections::VecDeque;
use std::future::{Future, ready};
use std::sync::Mutex;

use mailcraft_model::Response;
use mailcraft_model::remote::{EventChangeKind, EventFields, EventOp, EventOutcome, EventResult, EventsUpload};

use crate::directory_run::sync_directory;
use crate::standin::response;

/// A server that answers each request with the next of its answers, and writes the requests down.
pub(super) struct Script {
    answers: Mutex<VecDeque<String>>,
    asked: Mutex<Vec<String>>,
    /// Whether each request may be sent again after a lost connection.
    repeatable: Mutex<Vec<bool>>,
}

impl Script {
    pub(super) fn new(answers: &[String]) -> Self {
        Self { answers: Mutex::new(answers.iter().cloned().collect()), asked: Mutex::new(Vec::new()), repeatable: Mutex::new(Vec::new()) }
    }

    pub(super) fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl crate::http::HttpExchange for Script {
    fn exchange(&self, request: &crate::http::HttpRequest) -> impl Future<Output = Result<crate::http::HttpResponse, crate::http::TransportError>> {
        self.asked.lock().unwrap().push(String::from_utf8_lossy(request.body()).into_owned());
        self.repeatable.lock().unwrap().push(request.is_repeatable());
        let body = self.answers.lock().unwrap().pop_front().unwrap_or_else(|| response("Nothing", ""));
        ready(Ok(crate::http::HttpResponse::new(200, body.into_bytes())))
    }
}
pub(super) fn ok(operation: &str, items: &str) -> String {
    response(
        operation,
        &format!(
            r#"<m:{operation}ResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode><m:Items>{items}</m:Items></m:{operation}ResponseMessage>"#
        ),
    )
}

fn refused(operation: &str, code: &str) -> String {
    response(
        operation,
        &format!(r#"<m:{operation}ResponseMessage ResponseClass="Error"><m:ResponseCode>{code}</m:ResponseCode></m:{operation}ResponseMessage>"#),
    )
}

fn deleted() -> String {
    response(
        "DeleteItem",
        r#"<m:DeleteItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode></m:DeleteItemResponseMessage>"#,
    )
}

/// Send `op` up through `server`: its outcome.
fn push(server: &Script, op: EventOp) -> EventOutcome {
    let client = crate::Client::new("http://127.0.0.1/EWS/Exchange.asmx", crate::Secret::new("test")).unwrap();
    let request = mailcraft_model::sync::EwsDirectoryRequest {
        account: 1,
        email: "ada@example.org".into(),
        changes: Some(EventsUpload { ops: vec![op], ..Default::default() }),
        ..Default::default()
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let result = crate::standin::block_on(sync_directory(&client, server, &request, &cancel, &mut |_| true)).unwrap();
    result.uploaded.unwrap().outcomes.into_iter().next().unwrap()
}

fn update(fields: EventFields) -> EventOp {
    EventOp { kind: EventChangeKind::Update, remote: "e-1".into(), change_key: "ck-1".into(), fields, ..Default::default() }
}

#[test]
fn a_change_names_the_version_it_was_made_to_and_only_what_changed() {
    let server = Script::new(&[ok("UpdateItem", r#"<t:CalendarItem><t:ItemId Id="e-1" ChangeKey="ck-2"/></t:CalendarItem>"#)]);
    let outcome = push(&server, update(EventFields { title: Some("Board".into()), ..Default::default() }));
    assert_eq!((outcome.result, outcome.change_key.as_str()), (EventResult::Done, "ck-2"));
    let asked = server.asked();
    let [sent] = asked.as_slice() else { panic!("{asked:?}") };
    assert!(sent.contains(r#"Id="e-1" ChangeKey="ck-1""#), "{sent}");
    // (Never `AutoResolve`, which overwrites most of what changed there.)
    assert!(sent.contains(r#"ConflictResolution="NeverOverwrite""#), "{sent}");
    assert!(sent.contains("item:Subject"), "{sent}");
    // Nothing else is set, and nothing is cleared.
    assert_eq!(sent.matches("<t:SetItemField>").count(), 1, "{sent}");
    assert!(!sent.contains("DeleteItemField"), "{sent}");
    // Not a meeting the owner said to tell anybody about.
    assert!(sent.contains(r#"SendMeetingInvitationsOrCancellations="SendToNone""#), "{sent}");
}

#[test]
fn a_change_to_an_item_changed_on_the_server_leaves_the_server_s_version() {
    for code in ["ErrorIrresolvableConflict", "ErrorStaleObject"] {
        let server = Script::new(&[refused("UpdateItem", code)]);
        let outcome = push(&server, update(EventFields { title: Some("Board".into()), ..Default::default() }));
        // Refused: the engine puts the server's version back and tells the owner.
        assert_eq!((outcome.result, outcome.error.as_str()), (EventResult::Refused, "it was changed on the server meanwhile"), "{code}");
    }
}

#[test]
fn a_deletion_names_its_version_and_cancels_only_with_the_owner_s_yes() {
    let server = Script::new(&[deleted()]);
    let op = EventOp { kind: EventChangeKind::Delete, remote: "e-1".into(), change_key: "ck-1".into(), ..Default::default() };
    assert_eq!(push(&server, op).result, EventResult::Done);
    let sent = server.asked().concat();
    assert!(sent.contains(r#"ChangeKey="ck-1""#) && sent.contains(r#"SendMeetingCancellations="SendToNone""#), "{sent}");
}

/// A `GetItem` answer: one message for each of `items`, the item whole, or (`None`) an error.
fn whole(items: &[Option<String>]) -> String {
    let messages: String = items
        .iter()
        .map(|item| match item {
            Some(item) => format!(
                r#"<m:GetItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode><m:Items>{item}</m:Items></m:GetItemResponseMessage>"#
            ),
            None => r#"<m:GetItemResponseMessage ResponseClass="Error"><m:ResponseCode>ErrorItemNotFound</m:ResponseCode><m:Items/></m:GetItemResponseMessage>"#.to_owned(),
        })
        .collect();
    response("GetItem", &messages)
}

fn view(items: &str) -> String {
    response(
        "FindItem",
        &format!(
            r#"<m:FindItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode><m:RootFolder IncludesLastItemInRange="true"><t:Items>{items}</t:Items></m:RootFolder></m:FindItemResponseMessage>"#
        ),
    )
}

fn lunch(token: &str) -> EventOp {
    EventOp {
        kind: EventChangeKind::Create,
        token: token.into(),
        fields: EventFields { title: Some("Lunch".into()), ..Default::default() },
        ..Default::default()
    }
}

/// A new event whose making may have reached the server (an answer lost) is looked for by its
/// mark first, in the whole calendar: found, it is not made again.
#[test]
fn a_new_event_already_on_the_server_is_not_made_twice() {
    let found = r#"<t:CalendarItem><t:ItemId Id="e-9" ChangeKey="ck-9"/></t:CalendarItem>"#;
    let server = Script::new(&[view(found)]);
    let outcome = push(&server, lunch("mc-token-1"));
    assert_eq!((outcome.result, outcome.remote.as_str(), outcome.change_key.as_str()), (EventResult::Done, "e-9", "ck-9"));
    let asked = server.asked();
    let [looked] = asked.as_slice() else { panic!("{asked:?}") };
    assert!(looked.contains("<m:Restriction>") && looked.contains("mc-token-1") && !looked.contains("CalendarView"), "{looked}");

    // Not there: made.
    let server =
        Script::new(&[view(""), ok("CreateItem", r#"<t:CalendarItem><t:ItemId Id="e-9" ChangeKey="ck-9"/></t:CalendarItem>"#), ok("UpdateItem", "")]);
    assert_eq!(push(&server, lunch("mc-token-1")).result, EventResult::Done);
    assert!(server.asked().get(1).is_some_and(|sent| sent.contains("<m:CreateItem")));

    // Tried before, and the server can't be asked for it by its mark: not made again blind, and
    // tried again later; after a few tries the owner is told.
    let server = Script::new(&[refused("FindItem", "ErrorInvalidRestriction")]);
    let outcome = push(&server, EventOp { tries: 1, ..lunch("mc-token-1") });
    assert_eq!(outcome.result, EventResult::Failed);
    assert!(server.asked().iter().all(|sent| !sent.contains("<m:CreateItem")));
    let server = Script::new(&[refused("FindItem", "ErrorInvalidRestriction")]);
    let outcome = push(&server, EventOp { tries: 5, ..lunch("mc-token-1") });
    assert_eq!((outcome.result, outcome.error.as_str()), (EventResult::Refused, "the server can't say whether it has this event already"));
    assert!(server.asked().iter().all(|sent| !sent.contains("<m:CreateItem")));
    // So too when its answer can't be read at all.
    let server = Script::new(&["<not xml".to_owned()]);
    let outcome = push(&server, EventOp { tries: 5, ..lunch("mc-token-1") });
    assert_eq!((outcome.result, outcome.error.as_str()), (EventResult::Refused, "the server can't say whether it has this event already"));
    assert!(server.asked().iter().all(|sent| !sent.contains("<m:CreateItem")));
}

fn single_with(id: &str, extra: &str) -> String {
    format!(
        r#"<t:CalendarItem><t:ItemId Id="{id}" ChangeKey="ck-1"/><t:Subject>{id}</t:Subject>{extra}<t:Start>2026-10-14T09:00:00Z</t:Start><t:End>2026-10-14T10:00:00Z</t:End><t:CalendarItemType>Single</t:CalendarItemType></t:CalendarItem>"#
    )
}

/// The notes or the people of an event that the mailbox couldn't keep whole (notes longer than
/// it keeps, somebody with no address it can write, more people than it keeps) are never
/// written back: what is here is less than the server has.
#[test]
fn notes_or_people_not_kept_whole_are_never_written_back() {
    let long = single_with("e-1", &format!(r#"<t:Body BodyType="Text">{}</t:Body>"#, "x".repeat(120_000)));
    let directory_person = single_with(
        "e-1",
        r#"<t:RequiredAttendees><t:Attendee><t:Mailbox><t:Name>Bo</t:Name><t:EmailAddress>/o=Example/ou=Admin/cn=Recipients/cn=bo</t:EmailAddress><t:RoutingType>EX</t:RoutingType></t:Mailbox></t:Attendee></t:RequiredAttendees>"#,
    );
    let many: String = (0..501).map(|n| format!(r#"<t:Attendee><t:Mailbox><t:EmailAddress>p{n}@example.org</t:EmailAddress><t:RoutingType>SMTP</t:RoutingType></t:Mailbox></t:Attendee>"#)).collect();
    let crowd = single_with("e-1", &format!("<t:OptionalAttendees>{many}</t:OptionalAttendees>"));
    let people =
        vec![mailcraft_model::Attendee { address: mailcraft_model::Address::new("Cy", "cy@example.org"), optional: false, response: Response::None }];
    for (server_has, fields) in [
        (long, EventFields { description: Some("Shorter".into()), ..Default::default() }),
        (directory_person, EventFields { attendees: Some(people.clone()), ..Default::default() }),
        (crowd, EventFields { attendees: Some(people.clone()), ..Default::default() }),
    ] {
        let server = Script::new(&[whole(&[Some(server_has)]), ok("UpdateItem", "")]);
        let outcome = push(&server, update(fields));
        assert_eq!(outcome.result, EventResult::Refused, "{outcome:?}");
        assert!(server.asked().iter().all(|sent| !sent.contains("<m:UpdateItem")));
    }
    // What can be kept whole goes.
    let server = Script::new(&[
        whole(&[Some(single_with("e-1", r#"<t:Body BodyType="Text">Short</t:Body>"#))]),
        ok("UpdateItem", r#"<t:CalendarItem><t:ItemId Id="e-1" ChangeKey="ck-2"/></t:CalendarItem>"#),
    ]);
    assert_eq!(push(&server, update(EventFields { description: Some("Shorter".into()), ..Default::default() })).result, EventResult::Done);
}
