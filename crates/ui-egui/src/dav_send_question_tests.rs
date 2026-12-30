// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The question of whether what is changed here goes to an account's calendar and contacts servers
//! (#209) in the window: it is the owner's to answer and nobody else's, about the servers it named;
//! and the settings window in the smallest window there is.

use std::sync::mpsc;

use egui_kittest::kittest::Queryable as _;
use mailcraft_engine::agent::{Access, Class, access};
use mailcraft_model::{DavCollectionState, Id};
use serde_json::json;

use crate::dav_settings::COMMAND;
use crate::dialogs::Dialog;
use crate::people_view::testing::{self, Window};

const CAL: &str = "https://dav.example.org/cal/";
const CARD: &str = "https://cards.example.net/card/";
const YES: &str = "Send My Changes";

/// A window whose mailbox has these accounts, each with a server for calendars and another for
/// contacts, read, and nobody asked yet.
fn window(emails: &[&str]) -> (Window, Vec<Id>) {
    let mut w = testing::window("view.mail");
    let app = w.state_mut();
    let _ = app.execute("ui.dismissReminder", json!({"all": true}));
    app.session.switch_dav(None);
    app.session.prefs.offline = true;
    let mut ids = Vec::new();
    for email in emails {
        let id = app.execute("account.add", json!({"email": email, "incoming": {"host": "imap.example.org"}})).unwrap()["id"].as_u64().unwrap();
        app.execute("account.davSet", json!({"id": id, "calendarHomes": [CAL], "contactHomes": [CARD]})).unwrap();
        let dav = app.session.mailbox.account_mut(id).unwrap().dav.as_mut().unwrap();
        dav.collections.push(DavCollectionState { href: format!("{CAL}work/"), read_only: false, ..Default::default() });
        dav.collections.push(DavCollectionState { href: format!("{CARD}book/"), contacts: true, read_only: false, ..Default::default() });
        ids.push(id);
    }
    app.session.mailbox_changed();
    app.services.dav = Some(Box::new(|_| mpsc::channel().1));
    w.run_steps(4);
    (w, ids)
}

fn asked(w: &Window) -> Option<(Id, String)> {
    match &w.state().dialog {
        Some(Dialog::Confirm { command, params, ask }) if command == COMMAND => Some((params["account"].as_u64().unwrap(), ask.text.clone())),
        _ => None,
    }
}

fn answer(w: &Window, account: Id) -> (Option<bool>, Option<bool>) {
    let d = w.state().session.mailbox.account(account).unwrap().dav.as_ref().unwrap();
    (d.send_calendars, d.send_contacts)
}

fn click(w: &mut Window, label: &str) {
    w.get_by_label(label).click();
    w.run_steps(5);
}

#[test]
fn it_names_every_server_and_asks_one_account_after_the_other() {
    let (mut w, ids) = window(&["ada@example.org", "bo@example.org"]);
    let (first, text) = asked(&w).unwrap();
    assert!(text.contains("dav.example.org, cards.example.net") && text.contains("calendars and contacts"), "{text}");
    click(&mut w, YES);
    assert_eq!(answer(&w, first), (Some(true), Some(true)));
    let (second, text) = asked(&w).unwrap();
    assert!(second != first && ids.contains(&second) && text.contains("bo@example.org"), "{text}");
    assert_eq!(answer(&w, second), (None, None));
    click(&mut w, "Keep Read-Only");
    assert_eq!((answer(&w, first), answer(&w, second)), ((Some(true), Some(true)), (Some(false), Some(false))));
    assert!(asked(&w).is_none());
}

/// The server, the name that signs in or the account's address changes while the question is open:
/// the yes was to the other one, and the owner is asked about this one.
#[test]
fn an_answer_about_another_server_or_sign_in_is_none() {
    let changes = [
        ("account.davSet", json!({"calendarHomes": ["https://other.example/cal/"]})),
        ("account.davSet", json!({"username": "grace"})),
        ("account.edit", json!({"email": "eve@example.org"})),
    ];
    for (command, mut params) in changes {
        let (mut w, ids) = window(&["ada@example.org"]);
        let Some(Dialog::Confirm { params: old, ask, .. }) = &w.state().dialog else { panic!("not asked") };
        let mut old = old.clone();
        old.as_object_mut().unwrap().extend(ask.with.as_object().unwrap().clone());
        params["id"] = json!(ids[0]);
        w.state_mut().execute(command, params).unwrap();
        assert_eq!(w.state_mut().execute(COMMAND, old).unwrap(), json!({"pending": COMMAND}), "{command}");
        assert_eq!(answer(&w, ids[0]), (None, None), "{command}");
        // Asked again, about what is there now. (A server just named is read first.)
        w.state_mut().set_dialog(None);
        let dav = w.state_mut().session.mailbox.account_mut(ids[0]).unwrap().dav.as_mut().unwrap();
        dav.collections = vec![DavCollectionState { href: format!("{CAL}work/"), read_only: false, ..Default::default() }];
        w.state_mut().session.mailbox_changed();
        w.run_steps(4);
        assert!(asked(&w).is_some(), "{command}");
        click(&mut w, YES);
        assert_eq!(answer(&w, ids[0]).0, Some(true), "{command}");
    }
}

/// Answered or put off, another server or address of the account is asked about in the same session,
/// and the same one isn't.
#[test]
fn another_place_is_asked_about_in_the_same_session() {
    for label in [YES, "Not Now"] {
        for (command, mut params) in
            [("account.edit", json!({"email": "eve@example.org"})), ("account.davSet", json!({"calendarHomes": ["https://other.example/cal/"]}))]
        {
            let (mut w, ids) = window(&["ada@example.org"]);
            click(&mut w, label);
            w.state_mut().session.mailbox_changed();
            w.run_steps(4);
            assert!(asked(&w).is_none(), "{label}: not twice");
            params["id"] = json!(ids[0]);
            w.state_mut().execute(command, params).unwrap();
            let dav = w.state_mut().session.mailbox.account_mut(ids[0]).unwrap().dav.as_mut().unwrap();
            dav.collections = vec![DavCollectionState { href: format!("{CAL}work/"), read_only: false, ..Default::default() }];
            w.state_mut().session.mailbox_changed();
            w.run_steps(4);
            assert!(asked(&w).is_some(), "{label} {command}");
        }
    }
}

/// An agent, whatever it was allowed, and a script on the control channel can't answer, by the
/// command or by the window's buttons.
#[test]
fn nobody_but_the_owner_answers() {
    let (mut w, ids) = window(&["ada@example.org"]);
    let account = ids[0];
    assert_eq!(access(COMMAND), Some(Access::Never));
    let ctx = w.ctx.clone();
    let Some(Dialog::Confirm { params, .. }) = &w.state().dialog else { panic!("not asked") };
    let params = json!({"account": account, "about": params["about"], "calendars": true, "contacts": true});
    for agent in [None, Some(Vec::new()), Some(Class::ALL.to_vec())] {
        for (method, p) in [("engine.execute", json!({"command": COMMAND, "params": params})), (COMMAND, params.clone())] {
            let (mut req, _reply) = crate::ControlRequest::new(method, p.clone());
            req.agent.clone_from(&agent);
            let _ = crate::control::handle(w.state_mut(), &ctx, &req);
            assert_eq!(answer(&w, account), (None, None), "{agent:?} {method}");
        }
    }
    w.state_mut().asking.clear();
    // A click the control channel sends on a button of the question.
    for kind in ["questionAction", "questionAlternate", "questionCancel"] {
        w.run_steps(6);
        if asked(&w).is_none() {
            w.state_mut().ask_dav_sending(account);
            w.run_steps(6);
        }
        let (req, _reply) = crate::ControlRequest::new("ui.click", json!({"kind": kind, "id": 0}));
        let _ = crate::control::handle(w.state_mut(), &ctx, &req);
        for _ in 0..8 {
            let mut raw = std::mem::take(w.input_mut());
            w.state_mut().raw_input_hook(&mut raw);
            *w.input_mut() = raw;
            w.step();
        }
        assert_eq!(answer(&w, account), (None, None), "{kind}");
    }
    // The owner's own click is another matter.
    w.run_steps(6);
    w.state_mut().set_dialog(None);
    w.state_mut().ask_dav_sending(account);
    w.run_steps(6);
    click(&mut w, YES);
    assert_eq!(answer(&w, account), (Some(true), Some(true)));
}
