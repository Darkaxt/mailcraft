// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Contacts both ways against a small stand-in for Graph's contacts on loopback (#1917): folders
//! and their children, lists of changes from a position and a position forgotten, shared
//! mailboxes, every answer to a change, hostile answers and the caps. Nobody's real mailbox:
//! `example.org` people only.

use std::sync::{Arc, Mutex};

use mailcraft_model::Labeled;
use mailcraft_model::contact_sync::{ContactChangeKind, ContactField, ContactFolder, ContactOp, ContactResult, ContactsUpload};
use mailcraft_model::remote::RemoteContact;
use proptest::prelude::*;
use serde_json::{Value, json};

use super::contacts::{push_contacts_at, read_contacts_at};
use crate::fake::{FakeHttp, json_answer};
use crate::http;

const TOKEN: &str = "graph.acc-ess_tok.en-0123456789";
const MAIN: &str = "main-folder=";

/// One contact the stand-in keeps: its id, its folder, its properties, and when it last changed
/// (the stand-in's own count of changes).
#[derive(Clone)]
struct Kept {
    id: String,
    folder: String,
    body: Value,
    changed: u64,
    gone: bool,
}

/// Graph's contacts as the stand-in has them: mailboxes by `me` or address, each with folders
/// `(id, name, parent)` and contacts; who may be read; what is answered next to a change.
#[derive(Default)]
struct State {
    folders: Vec<(String, String, String, String)>,
    contacts: Vec<Kept>,
    count: u64,
    /// The count from which a list of changes is no longer had (a position older is 410).
    forgot_before: u64,
    /// Mailboxes besides `me` that may be read.
    open: Vec<String>,
    /// The status the next change is answered with, when it isn't to be done.
    next_status: Option<u16>,
    made: u64,
    /// The list of the main folder's children fails.
    fail_listing: bool,
}

impl State {
    fn add_folder(&mut self, mailbox: &str, id: &str, name: &str, parent: &str) {
        self.folders.push((mailbox.into(), id.into(), name.into(), parent.into()));
    }

    fn add(&mut self, mailbox: &str, folder: &str, id: &str, body: Value) {
        self.count += 1;
        let folder = if folder == MAIN { format!("{mailbox}:{MAIN}") } else { folder.to_string() };
        self.contacts.push(Kept { id: id.into(), folder, body, changed: self.count, gone: false });
    }
}

fn person(id: &str, name: &str, email: &str) -> Value {
    json!({"id": id, "changeKey": format!("ck-{id}"), "displayName": name, "givenName": name, "emailAddresses": [{"name": format!("{name} (work)"), "address": email}]})
}

/// The stand-in, answering as Graph's reference has it for what it knows, and 400 else.
fn stand_in(state: Arc<Mutex<State>>) -> FakeHttp {
    let port = Arc::new(std::sync::atomic::AtomicU16::new(0));
    let known = port.clone();
    let server = FakeHttp::start(move |_, request| {
        let base = format!("http://127.0.0.1:{}", known.load(std::sync::atomic::Ordering::Relaxed));
        answer(&mut state.lock().unwrap(), request, &base)
    });
    port.store(server.port, std::sync::atomic::Ordering::Relaxed);
    server
}

fn page(value: Vec<Value>, link: (&str, String)) -> Vec<u8> {
    let mut page = json!({"value": value});
    page[link.0] = json!(link.1);
    json_answer("200 OK", &page.to_string())
}

fn error(status: &str, code: &str) -> Vec<u8> {
    json_answer(status, &json!({"error": {"code": code, "message": "no"}}).to_string())
}

fn answer(state: &mut State, request: &str, base: &str) -> Vec<u8> {
    let line = request.lines().next().unwrap_or("");
    let mut words = line.split(' ');
    let (method, target) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    if !request.contains(&format!("Authorization: Bearer {TOKEN}")) {
        return error("401 Unauthorized", "InvalidAuthenticationToken");
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query = http::pairs(query);
    let param = |name: &str| query.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
    let segments: Vec<String> = path.trim_start_matches("/v1.0/").split('/').map(http::decode).collect();
    let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
    let (mailbox, rest) = match segments.as_slice() {
        ["me", rest @ ..] => ("me".to_string(), rest),
        ["users", address, rest @ ..] => (address.to_string(), rest),
        _ => return error("400 Bad Request", "BadRequest"),
    };
    if mailbox != "me" && !state.open.contains(&mailbox) {
        return error("403 Forbidden", "ErrorAccessDenied");
    }
    let main = format!("{mailbox}:{MAIN}");
    let folder_of = |id: &str| if id == MAIN { main.clone() } else { id.to_string() };
    let body = request.split_once("\r\n\r\n").map_or("", |(_, b)| b);
    match (method, rest) {
        ("GET", ["contactFolders"]) if state.fail_listing => error("500 Internal Server Error", "Busy"),
        ("GET", ["contactFolders"]) => {
            let list =
                state.folders.iter().filter(|f| f.0 == mailbox && f.3.is_empty()).map(|f| json!({"id": f.1, "displayName": f.2})).collect::<Vec<_>>();
            json_answer("200 OK", &json!({"value": list}).to_string())
        }
        ("GET", ["contactFolders", parent, "childFolders"]) => {
            let list =
                state.folders.iter().filter(|f| f.0 == mailbox && f.3 == *parent).map(|f| json!({"id": f.1, "displayName": f.2})).collect::<Vec<_>>();
            json_answer("200 OK", &json!({"value": list}).to_string())
        }
        ("GET", ["contacts"]) => {
            let first: Vec<Value> =
                state.contacts.iter().filter(|c| c.folder == main && !c.gone).take(1).map(|_| json!({"parentFolderId": MAIN})).collect();
            json_answer("200 OK", &json!({"value": first}).to_string())
        }
        ("GET", ["contactFolders", folder, "contacts", "delta"]) => {
            let folder = folder_of(folder);
            let from: u64 = param("$deltatoken").and_then(|t| t.parse().ok()).unwrap_or(0);
            if from > 0 && from < state.forgot_before {
                return error("410 Gone", "SyncStateNotFound");
            }
            let skip: usize = param("$skiptoken").and_then(|t| t.parse().ok()).unwrap_or(0);
            let changed: Vec<&Kept> = state.contacts.iter().filter(|c| c.folder == folder && c.changed > from && !(from == 0 && c.gone)).collect();
            let entries: Vec<Value> = changed
                .iter()
                .skip(skip)
                .take(2)
                .map(|c| if c.gone { json!({"id": c.id, "@removed": {"reason": "deleted"}}) } else { c.body.clone() })
                .collect();
            let here = format!("{base}{path}");
            if changed.len() > skip + 2 {
                let token = from.to_string();
                page(
                    entries,
                    ("@odata.nextLink", format!("{here}?{}", http::form(&[("$deltatoken", &token), ("$skiptoken", &(skip + 2).to_string())]))),
                )
            } else {
                page(entries, ("@odata.deltaLink", format!("{here}?{}", http::form(&[("$deltatoken", &state.count.max(1).to_string())]))))
            }
        }
        ("GET", [.., "contacts", id]) => match state.contacts.iter().find(|c| c.id == *id && !c.gone) {
            Some(c) => json_answer("200 OK", &json!({"emailAddresses": c.body["emailAddresses"]}).to_string()),
            None => error("404 Not Found", "ErrorItemNotFound"),
        },
        (_, _) if method != "GET" && state.next_status.is_some() => {
            let status = state.next_status.take().unwrap_or(500);
            let words = match status {
                429 => "429 Too Many Requests\r\nRetry-After: 120",
                403 => "403 Forbidden",
                404 => "404 Not Found",
                409 => "409 Conflict",
                412 => "412 Precondition Failed",
                400 => "400 Bad Request",
                _ => "500 Internal Server Error",
            };
            error(words, "Refused")
        }
        ("POST", [.., "contacts"]) => {
            let folder = match rest {
                ["contacts"] => main.clone(),
                ["contactFolders", folder, "contacts"] => folder_of(folder),
                _ => return error("400 Bad Request", "BadRequest"),
            };
            state.made += 1;
            let id = format!("made-{}=", state.made);
            let mut made: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            made["id"] = json!(id);
            made["changeKey"] = json!("ck-made");
            state.count += 1;
            state.contacts.push(Kept { id, folder, body: made.clone(), changed: state.count, gone: false });
            json_answer("201 Created", &made.to_string())
        }
        ("PATCH", [.., "contacts", id]) => {
            state.count += 1;
            let count = state.count;
            let Some(c) = state.contacts.iter_mut().find(|c| c.id == *id && !c.gone) else { return error("404 Not Found", "ErrorItemNotFound") };
            let patch: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            for (name, value) in patch.as_object().into_iter().flatten() {
                c.body[name] = value.clone();
            }
            c.body["changeKey"] = json!(format!("ck-{count}"));
            c.changed = count;
            json_answer("200 OK", &c.body.to_string())
        }
        ("DELETE", [.., "contacts", id]) => {
            state.count += 1;
            let count = state.count;
            match state.contacts.iter_mut().find(|c| c.id == *id && !c.gone) {
                Some(c) => {
                    (c.gone, c.changed) = (true, count);
                    b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                }
                None => error("404 Not Found", "ErrorItemNotFound"),
            }
        }
        _ => error("400 Bad Request", "BadRequest"),
    }
}

/// A mailbox with two contacts in its main folder, a folder Team with one, and Team/Old under it.
fn mailbox() -> Arc<Mutex<State>> {
    let mut state = State::default();
    state.add("me", MAIN, "ada=", person("ada=", "Ada", "ada@example.org"));
    state.add("me", MAIN, "bo=", person("bo=", "Bo", "bo@example.org"));
    state.add_folder("me", "team=", "Team", "");
    state.add_folder("me", "old=", "Old", "team=");
    state.add("me", "team=", "cy=", person("cy=", "Cy", "cy@example.org"));
    Arc::new(Mutex::new(state))
}

/// What the mailbox would keep of a read: each folder with its position.
fn kept_from(read: &super::ContactsRead) -> Vec<ContactFolder> {
    read.downloads
        .iter()
        .map(|d| {
            let f = d.folder.clone().unwrap_or_default();
            ContactFolder {
                remote: f.id,
                name: f.name,
                owner: f.owner,
                writable: d.folder.as_ref().is_none_or(|f| f.writable),
                delta: d.delta.clone(),
                ..Default::default()
            }
        })
        .collect()
}

#[test]
fn every_folder_is_read_whole_the_first_time_parents_first() {
    let before = mailcraft_time::now();
    let server = stand_in(mailbox());
    let read = read_contacts_at(&server.url(""), TOKEN, &[], &[]);
    assert!(read.errors.is_empty() && !read.token_refused, "{:?}", read.errors);
    assert_eq!(read.downloads.len(), 3);
    // Each says when its reading started.
    assert!(read.downloads.iter().all(|d| d.read_at >= before && d.read_at <= mailcraft_time::now()));
    let main = &read.downloads[0];
    assert!(main.folder.is_none() && main.complete && !main.delta.is_empty());
    let mut names: Vec<&str> = main.contacts.iter().map(|c| c.display_name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Ada", "Bo"]);
    let team = read.downloads[1].folder.as_ref().unwrap();
    assert_eq!((team.id.as_str(), team.name.as_str(), team.parent.as_str(), team.writable), ("team=", "Team", "", true));
    let old = read.downloads[2].folder.as_ref().unwrap();
    assert_eq!((old.id.as_str(), old.parent.as_str()), ("old=", "team="));
    assert!(read.downloads[2].complete && read.downloads[2].contacts.is_empty());
    // Categories the server doesn't name are left as they are here; those it names are read.
    assert_eq!(read.downloads[1].contacts[0].categories, None);
}

#[test]
fn a_later_round_brings_only_what_changed_and_what_went() {
    let state = mailbox();
    let server = stand_in(state.clone());
    let first = read_contacts_at(&server.url(""), TOKEN, &[], &[]);
    {
        let mut s = state.lock().unwrap();
        s.count += 1;
        let count = s.count;
        let bo = s.contacts.iter_mut().find(|c| c.id == "bo=").unwrap();
        (bo.body["displayName"], bo.changed) = (json!("Bo Marsh"), count);
        s.count += 1;
        let count = s.count;
        let ada = s.contacts.iter_mut().find(|c| c.id == "ada=").unwrap();
        (ada.gone, ada.changed) = (true, count);
    }
    let second = read_contacts_at(&server.url(""), TOKEN, &kept_from(&first), &[]);
    let main = &second.downloads[0];
    assert!(!main.complete, "a list of changes is not the whole folder");
    assert_eq!(main.contacts.iter().map(|c| c.display_name.as_str()).collect::<Vec<_>>(), ["Bo Marsh"]);
    assert_eq!(main.gone, ["ada="]);
    assert!(!main.delta.is_empty() && main.delta != first.downloads[0].delta);
    // Nothing changed in Team: nothing comes, and it is still not the whole folder.
    assert!(second.downloads[1].contacts.is_empty() && !second.downloads[1].complete);
}

fn op(kind: ContactChangeKind, remote: &str, fields: &[ContactField], values: RemoteContact) -> ContactOp {
    ContactOp { kind, contact: 7, remote: remote.into(), fields: fields.iter().copied().collect(), values, ..Default::default() }
}

fn upload(ops: Vec<ContactOp>) -> ContactsUpload {
    ContactsUpload { account: 1, email: "owner@example.org".into(), ops }
}

#[test]
fn a_new_contact_is_made_in_its_folder_and_comes_back_named() {
    let state = mailbox();
    let server = stand_in(state.clone());
    let values = RemoteContact {
        display_name: "Eve Stone".into(),
        first: "Eve".into(),
        emails: vec![Labeled::new("", "eve@example.org")],
        phones: vec![Labeled::new("mobile", "+44 7700 900001"), Labeled::new("work", "+44 20 7946 0001"), Labeled::new("home", "+44 20 7946 0002")],
        websites: vec!["https://eve.example.org".into(), "https://more.example.org".into()],
        birthday: mailcraft_time::Date::new(1990, 4, 2),
        categories: Some(vec!["Friends".into()]),
        ..Default::default()
    };
    let mut new = op(ContactChangeKind::Create, "", &ContactField::ALL, values);
    new.folder = "team=".into();
    let done = push_contacts_at(&server.url(""), TOKEN, &upload(vec![new]));
    let outcome = &done.outcomes[0];
    assert_eq!(
        (outcome.result, outcome.status, outcome.remote.as_str(), outcome.change_key.as_str()),
        (ContactResult::Done, 201, "made-1=", "ck-made")
    );
    let s = state.lock().unwrap();
    let made = s.contacts.iter().find(|c| c.id == "made-1=").unwrap();
    assert_eq!(made.folder, "team=");
    assert_eq!(made.body["emailAddresses"], json!([{"address": "eve@example.org", "name": "Eve Stone"}]));
    assert_eq!(made.body["mobilePhone"], json!("+44 7700 900001"));
    assert_eq!(made.body["businessPhones"], json!(["+44 20 7946 0001"]));
    assert_eq!(made.body["homePhones"], json!(["+44 20 7946 0002"]));
    assert_eq!(made.body["businessHomePage"], json!("https://eve.example.org"));
    assert_eq!(made.body["birthday"], json!("1990-04-02T12:00:00Z"));
    assert_eq!(made.body["categories"], json!(["Friends"]));
}
