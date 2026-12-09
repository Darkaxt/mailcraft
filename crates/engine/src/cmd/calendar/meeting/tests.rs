// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Importance, response options, Teams meetings, proposing another time, forwarding, and moving
//! an appointment between the calendars of one account, against a server written out by hand (as
//! `mailcraft-net` brings it from Microsoft Graph). Invented people at `example.org`.

use mailcraft_model::remote::{
    CalendarsDownload, EventChangeKind, EventFields, EventOp, EventOutcome, EventResult, EventsDownload, EventsUpload, EventsUploaded,
    RemoteCalendar, RemoteEvent,
};
use mailcraft_model::{Address, Attendee, Event, Id, Importance, OnlineMeeting, OnlineProvider, Response, ResponseOptions};
use mailcraft_time::{Date, DateTime, Timestamp};
use serde_json::{Value, json};

use crate::cmd::remote::{apply_calendars, apply_event_outcomes, apply_events, event_upload};
use crate::{CmdError, Session};

const JOIN: &str = "https://teams.example.org/l/meetup-join/19%3ameeting_abc%40thread.v2/0";

/// A time of day in October 2026, by a clock in UTC.
fn clock(day: u8, hour: u8, minute: u8) -> DateTime {
    DateTime::new(Date::new(2026, 10, day).unwrap(), hour, minute, 0).unwrap()
}

fn at(day: u8, hour: u8, minute: u8) -> Timestamp {
    clock(day, hour, minute).to_timestamp(0)
}

/// The sample mailbox on Wednesday 2026-10-14, 16:00 UTC, with an account that signs in with
/// Microsoft (`ada@example.org`), whose server keeps two calendars: its main one and "Side".
/// The account, the main calendar and the other one.
fn session() -> (Session, Id, Id, Id) {
    let now = at(14, 16, 0);
    let mut s = Session::at(crate::sample::mailbox(now, 0), now, 0);
    let added =
        s.run("account.add", &json!({"email": "ada@example.org", "name": "Ada", "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"}));
    let account = added.unwrap()["id"].as_u64().unwrap();
    let list = CalendarsDownload {
        account,
        email: "ada@example.org".into(),
        complete: true,
        calendars: vec![
            RemoteCalendar { id: "c-main".into(), name: "Calendar".into(), main: true, ..Default::default() },
            RemoteCalendar { id: "c-side".into(), name: "Side".into(), ..Default::default() },
        ],
        ..Default::default()
    };
    apply_calendars(&mut s, &list).unwrap();
    let calendar = |name: &str| s.mailbox.calendars.iter().find(|c| c.origin.account == account && c.origin.id == name).map(|c| c.id).unwrap();
    let (main, side) = (calendar(""), calendar("c-side"));
    (s, account, main, side)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// Why a command was refused.
fn refused(s: &mut Session, id: &str, params: Value) -> String {
    match s.run(id, &params) {
        Err(e @ (CmdError::Failed(_) | CmdError::Said(_))) => e.to_string(),
        other => panic!("{id} {params}: expected a refusal, got {other:?}"),
    }
}

/// An hour of the owner's own as the server has it.
fn remote(id: &str, title: &str, start: Timestamp) -> RemoteEvent {
    RemoteEvent {
        id: id.into(),
        change_key: format!("ck-{id}"),
        title: title.into(),
        start,
        end: start + 3600,
        is_organizer: Some(true),
        ..Default::default()
    }
}

fn invite(name: &str, email: &str) -> Attendee {
    Attendee { address: Address::new(name, email), ..Default::default() }
}

/// A meeting the owner organizes, with Bo and Cy invited.
fn own_meeting(id: &str, title: &str, start: Timestamp) -> RemoteEvent {
    RemoteEvent {
        organizer: Some(Address::new("Ada", "ada@example.org")),
        attendees: vec![invite("Bo", "bo@example.org"), invite("Cy", "cy@example.org")],
        ..remote(id, title, start)
    }
}

/// Bo's meeting, to which the owner is invited.
fn their_meeting(id: &str, title: &str, start: Timestamp) -> RemoteEvent {
    RemoteEvent {
        organizer: Some(Address::new("Bo", "bo@example.org")),
        attendees: vec![invite("Ada", "ada@example.org"), invite("Cy", "cy@example.org")],
        is_organizer: Some(false),
        uid: format!("uid-{id}"),
        ..remote(id, title, start)
    }
}

/// All of October of one of the account's calendars (`""` is its main one), with everything said.
fn october(account: Id, calendar: &str, events: Vec<RemoteEvent>) -> EventsDownload {
    EventsDownload {
        account,
        email: "ada@example.org".into(),
        calendar: calendar.into(),
        from: at(1, 0, 0),
        to: at(31, 23, 59),
        complete: true,
        events,
        has_categories: true,
        has_options: true,
        ..Default::default()
    }
}

fn serve(s: &mut Session, account: Id, calendar: &str, events: Vec<RemoteEvent>) {
    apply_events(s, &october(account, calendar, events)).unwrap();
}

fn event_called(s: &Session, remote: &str) -> Event {
    s.mailbox.events.values().find(|e| e.origin.id == remote).map(|e| e.as_ref().clone()).unwrap_or_else(|| panic!("no event {remote}"))
}

/// What the server is to be told now.
fn ops(s: &Session, account: Id) -> Vec<EventOp> {
    event_upload(s, account).unwrap().ops
}

/// The answer of a server that said `result` to everything: a new event is `made-` and the number the event has here.
fn said(upload: &EventsUpload, result: EventResult, error: &str) -> EventsUploaded {
    let outcome = |op: &EventOp| EventOutcome {
        op: op.clone(),
        result,
        remote: match (result, op.kind) {
            (EventResult::Done, EventChangeKind::Create) => format!("made-{}", op.event),
            (EventResult::Done, _) => op.remote.clone(),
            _ => String::new(),
        },
        change_key: if result == EventResult::Done { "ck-new".into() } else { String::new() },
        error: error.into(),
        ..Default::default()
    };
    EventsUploaded { account: upload.account, email: upload.email.clone(), outcomes: upload.ops.iter().map(outcome).collect(), ..Default::default() }
}

/// Send what waits to a server that says `result` to all of it, and take its answer in.
fn push(s: &mut Session, account: Id, result: EventResult, error: &str) -> crate::cmd::remote::EventsApplied {
    let upload = event_upload(s, account).unwrap();
    apply_event_outcomes(s, &said(&upload, result, error)).unwrap()
}

const UPDATE: &str = "2 people are invited to this meeting, and changing it makes the account's server send them an update by mail. Nothing was changed. Say that this is meant with \"send\": true.";

#[test]
fn a_mailbox_file_from_before_reads_as_it_was_and_writes_nothing_new() {
    // An event as it was written before any of this was kept: none of it is in the file.
    let lunch = json!({"id": 7, "calendar": 2, "title": "Lunch", "location": "Canteen", "allDay": false, "showAs": "tentative", "private": true});
    let event: Event = serde_json::from_value(lunch.clone()).unwrap();
    assert_eq!((event.title.as_str(), event.show_as, event.private), ("Lunch", mailcraft_model::ShowAs::Tentative, true));
    assert_eq!(
        (event.importance, event.response_options, &event.online, event.proposals.len(), event.has_attachments),
        (Importance::Normal, ResponseOptions { request_responses: true, allow_proposals: true }, &None, 0, false)
    );
    // And it is written as it was: nothing is said of what is as it always was.
    let written = serde_json::to_value(&event).unwrap();
    for name in ["importance", "responseOptions", "online", "proposals", "hasAttachments"] {
        assert!(written.get(name).is_none(), "{name} in {written}");
    }
    for (name, value) in lunch.as_object().unwrap() {
        assert_eq!(&written[name], value, "{name}");
    }
    // The whole sample mailbox, through its file and back.
    let s = Session::at(crate::sample::mailbox(at(14, 16, 0), 0), at(14, 16, 0), 0);
    let file = serde_json::to_string(&s.mailbox).unwrap();
    assert!(
        !file.contains("responseOptions") && !file.contains("onlineProviders") && !file.contains("\"replaces\""),
        "nothing new in a mailbox that has none of it"
    );
    assert!(serde_json::from_str::<mailcraft_model::Mailbox>(&file).unwrap() == s.mailbox);
    // What is said, comes back.
    let said = Event {
        importance: Importance::High,
        response_options: ResponseOptions { request_responses: false, allow_proposals: true },
        online: Some(OnlineMeeting { provider: OnlineProvider::Teams, join_url: JOIN.into() }),
        ..event
    };
    let written = serde_json::to_string(&said).unwrap();
    assert!(
        written.contains(r#""importance":"high""#) && written.contains(r#""responseOptions":{"requestResponses":false,"allowProposals":true}"#),
        "{written}"
    );
    assert!(written.contains(&format!(r#""online":{{"provider":"teams","joinUrl":"{JOIN}"}}"#)), "{written}");
    assert_eq!(serde_json::from_str::<Event>(&written).unwrap(), said);
}

#[test]
fn importance_and_response_options_go_both_ways() {
    let (mut s, account, main, _) = session();
    let planning = RemoteEvent {
        importance: Importance::High,
        options: ResponseOptions { request_responses: false, allow_proposals: false },
        ..own_meeting("m-1", "Planning", at(12, 13, 0))
    };
    serve(&mut s, account, "", vec![planning.clone(), remote("e-1", "Eye test", at(13, 9, 0)), their_meeting("g-1", "Board", at(15, 13, 0))]);
    let (own, dentist, board) = (event_called(&s, "m-1"), event_called(&s, "e-1"), event_called(&s, "g-1"));
    assert_eq!((own.importance, own.response_options), (Importance::High, ResponseOptions { request_responses: false, allow_proposals: false }));
    assert_eq!((dentist.importance, dentist.response_options), (Importance::Normal, ResponseOptions::default()));
    let got = run(&mut s, "calendar.get", json!({"id": own.id}));
    assert_eq!(
        (&got["importance"], &got["requestResponses"], &got["allowProposals"], &got["online"]),
        (&json!("high"), &json!(false), &json!(false), &Value::Null)
    );

    // Of the owner's own appointment: no word is needed, and only what changed is told.
    assert_eq!(run(&mut s, "calendar.importance", json!({"id": dentist.id, "value": "high"}))["importance"], "high");
    let told = ops(&s, account);
    assert_eq!((told.len(), &told[0].fields), (1, &EventFields { importance: Some(Importance::High), ..Default::default() }));
    // Back to the usual before the server heard: nothing is left to tell.
    run(&mut s, "calendar.importance", json!({"id": dentist.id, "value": "normal"}));
    assert!(ops(&s, account).is_empty());
    run(&mut s, "calendar.edit", json!({"id": dentist.id, "importance": "low"}));
    assert_eq!(ops(&s, account)[0].fields.importance, Some(Importance::Low));
    push(&mut s, account, EventResult::Done, "");
    assert!(s.mailbox.event_changes.is_empty());

    // Of a meeting the owner organizes, the people invited are told: only on the owner's yes.
    let snapshot = s.mailbox.clone();
    for (command, params) in [
        ("calendar.importance", json!({"id": own.id, "value": "low"})),
        ("calendar.responseOptions", json!({"id": own.id, "requestResponses": true})),
        ("calendar.responseOptions", json!({"id": own.id, "allowProposals": true, "send": false})),
        ("calendar.edit", json!({"id": own.id, "importance": "normal"})),
        ("calendar.edit", json!({"id": own.id, "allowProposals": true})),
    ] {
        assert_eq!(refused(&mut s, command, params.clone()), UPDATE, "{command} {params}");
        assert!(s.mailbox == snapshot, "{command} {params}");
    }
    let said = run(&mut s, "calendar.responseOptions", json!({"id": own.id, "requestResponses": true, "allowProposals": true, "send": true}));
    assert_eq!((&said["requestResponses"], &said["allowProposals"]), (&json!(true), &json!(true)));
    run(&mut s, "calendar.importance", json!({"id": own.id, "value": "low", "send": true}));
    let told = ops(&s, account);
    assert_eq!(told.len(), 1);
    assert_eq!(
        told[0].fields,
        EventFields { importance: Some(Importance::Low), request_responses: Some(true), allow_proposals: Some(true), ..Default::default() }
    );
    assert!(s.mailbox.event_changes[0].send);
    // A mailbox file that says the change is to go, and not that the owner said yes: it doesn't.
    s.mailbox.event_changes[0].send = false;
    assert!(ops(&s, account).is_empty());
    s.mailbox.event_changes[0].send = true;
    push(&mut s, account, EventResult::Done, "");

    // Somebody else's meeting: how much it matters to the owner is the owner's own business; what
    // the people invited are asked for is the organizer's.
    run(&mut s, "calendar.importance", json!({"id": board.id, "value": "high"}));
    assert_eq!(ops(&s, account)[0].fields, EventFields { importance: Some(Importance::High), ..Default::default() });
    let theirs = "This meeting is kept by the server of Ada, and somebody else organizes it. What the people invited are asked for is for its organizer to say.";
    assert_eq!(refused(&mut s, "calendar.responseOptions", json!({"id": board.id, "allowProposals": false})), theirs);
    assert_eq!(
        refused(&mut s, "calendar.responseOptions", json!({"id": dentist.id, "allowProposals": false})),
        "Response options are for a meeting: invite somebody first."
    );
    push(&mut s, account, EventResult::Done, "");

    // A new one goes with what it has of this, and says nothing of what is as usual.
    let made = run(&mut s, "calendar.new", json!({"title": "Flight", "start": "2026-10-20T09:00", "importance": "high", "calendar": main}));
    let plain = run(&mut s, "calendar.new", json!({"title": "Walk", "start": "2026-10-20T12:00", "calendar": main}));
    let told = ops(&s, account);
    let fields = |id: &Value| told.iter().find(|op| Some(op.event) == id.as_u64()).map(|op| op.fields.clone()).unwrap();
    assert_eq!(fields(&made["id"]).importance, Some(Importance::High));
    let walk = fields(&plain["id"]);
    assert_eq!((walk.importance, walk.request_responses, walk.allow_proposals, walk.online), (None, None, None, None));
    push(&mut s, account, EventResult::Done, "");

    // A download that says what they are is what they are; one that doesn't leaves them alone.
    let now = RemoteEvent { importance: Importance::Normal, options: ResponseOptions::default(), change_key: "ck-9".into(), ..planning.clone() };
    let silent = EventsDownload { has_options: false, events: vec![now.clone()], complete: false, ..october(account, "", Vec::new()) };
    apply_events(&mut s, &silent).unwrap();
    assert_eq!(event_called(&s, "m-1").importance, Importance::Low, "as it is here");
    apply_events(&mut s, &EventsDownload { complete: false, ..october(account, "", vec![now]) }).unwrap();
    let own = event_called(&s, "m-1");
    assert_eq!((own.importance, own.response_options), (Importance::Normal, ResponseOptions::default()));

    // What isn't one of the three is refused as a parameter, and nothing changes.
    for params in [json!({"id": dentist.id}), json!({"id": dentist.id, "value": "urgent!!"}), json!({"id": dentist.id, "value": 7})] {
        assert!(matches!(s.run("calendar.importance", &params), Err(CmdError::Params(_))), "{params}");
    }
    assert!(matches!(s.run("calendar.edit", &json!({"id": dentist.id, "importance": "huge"})), Err(CmdError::Params(_))));
    assert!(matches!(s.run("calendar.responseOptions", &json!({"id": own.id})), Err(CmdError::Params(_))));
}

#[test]
fn a_teams_meeting_is_made_by_the_server_and_comes_back_with_its_link() {
    let (mut s, account, main, _) = session();
    let local = s.mailbox.calendars.iter().find(|c| c.origin.is_local()).map(|c| c.id).unwrap();
    let meeting =
        json!({"title": "Sync", "start": "2026-10-20T10:00", "attendees": "bo@example.org", "online": true, "calendar": main, "send": true});
    let made = run(&mut s, "calendar.newMeeting", meeting.clone())["id"].as_u64().unwrap();
    assert_eq!(s.mailbox.event(made).unwrap().online, Some(OnlineMeeting::default()));
    // Until the server has made it there is nothing to join by.
    assert_eq!(refused(&mut s, "calendar.join", json!({"id": made})), "The account's server hasn't given this meeting a link to join by yet.");
    let upload = event_upload(&s, account).unwrap();
    assert_eq!((upload.ops.len(), upload.ops[0].fields.online), (1, Some(OnlineProvider::Teams)));
    let mut answer = said(&upload, EventResult::Done, "");
    (answer.outcomes[0].online, answer.outcomes[0].join_url) = (Some(true), JOIN.into());
    let applied = apply_event_outcomes(&mut s, &answer).unwrap();
    assert!(applied.messages.is_empty() && s.mailbox.event_changes.is_empty(), "{applied:?}");
    assert_eq!(s.mailbox.event(made).unwrap().online, Some(OnlineMeeting { provider: OnlineProvider::Teams, join_url: JOIN.into() }));
    assert_eq!(run(&mut s, "calendar.join", json!({"id": made})), json!({"id": made, "url": JOIN, "provider": "teams"}));
    assert_eq!(run(&mut s, "calendar.get", json!({"id": made}))["online"], json!({"provider": "teams", "joinUrl": JOIN}));

    // Once the server has made it, it stays one: taking it back is refused, by every way of asking.
    let stays = "The account's server has made this a Teams meeting, and it stays one: that can't be taken back from here.";
    let snapshot = s.mailbox.clone();
    for (command, params) in [
        ("calendar.teamsMeeting", json!({"id": made, "send": true})),
        ("calendar.teamsMeeting", json!({"id": made, "value": false, "send": true})),
        ("calendar.edit", json!({"id": made, "online": false, "send": true})),
    ] {
        assert_eq!(refused(&mut s, command, params.clone()), stays, "{command} {params}");
        assert!(s.mailbox == snapshot);
    }
    // Asked for what it is already: nothing to tell anybody.
    run(&mut s, "calendar.teamsMeeting", json!({"id": made, "value": true}));
    assert!(s.mailbox.event_changes.is_empty());

    // A server that won't have it: the meeting is made without, and that is said plainly.
    let other = run(
        &mut s,
        "calendar.newMeeting",
        json!({"title": "Review", "start": "2026-10-21T10:00", "attendees": "bo@example.org", "online": true, "send": true}),
    );
    let other = other["id"].as_u64().unwrap();
    let upload = event_upload(&s, account).unwrap();
    let mut answer = said(&upload, EventResult::Done, "Microsoft Graph answered with status 400 (ErrorNotSupported)");
    answer.outcomes[0].online = Some(false);
    let applied = apply_event_outcomes(&mut s, &answer).unwrap();
    assert_eq!(
        applied.messages,
        [
            "\"Review\" couldn't be made a Teams meeting: the account's server wouldn't have it (Microsoft Graph answered with status 400 (ErrorNotSupported)). The meeting itself is saved, without a link to join."
        ]
    );
    let review = s.mailbox.event(other).unwrap().clone();
    assert_eq!((&review.online, review.origin.id.as_str(), review.attendees.len()), (&None, format!("made-{other}").as_str(), 1));
    assert!(s.mailbox.event_changes.is_empty(), "and nothing more is tried");
    assert_eq!(refused(&mut s, "calendar.join", json!({"id": other})), "This isn't an online meeting.");

    // Turned on for a meeting that is there: an update, on the owner's yes; the link comes back.
    let update = "1 person is invited to this meeting, and changing it makes the account's server send them an update by mail. Nothing was changed. Say that this is meant with \"send\": true.";
    assert_eq!(refused(&mut s, "calendar.teamsMeeting", json!({"id": other})), update);
    assert_eq!(run(&mut s, "calendar.teamsMeeting", json!({"id": other, "send": true}))["online"], true);
    let upload = event_upload(&s, account).unwrap();
    assert_eq!(upload.ops[0].fields, EventFields { online: Some(OnlineProvider::Teams), ..Default::default() });
    let mut answer = said(&upload, EventResult::Done, "");
    (answer.outcomes[0].online, answer.outcomes[0].join_url) = (Some(true), "javascript:alert(1)".into());
    apply_event_outcomes(&mut s, &answer).unwrap();
    // (What isn't an https address is no link: the meeting is online, with nothing to follow.)
    assert_eq!(s.mailbox.event(other).unwrap().online, Some(OnlineMeeting::default()));
    assert!(s.mailbox.event_changes.is_empty());

    // Before the server has heard of it, it can still be taken back.
    let third = run(
        &mut s,
        "calendar.newMeeting",
        json!({"title": "Maybe", "start": "2026-10-22T10:00", "attendees": "bo@example.org", "online": true, "send": true}),
    );
    run(&mut s, "calendar.teamsMeeting", json!({"id": third["id"], "value": false, "send": true}));
    assert_eq!(ops(&s, account)[0].fields.online, None);
    push(&mut s, account, EventResult::Done, "");

    // A meeting kept here that came with somebody's link to join by (an invitation from the
    // mail), put into the server's calendar: the server is not asked to make a meeting of its
    // own for it. That is only asked for a meeting that has no link yet.
    let theirs = Event {
        calendar: local,
        title: "Their call".into(),
        start: clock(23, 9, 0),
        end: clock(23, 10, 0),
        online: Some(OnlineMeeting { provider: OnlineProvider::Teams, join_url: JOIN.into() }),
        ..Default::default()
    };
    let theirs = s.mailbox.add_event(theirs).unwrap();
    run(&mut s, "calendar.edit", json!({"id": theirs, "calendar": main}));
    let told = ops(&s, account);
    assert_eq!((told.len(), told[0].kind, told[0].fields.online), (1, EventChangeKind::Create, None));
    push(&mut s, account, EventResult::Done, "");

    // A calendar on this computer has no server to make one; neither has one whose account can't.
    let kept_here = "A Teams meeting is made by an account's server, and this calendar is kept on this computer only.";
    assert_eq!(refused(&mut s, "calendar.new", json!({"title": "Solo", "online": true, "calendar": local})), kept_here);
    let solo = run(&mut s, "calendar.new", json!({"title": "Solo", "calendar": local}))["id"].clone();
    assert_eq!(refused(&mut s, "calendar.teamsMeeting", json!({"id": solo})), kept_here);
    assert_eq!(crate::cmd::calendar::teams_refusal(&s, local).as_deref(), Some(kept_here));
    assert_eq!(crate::cmd::calendar::teams_refusal(&s, main), None);
    // (A meeting that is kept here because nobody is to be invited yet is kept without it.)
    let quiet =
        run(&mut s, "calendar.newMeeting", json!({"title": "Quiet", "attendees": "bo@example.org", "online": true, "calendar": main, "send": false}));
    assert_eq!((quiet["keptHere"].as_bool(), &s.mailbox.event(quiet["id"].as_u64().unwrap()).unwrap().online), (Some(true), &None));
    s.mailbox.calendars.iter_mut().find(|c| c.id == main).unwrap().online_providers = Some(vec![OnlineProvider::Skype]);
    let cannot = "The account of the calendar \"Calendar\" can't make Teams meetings.";
    assert_eq!(refused(&mut s, "calendar.newMeeting", meeting), cannot);
    assert_eq!(crate::cmd::calendar::teams_refusal(&s, main).as_deref(), Some(cannot));

    // Somebody else's meeting: whether it is held online is the organizer's to say. Its link is
    // what its server says it is, and only an https address is kept of that.
    let online = |link: &str| Some(OnlineMeeting { provider: OnlineProvider::Teams, join_url: link.into() });
    serve(
        &mut s,
        account,
        "",
        vec![
            RemoteEvent { online: online(JOIN), ..their_meeting("g-1", "Board", at(15, 13, 0)) },
            RemoteEvent { online: online("http://teams.example.org/plain"), ..their_meeting("g-2", "Plain", at(16, 13, 0)) },
            RemoteEvent { online: online("https://user:pw@teams.example.org/x"), ..their_meeting("g-3", "Tricky", at(17, 13, 0)) },
            their_meeting("g-4", "Offline", at(18, 13, 0)),
        ],
    );
    let (first, offline) = (event_called(&s, "g-1").id, event_called(&s, "g-4").id);
    assert_eq!(run(&mut s, "calendar.join", json!({"id": first}))["url"], JOIN);
    for name in ["g-2", "g-3"] {
        assert_eq!(event_called(&s, name).online, online(""), "{name}");
    }
    let theirs = "This meeting is kept by the server of Ada, and somebody else organizes it. Whether it is held online is for its organizer to say.";
    assert_eq!(refused(&mut s, "calendar.teamsMeeting", json!({"id": offline, "value": true})), theirs);
}
