// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Whether changes go to an account's calendar and contacts servers is the owner's word for that
//! account (#209), and what a server without versions of its events is changed with: nothing.

use mailcraft_model::Id;
use serde_json::json;

use super::dav_sync_tests::{COLLECTION, apply, change, listing, read};
use crate::Session;

const HOME: &str = "https://dav.example.org/cal/ada/";

/// With a server the owner said yes to, or (`agent`) one nobody answered for.
fn session(agent: bool) -> (Session, Id) {
    let mut s = Session::empty();
    s.switch_dav(None);
    s.clock.offset = Some(0);
    let account = json!({"email": "ada@example.org", "incoming": {"host": "imap.example.org"}, "outgoing": {"host": "smtp.example.org"}});
    let id = s.run("account.add", &account).unwrap()["id"].as_u64().unwrap();
    s.agent = agent.then(Vec::new);
    s.run("account.davSet", &json!({"id": id, "calendarHomes": [HOME]})).unwrap();
    s.agent = None;
    if !agent {
        yes(&mut s, id);
    }
    (s, id)
}

fn yes(s: &mut Session, id: Id) {
    crate::cmd::dav_account::answer_sending(s, id, Some(true), Some(true)).unwrap();
}

fn said(s: &Session, id: Id) -> (Option<bool>, Option<bool>) {
    let d = s.mailbox.account(id).unwrap().dav.as_ref().unwrap();
    (d.send_calendars, d.send_contacts)
}

fn event(title: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART:20261122T100000Z\r\nDTEND:20261122T110000Z\r\nSUMMARY:{title}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

/// No command gives a yes, whoever runs it; and one is of the kinds that have a server.
#[test]
fn no_command_turns_sending_on() {
    let (mut s, id) = session(true);
    assert_eq!(said(&s, id), (None, None));
    assert!(!s.sends_calendar_changes(id) && !s.sends_contact_changes(id));
    s.run("account.davSet", &json!({"id": id, "separatePassword": true})).unwrap();
    assert_eq!(said(&s, id), (None, None), "the owner's own hand on the command turns nothing on either");
    assert!(s.run("account.davSend", &json!({"id": id, "calendars": true})).is_err(), "there is no such command");
    yes(&mut s, id);
    assert_eq!(said(&s, id), (Some(true), None), "it has no contacts server to say yes to");
    assert!(s.sends_calendar_changes(id) && !s.sends_contact_changes(id));
    // As an earlier version's file has it, or one with something else there.
    for file in [json!({"calendarHomes": [HOME]}), json!({"calendarHomes": [HOME], "sendCalendars": "yes", "sendContacts": 1})] {
        let d: mailcraft_model::DavServer = serde_json::from_value(file).unwrap();
        assert_eq!(d.sending_unasked(), (true, false));
    }
}

/// A yes is for the servers and the sign-in it was given for.
#[test]
fn a_yes_goes_with_its_server_and_its_sign_in() {
    const CARDS: &str = "https://dav.example.org/card/ada/";
    let elsewhere = [
        ("account.davSet", json!({"calendarHomes": ["https://other.example.org/cal/"]})),
        ("account.davSet", json!({"calendarHomes": [HOME, "https://other.example.org/cal/"]})),
        ("account.davSet", json!({"contactHomes": ["https://other.example.org/card/"]})),
        ("account.davSet", json!({"username": "grace"})),
        ("account.davSet", json!({"trusted": "ab".repeat(32)})),
        ("account.edit", json!({"email": "eve@example.org"})),
    ];
    for (command, mut params) in elsewhere {
        for agent in [false, true] {
            let (mut s, id) = session(false);
            params["id"] = json!(id);
            s.agent = agent.then(Vec::new);
            s.run(command, &params).unwrap();
            assert_eq!(said(&s, id), (None, None), "{command} {params}");
        }
    }
    // The same place under another name of the account's, and one more kind of the same server's.
    let (mut s, id) = session(false);
    s.run("account.edit", &json!({"id": id, "name": "Ada's"})).unwrap();
    s.run("account.davSet", &json!({"id": id, "contactHomes": [CARDS]})).unwrap();
    assert_eq!(said(&s, id), (Some(true), None), "the contacts are still to be asked about");
    yes(&mut s, id);
    s.run("account.davSet", &json!({"id": id, "contactHomes": []})).unwrap();
    s.run("account.davSet", &json!({"id": id, "contactHomes": [CARDS]})).unwrap();
    assert_eq!(said(&s, id), (Some(true), None), "and again once they went and came back");
    // One said of calendars isn't one of contacts, though both servers were named before.
    let (mut s, id) = session(false);
    s.run("account.davSet", &json!({"id": id, "contactHomes": ["https://other.example.org/card/"]})).unwrap();
    crate::cmd::dav_account::answer_sending(&mut s, id, Some(true), Some(false)).unwrap();
    s.run("account.davSet", &json!({"id": id, "calendarHomes": ["https://other.example.org/cal/"]})).unwrap();
    assert_eq!(said(&s, id), (None, Some(false)));
}

/// An undo to another address, user name or server brings no yes there; to the same it keeps the answer.
#[test]
fn an_undo_brings_no_yes_to_another_place() {
    let (mut s, id) = session(false);
    yes(&mut s, id);
    let now = s.mailbox.clone();
    let undone = |change: &dyn Fn(&mut mailcraft_model::Account)| {
        let mut accounts = vec![now.account(id).unwrap().clone()];
        change(&mut accounts[0]);
        crate::undo::dav_sending_stays(&mut accounts, &now);
        accounts[0].dav.as_ref().unwrap().send_calendars
    };
    assert_eq!(undone(&|a| a.name = "Ada's".into()), Some(true));
    assert_eq!(undone(&|a| a.email = "eve@example.org".into()), None);
    assert_eq!(undone(&|a| a.dav.as_mut().unwrap().username = "grace".into()), None);
    assert_eq!(undone(&|a| a.dav.as_mut().unwrap().calendar_homes = vec!["https://other.example.org/cal/".into()]), None);
}

/// A mailbox in a file of its own, with `Theirs` read into it from the server, as it came with
/// `etag`: the documents are kept beside it. Taken away again with the value.
struct Filed(std::path::PathBuf);

impl Drop for Filed {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn filed(name: &str, etag: &str) -> (Filed, Session, Id, Id) {
    let (mut s, id) = session(false);
    let dir = std::env::temp_dir().join(format!("mc-dav-two-way-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    s.path = Some(dir.join("box.mailcraft"));
    apply(&mut s, id, Some(listing()), vec![read(vec![change("a.ics", etag, &event("Theirs"))], true, true, "t")]);
    crate::dav_raw::settle();
    let e = s.mailbox.events.values().find(|e| e.title == "Theirs").unwrap().id;
    (Filed(dir), s, id, e)
}

/// What the next request asks of the collection: its token, and the resources it says are here.
fn asked(s: &mut Session, id: Id) -> (String, Vec<String>) {
    s.clock.now = Some(s.now() + 3_600);
    let answer = s.run("sync.davRequest", &json!({"account": id})).unwrap();
    let ask: mailcraft_model::DavAsk = serde_json::from_value(answer["ask"].clone()).unwrap();
    let c = ask.collections.iter().find(|c| c.href == COLLECTION).unwrap();
    (c.sync_token.clone(), c.known.iter().map(|k| k.href.clone()).collect())
}

/// The owner's `title` is an event of this computer's, once, and the server's is shown as it is.
fn copied(s: &Session, title: &str, theirs: &str) {
    let of = |t: &str, here: bool| s.mailbox.events.values().filter(|e| e.title == t && e.origin.id.is_empty() == here).count();
    let all: Vec<_> = s.mailbox.events.values().map(|e| (e.title.clone(), e.origin.id.clone())).collect();
    assert_eq!((of(title, true), of(theirs, false), s.mailbox.event_changes.len()), (1, 1, 0), "{all:?}");
}

/// An answer to what was sent, with nothing read.
fn answered(s: &mut Session, id: Id, more: serde_json::Value) -> serde_json::Value {
    let a = s.mailbox.account(id).unwrap();
    let server = a.dav.as_ref().unwrap().identity(&a.email);
    let generation = s.dav_generation.get(&id).copied().unwrap_or(0);
    let mut result = json!({"account": id, "email": "ada@example.org", "server": server, "generation": generation});
    result.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    s.run("sync.applyDav", &json!({"result": result})).unwrap()
}

/// A server that has nothing at an address it had may be out of order: the collection is read whole.
#[test]
fn a_deletion_that_found_nothing_has_the_calendar_read_whole() {
    let (_dir, mut s, id, e) = filed("missing", "\"1\"");
    s.run("calendar.delete", &json!({"id": e})).unwrap();
    assert_eq!(asked(&mut s, id).0, "t");
    answered(&mut s, id, json!({"deleted": [{"href": format!("{COLLECTION}a.ics"), "outcome": "missing"}]}));
    assert!(s.mailbox.event_changes.is_empty());
    assert_eq!(asked(&mut s, id).0, "", "the next read is whole");
    apply(&mut s, id, None, vec![read(vec![change("a.ics", "\"1\"", &event("Theirs"))], true, true, "t")]);
    assert!(s.mailbox.events.values().any(|e| e.title == "Theirs"), "it is there after all");
}

/// Of a deletion there is nothing to keep, and the answer says which those are.
#[test]
fn stopping_tells_what_is_kept_from_what_was_only_deleted() {
    let (_dir, mut s, id, e) = filed("stop", "\"1\"");
    s.run("calendar.delete", &json!({"id": e})).unwrap();
    let said = s.run("account.davOff", &json!({"id": id, "discard": true})).unwrap();
    assert_eq!((said["lost"].clone(), said["notDeleted"].clone()), (json!([]), json!(["Theirs"])));
}
