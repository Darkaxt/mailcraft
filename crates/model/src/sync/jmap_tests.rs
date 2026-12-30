// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::sync::{GraphFolder, GraphMessage, SendOutcome, ServerMessage};
use crate::{Address, FolderKind, Message, SenderAddress};

const ME: &str = "ada@example.org";
const SESSION: &str = "https://mail.example.org/jmap/session?account=ada@example.org";

fn round_trip<T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(value: &T) -> String {
    let json = serde_json::to_string(value).unwrap();
    assert_eq!(&serde_json::from_str::<T>(&json).unwrap(), value, "{json}");
    json
}

/// A request with something in every part of it, and the address everywhere it could be.
fn request() -> JmapMailRequest {
    let to_bob = Message { id: 7, to: vec![Address::new("Bob", "bob@example.org")], subject: format!("For {ME}"), ..Default::default() };
    JmapMailRequest {
        account: 3,
        email: ME.into(),
        session: SESSION.into(),
        bearer: true,
        window: 300,
        list_folders: true,
        identities: true,
        identities_since: Some("i7".into()),
        scope: JmapScope::Light { also: vec![format!("M-{ME}"), "M2".into()] },
        known: vec![
            JmapKnown { mailbox: "M1".into(), ids: vec![format!("E-{ME}"), "E2".into(), "E3".into()] },
            JmapKnown { mailbox: "M2".into(), ids: vec![] },
        ],
        changes: vec![
            JmapChange::Keywords { message: 4, id: "E2".into(), read: Some(true), flagged: None, answered: Some(false), forwarded: None },
            JmapChange::Move { message: 5, id: "E3".into(), from: "M1".into(), to: "M2".into() },
            JmapChange::Destroy { id: "E9".into() },
        ],
        sends: vec![SendUp { message: 7, draft: None, mime: Some(Box::new(to_bob)), discard: String::new(), ..Default::default() }],
        background: true,
        threads: vec!["E5".into()],
        contacts: Some(super::JmapContactsRequest {
            ops: vec![crate::contact_sync::ContactOp {
                values: crate::remote::RemoteContact { display_name: ME.into(), ..Default::default() },
                ..Default::default()
            }],
            places: vec![super::JmapContactPlace { owner: crate::contact_sync::FolderOwner::Person(ME.into()), state: "s1".into(), books: vec![] }],
        }),
        calendars: Some(super::JmapCalendarsRequest { from: 1_800_000_000, to: 1_830_000_000, zone: "Europe/Berlin".into() }),
    }
}

fn result() -> JmapMailResult {
    let message = GraphMessage {
        server: ServerMessage { id: "E2".into(), folder: "M1".into(), read: Some(true), answered: true, forwarded: true, ..Default::default() },
        message_id: "a@mail.example.org".into(),
        subject: format!("Hello {ME}"),
        from: Address::new("Ada", ME),
        to: vec![Address::new("Bob", "bob@example.org")],
        preview: format!("To {ME}"),
        ..Default::default()
    };
    JmapMailResult {
        account: 3,
        threads: vec![crate::sync::ThreadOf { id: "E5".into(), thread: "T5".into(), ..Default::default() }],
        email: ME.into(),
        session: SESSION.into(),
        identities: Some(vec![crate::SenderAddress { email: ME.into(), display_name: format!("Ada {ME}"), ..Default::default() }]),
        identities_state: Some("i8".into()),
        changes: vec![
            JmapChangeDone { change: JmapChange::Destroy { id: "E9".into() }, outcome: JmapOutcome::Done { id: String::new() } },
            JmapChangeDone {
                change: JmapChange::Move { message: 5, id: "E3".into(), from: "M1".into(), to: "M2".into() },
                outcome: JmapOutcome::Done { id: "E3b".into() },
            },
            JmapChangeDone { change: JmapChange::Destroy { id: "E8".into() }, outcome: JmapOutcome::Gone },
            JmapChangeDone {
                change: JmapChange::Destroy { id: "E7".into() },
                outcome: JmapOutcome::Refused { why: format!("{ME} may not delete it") },
            },
        ],
        sent: vec![SendDone {
            message: 7,
            outcome: SendOutcome::Held { lost: false, why: format!("{ME} was refused") },
            draft: None,
            draft_left: String::new(),
            blind_sent: Vec::new(),
            filed_as: String::new(),
        }],
        listing: Some(FolderListing {
            folders: vec![GraphFolder { id: "M1".into(), name: ME.into(), kind: FolderKind::Inbox, total: 4, unread: 1, ..Default::default() }],
            complete: true,
        }),
        pages: vec![MessagePage { folder: "M1".into(), messages: vec![message], afresh: true, ..Default::default() }],
        errors: vec![format!("no mailbox for {ME}")],
        busy_for: Some(30),
        partial: true,
        whole: true,
        stopped: true,
        progress: Some(GraphProgress { folder: "M1".into(), read: 2, total: 4, number: 1, folders: 3 }),
        auth_refused: true,
        contacts_sent: Some(crate::contact_sync::ContactsUploaded { email: ME.into(), ..Default::default() }),
        contacts: vec![crate::remote::ContactsDownload { email: ME.into(), ..Default::default() }],
        contact_listed: vec![JmapContactPlace { owner: FolderOwner::Own, state: String::new(), books: vec![String::new(), "AB2".into()] }],
        calendar_list: Some(crate::remote::CalendarsDownload { email: ME.into(), ..Default::default() }),
        calendar_events: vec![crate::remote::EventsDownload {
            email: ME.into(),
            events: vec![crate::remote::RemoteEvent { title: format!("Lunch with {ME}"), ..Default::default() }],
            ..Default::default()
        }],
        calendars_read: true,
        encrypted_bodies: Some(true),
    }
}

#[test]
fn a_request_and_a_result_read_and_write_as_json() {
    let json = round_trip(&request());
    for part in [r#""scope":{"light":{"also":["#, r#""known":[{"mailbox":"M1","ids":["#, r#""sends":[{"message":7,"mime":"#, r#""bearer":true"#] {
        assert!(json.contains(part), "{part} in {json}");
    }
    let json = round_trip(&result());
    for part in [r#""authRefused":true"#, r#""busyFor":30"#, r#""whole":true"#, r#""afresh":true"#, r#""stopped":true"#, r#""session":""#] {
        assert!(json.contains(part), "{part} in {json}");
    }
    assert!(!json.contains("auth_refused") && !json.contains("busy_for"), "{json}");
}
