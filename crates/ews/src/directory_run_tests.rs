// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a calendar run makes of an upload and of what a server answers.

use std::sync::Mutex;

use mailcraft_model::remote::RemoteContact;

use super::*;

/// The stand-in, with every request about the calendar refused.
struct CalendarRefused(crate::standin::StandIn);

impl crate::http::HttpExchange for CalendarRefused {
    async fn exchange(&self, request: &crate::http::HttpRequest) -> Result<crate::http::HttpResponse, crate::http::TransportError> {
        let body = String::from_utf8_lossy(request.body());
        if !body.contains("Id=\"calendar\"") {
            return self.0.exchange(request).await;
        }
        let operation = ["GetFolder", "FindFolder", "FindItem"].into_iter().find(|op| body.contains(&format!("<m:{op}"))).unwrap_or("GetFolder");
        let reply = crate::standin::response(
            operation,
            &format!(
                r#"<m:{operation}ResponseMessage ResponseClass="Error"><m:ResponseCode>ErrorInvalidRequest</m:ResponseCode></m:{operation}ResponseMessage>"#
            ),
        );
        Ok(crate::http::HttpResponse::new(200, reply.into_bytes()))
    }
}

/// A calendar part that fails leaves the mail run whole, and its lines with the calendar's piece
/// (CodeRabbit on #962): a mail run is never held up by the calendar, and a calendar stretch that
/// wasn't read is not taken for read.
#[test]
fn a_calendar_part_that_fails_leaves_the_mail_run_whole() {
    let exchange = CalendarRefused(crate::standin::StandIn::new());
    let client = crate::Client::new("https://mail.example.org/EWS/Exchange.asmx", crate::Secret::new(crate::standin::AUTHORIZATION)).unwrap();
    let request = mailcraft_model::sync::EwsMailRequest {
        email: "ada@example.org".into(),
        url: "https://mail.example.org/EWS/Exchange.asmx".into(),
        list_folders: true,
        directory: Some(Box::new(mailcraft_model::sync::EwsDirectoryRequest {
            account: 1,
            email: "ada@example.org".into(),
            calendars: true,
            from: 1_791_000_000,
            to: 1_793_000_000,
            ..Default::default()
        })),
        ..Default::default()
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let mut pieces = Vec::new();
    crate::standin::block_on(crate::sync_mail(&client, &exchange, &request, &cancel, &mut |_| true, &mut |piece| pieces.push(piece))).unwrap();
    let calendar = pieces.iter().find_map(|piece| piece.directory.as_deref()).unwrap();
    assert!(!calendar.errors.is_empty() && !calendar.whole());
    let mail = pieces.last().unwrap();
    assert!(mail.whole && mail.errors.is_empty(), "{:?}", mail.errors);
}

/// A stand-in that answers the address books as well: one contact in the main contacts folder, a
/// made one answered with its new id, a deletion acknowledged — and it remembers every `UpdateItem`
/// that reaches the server.
struct WithContacts {
    stand_in: crate::standin::StandIn,
    updates: Mutex<Vec<String>>,
}

impl WithContacts {
    fn new() -> WithContacts {
        WithContacts { stand_in: crate::standin::StandIn::new(), updates: Mutex::new(Vec::new()) }
    }
}

impl crate::http::HttpExchange for WithContacts {
    async fn exchange(&self, request: &crate::http::HttpRequest) -> Result<crate::http::HttpResponse, crate::http::TransportError> {
        let body = String::from_utf8_lossy(request.body());
        let reply =
            |operation: &str, message: &str| Ok(crate::http::HttpResponse::new(200, crate::standin::response(operation, message).into_bytes()));
        if body.contains("<m:CreateItem") {
            return reply(
                "CreateItem",
                r#"<m:CreateItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode><m:Items><t:Contact><t:ItemId Id="made-1" ChangeKey="mk-1"/></t:Contact></m:Items></m:CreateItemResponseMessage>"#,
            );
        }
        if body.contains("<m:UpdateItem") {
            self.updates.lock().unwrap().push(body.into_owned());
            return reply(
                "UpdateItem",
                r#"<m:UpdateItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode><m:Items><t:Contact><t:ItemId Id="c-2" ChangeKey="k-2"/></t:Contact></m:Items></m:UpdateItemResponseMessage>"#,
            );
        }
        if body.contains("<m:DeleteItem") {
            return reply(
                "DeleteItem",
                r#"<m:DeleteItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode></m:DeleteItemResponseMessage>"#,
            );
        }
        if body.contains("<m:GetItem") {
            return reply(
                "GetItem",
                r#"<m:GetItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode><m:Items><t:Contact><t:ItemId Id="c-1" ChangeKey="k-1"/><t:DisplayName>Grace Hopper</t:DisplayName><t:CompanyName>Navy</t:CompanyName></t:Contact></m:Items></m:GetItemResponseMessage>"#,
            );
        }
        if body.contains("<m:FindItem") && !body.contains("<m:CalendarView") {
            assert!(body.contains("<m:ParentFolderIds><t:FolderId Id="), "the run asks the contacts folder by its id: {body}");
            return reply(
                "FindItem",
                r#"<m:FindItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode><m:RootFolder IncludesLastItemInRange="true" TotalItemsInView="1"><t:Items><t:Contact><t:ItemId Id="c-1" ChangeKey="k-1"/></t:Contact></t:Items></m:RootFolder></m:FindItemResponseMessage>"#,
            );
        }
        self.stand_in.exchange(request).await
    }
}

/// A create whose answer was lost may well have been made: it comes back unnamed, which the
/// engine lets a whole read settle — it is never sent again on its own.
#[test]
fn a_contact_create_whose_answer_was_lost_waits_for_a_read() {
    use mailcraft_model::contact_sync::{ContactChangeKind, ContactOp, ContactResult, ContactsUpload};
    struct LostCreate(crate::standin::StandIn);
    impl crate::http::HttpExchange for LostCreate {
        async fn exchange(&self, request: &crate::http::HttpRequest) -> Result<crate::http::HttpResponse, crate::http::TransportError> {
            if String::from_utf8_lossy(request.body()).contains("<m:CreateItem") {
                return Err(crate::http::TransportError::TimedOut);
            }
            self.0.exchange(request).await
        }
    }
    let exchange = LostCreate(crate::standin::StandIn::new());
    let client = crate::Client::new("http://127.0.0.1/EWS/Exchange.asmx", crate::Secret::new(crate::standin::AUTHORIZATION)).unwrap();
    let request = mailcraft_model::sync::EwsDirectoryRequest {
        account: 1,
        email: "ada@example.org".into(),
        contact_changes: Some(ContactsUpload {
            account: 1,
            email: "ada@example.org".into(),
            ops: vec![ContactOp {
                kind: ContactChangeKind::Create,
                contact: 7,
                values: RemoteContact { display_name: "Grace Hopper".into(), ..Default::default() },
                ..Default::default()
            }],
        }),
        ..Default::default()
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let result = crate::standin::block_on(sync_directory(&client, &exchange, &request, &cancel, &mut |_| true)).unwrap();
    let outcomes = &result.contacts_uploaded.expect("the change was answered").outcomes;
    assert_eq!(outcomes[0].result, ContactResult::Done, "the answer was lost: the server may have it");
    assert!(outcomes[0].remote.is_empty(), "unnamed: a read settles it");
}

/// Contact changes go up: a made one is answered with the id the server gave it; a change that
/// cannot name the server's version is refused here and never reaches the server — never write
/// blind; a deletion with its version is acknowledged.
#[test]
fn contact_changes_go_up_and_a_change_without_a_version_never_reaches_the_server() {
    use mailcraft_model::contact_sync::{ContactChangeKind, ContactOp, ContactResult, ContactsUpload};
    let op = |kind: ContactChangeKind, contact: u64, remote: &str, change_key: &str| ContactOp {
        kind,
        contact,
        remote: remote.into(),
        values: RemoteContact { change_key: change_key.into(), display_name: "Grace Hopper".into(), ..Default::default() },
        ..Default::default()
    };
    let exchange = WithContacts::new();
    let client = crate::Client::new("http://127.0.0.1/EWS/Exchange.asmx", crate::Secret::new(crate::standin::AUTHORIZATION)).unwrap();
    let request = mailcraft_model::sync::EwsDirectoryRequest {
        account: 1,
        email: "ada@example.org".into(),
        contact_changes: Some(ContactsUpload {
            account: 1,
            email: "ada@example.org".into(),
            ops: vec![
                op(ContactChangeKind::Create, 7, "", ""),
                op(ContactChangeKind::Change, 8, "c-2", ""),
                op(ContactChangeKind::Delete, 9, "c-3", "k-3"),
            ],
        }),
        ..Default::default()
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let result = crate::standin::block_on(sync_directory(&client, &exchange, &request, &cancel, &mut |_| true)).unwrap();
    let outcomes = &result.contacts_uploaded.expect("the changes were answered").outcomes;
    assert_eq!(outcomes.len(), 3);
    assert_eq!(outcomes[0].result, ContactResult::Done);
    assert_eq!((outcomes[0].remote.as_str(), outcomes[0].change_key.as_str()), ("made-1", "mk-1"));
    assert_eq!(outcomes[1].result, ContactResult::Refused, "no version to name: never written blind");
    assert!(!outcomes[1].error.is_empty(), "{:?}", outcomes[1]);
    assert_eq!(outcomes[2].result, ContactResult::Done);
    assert_eq!(outcomes[2].remote, "", "a deleted contact has no id left");
    assert!(exchange.updates.lock().unwrap().is_empty(), "a change without a version never reaches the server");
}

/// What one run may hold of events is bounded across its calendars (#2411): once the notes of
/// what it read spend the run's budget, the rest is not read, and nothing that wasn't read whole
/// is taken as whole — a budget-cut run removes nothing here, neither events nor calendars.
#[test]
fn a_run_reads_no_more_calendar_notes_than_one_run_may_hold_and_deletes_nothing() {
    const CALENDARS: [&str; 3] = ["calendar", "cal-2", "cal-3"];
    const LISTED: usize = 512;
    struct BigCalendars(crate::standin::StandIn);
    impl crate::http::HttpExchange for BigCalendars {
        async fn exchange(&self, request: &crate::http::HttpRequest) -> Result<crate::http::HttpResponse, crate::http::TransportError> {
            let body = String::from_utf8_lossy(request.body());
            let reply =
                |operation: &str, message: &str| Ok(crate::http::HttpResponse::new(200, crate::standin::response(operation, message).into_bytes()));
            let item = |id: &str, more: &str| {
                format!(
                    r#"<t:CalendarItem><t:ItemId Id="{id}" ChangeKey="k"/><t:Start>2026-10-10T10:00:00Z</t:Start><t:End>2026-10-10T11:00:00Z</t:End>{more}</t:CalendarItem>"#
                )
            };
            if body.contains("<m:FindFolder") && body.contains(r#"Id="msgfolderroot""#) {
                let text = String::from_utf8_lossy(self.0.exchange(request).await?.body()).replace("<t:Folders/>", "<t:Folders></t:Folders>");
                let extra: String = CALENDARS[1..]
                    .iter()
                    .map(|id| format!(r#"<t:CalendarFolder><t:FolderId Id="{id}" ChangeKey="k"/><t:DisplayName>{id}</t:DisplayName><t:FolderClass>IPF.Appointment</t:FolderClass></t:CalendarFolder>"#))
                    .collect();
                let text = text.replacen("</t:Folders>", &format!("{extra}</t:Folders>"), 1);
                return Ok(crate::http::HttpResponse::new(200, text.into_bytes()));
            }
            if body.contains("<m:GetItem") {
                let notes = format!(r#"<t:Body BodyType="Text">{}</t:Body>"#, "x".repeat(100_000));
                let messages: String = CALENDARS
                    .iter()
                    .flat_map(|calendar| (1..=LISTED).map(move |n| format!("{calendar}-{n}")))
                    .filter(|id| body.contains(&format!(r#"Id="{id}""#)))
                    .map(|id| format!(r#"<m:GetItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode><m:Items>{}</m:Items></m:GetItemResponseMessage>"#, item(&id, &notes)))
                    .collect();
                return reply("GetItem", &messages);
            }
            if body.contains("<m:FindItem") {
                // The series listing has none; the view lists the whole calendar in one page.
                // (The main calendar is asked for by the stand-in's own id: whatever isn't another.)
                let calendar = CALENDARS[1..].iter().find(|id| body.contains(&format!(r#"Id="{id}""#))).unwrap_or(&CALENDARS[0]);
                let items: String = if body.contains("<m:CalendarView") {
                    (1..=LISTED).map(|n| item(&format!("{calendar}-{n}"), "")).collect()
                } else {
                    String::new()
                };
                return reply(
                    "FindItem",
                    &format!(
                        r#"<m:FindItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode><m:RootFolder IncludesLastItemInRange="true"><t:Items>{items}</t:Items></m:RootFolder></m:FindItemResponseMessage>"#
                    ),
                );
            }
            self.0.exchange(request).await
        }
    }
    let exchange = BigCalendars(crate::standin::StandIn::new());
    let client = crate::Client::new("http://127.0.0.1/EWS/Exchange.asmx", crate::Secret::new(crate::standin::AUTHORIZATION)).unwrap();
    let request = mailcraft_model::sync::EwsDirectoryRequest {
        account: 1,
        email: "ada@example.org".into(),
        calendars: true,
        from: 1_791_000_000,
        to: 1_793_000_000,
        ..Default::default()
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let result = crate::standin::block_on(sync_directory(&client, &exchange, &request, &cancel, &mut |_| true)).unwrap();
    let list = result.calendars.as_ref().expect("the calendars were listed");
    assert_eq!(list.calendars.len(), CALENDARS.len(), "listed is listed, read or not: {:?}", list.calendars);
    assert!(!list.complete, "a budget-cut run takes no calendar for gone");
    let kept: usize = result.events.iter().map(|d| d.events.len()).sum();
    assert!(kept >= LISTED, "whole batches were read before the budget spent: {kept}");
    assert!(kept < CALENDARS.len() * LISTED, "the run stopped at its budget, not at the server's list: {kept}");
    // Nothing missing from a download is taken for deleted unless the download is whole.
    assert!(
        result.events.iter().all(|d| d.events.len() == LISTED || !d.complete),
        "a cut read is never whole: {:?}",
        result.events.iter().map(|d| (&d.calendar, d.events.len(), d.complete)).collect::<Vec<_>>()
    );
    assert!(result.events.iter().any(|d| !d.complete), "the read was cut");
    assert!(result.events.iter().all(|d| d.gone.is_empty()), "no series is said gone");
    // Every event it kept is whole of itself: the budget stops reads, it doesn't cut them.
    assert!(result.events.iter().flat_map(|d| &d.events).all(|e| e.description.len() == 100_000), "kept events are complete");
}
