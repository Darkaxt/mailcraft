// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Automatic replies (#2110): the requests, the hostile reader, and the read-change-read job
//! against the strict stand-in.

use std::sync::atomic::AtomicBool;

use mailcraft_model::auto_replies::{AutoReplies, AutoReplyStatus, ExternalAudience, ZonedTime};
use proptest::prelude::*;

use crate::soap::{MESSAGES, SOAP, TYPES};
use crate::standin::{AUTHORIZATION, Hostile, StandIn, block_on};
use crate::*;

const URL: &str = "http://127.0.0.1:1/EWS/Exchange.asmx";
const OWNER: &str = "owner@example.org";

fn client() -> Client {
    Client::new(URL, Secret::new(AUTHORIZATION)).unwrap()
}

fn job(standin: &StandIn, change: Option<&AutoReplies>) -> OofRun {
    let cancel = AtomicBool::new(false);
    block_on(automatic_replies(&client(), standin, OWNER, change, &cancel, &mut |_| true)).unwrap()
}

/// Every reader of an automatic replies' answer, for the proptests of `hostile_tests`.
pub(crate) fn read_oof(reply: &Reply) {
    let Some(get) = GetUserOofSettings::new(OWNER) else { return };
    if let Ok(read) = get.answer(reply) {
        let graph = read.to_graph();
        if let Ok(changed) = read.with_change(&graph)
            && let Some(set) = SetUserOofSettings::new(OWNER, &changed)
        {
            let _xml = set.element().write();
            let _ = set.answer(reply);
        }
    }
}

fn answer(inner: &str) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"{SOAP}\"><s:Body><GetUserOofSettingsResponse xmlns=\"{MESSAGES}\">\
         <ResponseMessage ResponseClass=\"Success\"><ResponseCode>NoError</ResponseCode></ResponseMessage>{inner}\
         </GetUserOofSettingsResponse></s:Body></s:Envelope>"
    )
    .into_bytes()
}

fn read(body: &[u8]) -> Result<OofSettings, Error> {
    let reply = Reply::judge(&HttpResponse::new(200, body.to_vec()), 1 << 20)?;
    GetUserOofSettings::new(OWNER).unwrap().answer(&reply)
}

fn settings(inner: &str) -> String {
    format!("<OofSettings xmlns=\"{TYPES}\">{inner}</OofSettings><AllowExternalOof>All</AllowExternalOof>")
}

fn utc(text: &str) -> ZonedTime {
    ZonedTime { date_time: text.into(), time_zone: "UTC".into() }
}

#[test]
fn the_specification_example_is_read_into_graph_names() {
    // [MS-OXWOOF] 4.2, with times that say UTC and some that don't.
    let body = answer(&settings(
        "<OofState>Scheduled</OofState><ExternalAudience>Known</ExternalAudience>\
         <Duration><StartTime>2026-12-01T08:00:00</StartTime><EndTime>2026-12-02T08:00:00Z</EndTime></Duration>\
         <InternalReply><Message>&lt;p&gt;I am away.&lt;/p&gt;</Message></InternalReply>\
         <ExternalReply><Message>Away\nuntil Monday &amp; more</Message></ExternalReply>\
         <DeclineMeetingReply><Message /></DeclineMeetingReply><CreateOOFEvent>false</CreateOOFEvent>",
    ));
    let read = read(&body).unwrap();
    assert_eq!((read.state, read.audience), (OofState::Scheduled, Audience::Known));
    let graph = read.to_graph();
    assert_eq!(graph.status, Some(AutoReplyStatus::Scheduled));
    assert_eq!(graph.external_audience, Some(ExternalAudience::ContactsOnly));
    assert_eq!(graph.scheduled_start_date_time, Some(utc("2026-12-01T08:00:00")));
    assert_eq!(graph.scheduled_end_date_time, Some(utc("2026-12-02T08:00:00")));
    assert_eq!(graph.internal_reply_message.as_deref(), Some("<p>I am away.</p>"));
    // Plain text is made HTML, its lines kept and its characters escaped.
    assert_eq!(graph.external_reply_message.as_deref(), Some("Away<br>until Monday &amp; more"));
}

#[test]
fn the_set_request_is_the_schema_s_and_escapes_what_the_owner_typed() {
    let settings = OofSettings {
        state: OofState::Scheduled,
        audience: Audience::None,
        range: Some((1_796_112_000, 1_796_198_400)),
        internal: "<p>Out &amp; about</p>\r\n</t:Message><t:Evil/>".into(),
        external: String::new(),
    };
    let xml = SetUserOofSettings::new(OWNER, &settings).unwrap().element().write();
    assert!(xml.starts_with("<m:SetUserOofSettingsRequest><t:Mailbox><t:Address>owner@example.org</t:Address></t:Mailbox><t:UserOofSettings><t:OofState>Scheduled</t:OofState><t:ExternalAudience>None</t:ExternalAudience><t:Duration><t:StartTime>2026-12-01T08:00:00Z</t:StartTime><t:EndTime>2026-12-02T08:00:00Z</t:EndTime></t:Duration>"), "{xml}");
    assert!(!xml.contains("<t:Evil"), "{xml}");
    assert!(xml.contains("&lt;/t:Message&gt;&lt;t:Evil/&gt;"), "{xml}");
    // A schedule without a range, or one that ends first, isn't written; nor is an address that isn't one.
    assert!(SetUserOofSettings::new(OWNER, &OofSettings { range: None, ..settings.clone() }).is_none());
    assert!(SetUserOofSettings::new(OWNER, &OofSettings { range: Some((5, 5)), ..settings.clone() }).is_none());
    assert!(SetUserOofSettings::new("owner@example.org</t:Address>", &settings).is_none());
    assert!(GetUserOofSettings::new("nobody").is_none());
}

#[test]
fn the_stand_in_round_trip_reads_changes_and_reads_again() {
    let standin = StandIn::new();
    {
        let mut state = standin.state();
        state.oof.state = "Enabled".into();
        state.oof.internal = Some("<html><body><p>Back on Monday</p></body></html>".into());
        state.oof.decline = Some("Outlook's own reply for declined meetings".into());
    }
    let run = job(&standin, None);
    assert!(run.error.is_none(), "{:?}", run.error);
    let setting = run.setting.unwrap();
    assert_eq!(setting.status, Some(AutoReplyStatus::AlwaysEnabled));
    assert_eq!(setting.internal_reply_message.as_deref(), Some("<html><body><p>Back on Monday</p></body></html>"));
    assert!(standin.state().writes.is_empty());

    let change = AutoReplies {
        status: Some(AutoReplyStatus::Scheduled),
        scheduled_start_date_time: Some(utc("2026-12-01T08:00:00")),
        scheduled_end_date_time: Some(utc("2026-12-02T08:00:00")),
        external_reply_message: Some("<p>Away &amp; back</p>".into()),
        external_audience: Some(ExternalAudience::None),
        ..Default::default()
    };
    let run = job(&standin, Some(&change));
    assert!(run.changed && run.error.is_none(), "{:?}", run.error);
    let setting = run.setting.unwrap();
    assert_eq!(setting.status, Some(AutoReplyStatus::Scheduled));
    assert_eq!(setting.scheduled_start_date_time, Some(utc("2026-12-01T08:00:00")));
    assert_eq!(setting.external_audience, Some(ExternalAudience::None));
    let state = standin.state();
    // The reply left alone went back byte for byte; the one for declined meetings was never touched.
    assert_eq!(state.oof.internal.as_deref(), Some("<html><body><p>Back on Monday</p></body></html>"));
    assert_eq!(state.oof.external.as_deref(), Some("<p>Away &amp; back</p>"));
    assert_eq!(state.oof.decline.as_deref(), Some("Outlook's own reply for declined meetings"));
    assert_eq!(state.oof.duration, Some(("2026-12-01T08:00:00Z".into(), "2026-12-02T08:00:00Z".into())));
    assert_eq!((state.oof.sets, state.writes.as_slice()), (1, ["SetUserOofSettings".to_string()].as_slice()));
    let operations: Vec<&str> = state.requests.iter().map(|asked| asked.operation.as_str()).collect();
    assert_eq!(operations, ["GetUserOofSettingsRequest", "GetUserOofSettingsRequest", "SetUserOofSettingsRequest", "GetUserOofSettingsRequest"]);
    assert!(state.requests.iter().all(|asked| asked.status == 200), "{:?}", state.requests);
}

#[test]
fn hostile_answers_are_errors_never_settings() {
    for how in [Hostile::Dtd, Hostile::CutShort, Hostile::NotXml, Hostile::Deep, Hostile::Huge, Hostile::Fault] {
        let standin = StandIn::new();
        standin.state().hostile = Some(how);
        let run = job(&standin, Some(&AutoReplies { status: Some(AutoReplyStatus::AlwaysEnabled), ..Default::default() }));
        assert!(run.setting.is_none() && run.error.is_some() && !run.changed, "{how:?}");
        // Nothing was written on an answer that couldn't be read.
        assert!(standin.state().writes.is_empty(), "{how:?}");
    }
    // An answer that says all is well and holds no settings.
    let standin = StandIn::new();
    standin.state().oof.get_answer = Some(format!(
        "<m:GetUserOofSettingsResponse xmlns:m=\"{MESSAGES}\"><m:ResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode></m:ResponseMessage></m:GetUserOofSettingsResponse>"
    ));
    let run = job(&standin, Some(&AutoReplies { status: Some(AutoReplyStatus::AlwaysEnabled), ..Default::default() }));
    assert_eq!(run.error, Some(Error::Unexpected));
    assert!(standin.state().writes.is_empty());
}
