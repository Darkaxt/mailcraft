// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A server's no to a password that it doesn't call wrong (#2804): how long what starts by itself
//! waits, what ends the wait, and that it is kept with the mailbox.

use mailcraft_model::sync::{GraphFetchResult, SignInNo, SyncResult};
use mailcraft_model::{Address, FolderKind, Id, Message};
use serde_json::json;

use crate::Session;
use crate::cmd::account::{SyncTotals, apply_sync_part};
use crate::sync_driver::SignInFor::{self, Background, Calendars, Opened, Owner, Round, Send, Watch};

const NOW: i64 = 1_791_993_600;
const MINUTE: i64 = 60;

fn no(ask: bool) -> SignInNo {
    SignInNo { said: "Couldn't check for new mail: sign-in failed: LOGIN failed.".into(), ask }
}

fn rig() -> (Session, Id) {
    let mut s = Session::at(mailcraft_model::Mailbox::with_local_account("", ""), NOW, 0);
    let added = s.run(
        "account.add",
        &json!({"email": "ada@mail.example", "incoming": {"host": "imap.mail.example", "port": 993}, "outgoing": {"host": "smtp.mail.example", "port": 465}}),
    );
    let id = added.unwrap()["id"].as_u64().unwrap();
    (s, id)
}

fn at(s: &mut Session, now: i64) {
    s.clock.now = Some(now);
}

/// Mail for `a`, put in its Outbox at `date`.
fn queue(s: &mut Session, a: Id, date: i64) {
    let folder = s.mailbox.folder_of_kind(a, FolderKind::Outbox).unwrap();
    s.mailbox.add_message(Message { account: a, folder, date, to: vec![Address::new("", "bob@example.org")], ..Default::default() }).unwrap();
}

fn may(s: &Session, a: Id) -> Vec<SignInFor> {
    [Owner, Round, Send, Background, Watch, Opened, Calendars].into_iter().filter(|by| s.may_sign_in(a, *by)).collect()
}

/// The one place every host asks before it takes a password out to sign in with.
#[test]
fn who_may_show_a_server_the_password_after_a_no() {
    let (mut s, a) = rig();
    let all = [Owner, Round, Send, Background, Watch, Opened, Calendars];
    assert_eq!(may(&s, a), all);
    s.note_sign_in_no(a, false, &no(false));
    assert_eq!(may(&s, a), [Owner, Send, Calendars], "busy: the calendars' server may well take it");
    at(&mut s, NOW + MINUTE);
    assert_eq!(may(&s, a), [Owner, Round, Send, Opened, Calendars], "the wait is over: a round tries, or what is opened");
    s.note_sign_in_no(a, false, &no(true));
    assert_eq!(may(&s, a), [Owner, Send]);
    s.end_sign_in_wait(a, false);
    s.note_sign_in_no(a, true, &no(false));
    assert_eq!(may(&s, a), [Owner, Round, Background, Watch, Opened, Calendars]);
    // Another password: the run alone shows it, until the server says something of it.
    s.end_sign_in_wait(a, true);
    let answers = [
        (SyncResult { account: a, partial: true, ..Default::default() }, vec![Owner, Round, Send]),
        (SyncResult { account: a, ..Default::default() }, vec![Owner, Round, Send, Calendars]),
        (SyncResult { account: a, sign_in_unclear: Some(no(false)), ..Default::default() }, vec![Owner, Send, Calendars]),
        (SyncResult { account: a, partial: true, signed_in: true, ..Default::default() }, all.to_vec()),
    ];
    for (answer, then) in answers {
        s.password_typed(a, false);
        s.run_request(a, Owner).unwrap();
        assert_eq!(may(&s, a), [Owner, Round, Send]);
        apply_sync_part(&mut s, &mut SyncTotals::default(), answer).unwrap();
        assert_eq!(may(&s, a), then);
    }
    // The outgoing server's own is another matter, and so is an account without a password.
    s.run("account.edit", &json!({"id": a, "outgoingOwnSignIn": true, "outgoingUsername": "relay"})).unwrap();
    s.password_typed(a, true);
    assert_eq!(may(&s, a), all);
    s.password_typed(a, false);
    s.mailbox.account_mut(a).unwrap().oauth = Some(Default::default());
    assert_eq!(may(&s, a), all);
}

/// Pressing Send is the owner's request: one try, whatever the outgoing server said before.
#[test]
fn a_message_sent_since_the_no_goes_at_once_and_only_once() {
    let (mut s, a) = rig();
    queue(&mut s, a, NOW - 60);
    s.note_sign_in_no(a, true, &no(true));
    at(&mut s, NOW + 30);
    assert!(s.sign_in_waits(a, true));
    queue(&mut s, a, NOW + 30);
    assert!(!s.sign_in_waits(a, true));
    assert_eq!(s.run_request(a, Round).unwrap().outbox.len(), 2);
    s.note_sign_in_no(a, true, &no(true));
    assert!(s.sign_in_waits(a, true));
    // One with a date still to come (another computer's clock) lets nothing go.
    queue(&mut s, a, NOW + 3600);
    assert!(s.sign_in_waits(a, true));
}

/// What an answer says is about the server and the password it was asked with.
#[test]
fn a_no_to_the_old_password_or_the_old_server_is_not_about_the_new_one() {
    let answer = |a, out: bool| SyncResult {
        account: a,
        sign_in_unclear: (!out).then(|| no(true)),
        smtp_sign_in_unclear: out.then(|| no(true)),
        errors: vec![no(true).said],
        ..Default::default()
    };
    let apply = |s: &mut Session, r: SyncResult| apply_sync_part(s, &mut SyncTotals::default(), r).unwrap();
    for out in [false, true] {
        let (mut s, a) = rig();
        s.run_request(a, Owner).unwrap();
        s.password_typed(a, false);
        apply(&mut s, answer(a, out));
        assert!(s.sign_in_trouble(a, out).is_none(), "typed, {out}");
        s.run_request(a, Owner).unwrap();
        let server = if out { "outgoing" } else { "incoming" };
        s.run("account.edit", &json!({"id": a, server: {"host": "new.mail.example", "port": 993}})).unwrap();
        apply(&mut s, answer(a, out));
        assert!(s.sign_in_trouble(a, out).is_none(), "moved, {out}");
        s.run_request(a, Owner).unwrap();
        apply(&mut s, answer(a, out));
        assert!(s.sign_in_trouble(a, out).is_some(), "{out}");
        // Nor does the old password's yes end what the new one was told.
        s.run_request(a, Owner).unwrap();
        s.password_typed(a, false);
        s.note_sign_in_no(a, out, &no(true));
        apply(&mut s, SyncResult { account: a, signed_in: true, smtp_signed_in: Some(true), ..Default::default() });
        assert!(s.sign_in_trouble(a, out).is_some_and(|w| w.ask), "yes, {out}");
    }
    // A download's alike.
    let (mut s, a) = rig();
    let refused = GraphFetchResult { account: a, sign_in_unclear: Some(no(true)), ..Default::default() };
    s.sign_in_begins(a, Background);
    s.password_typed(a, false);
    s.note_download(a, Background, &refused);
    assert!(s.sign_in_trouble(a, false).is_none());
    s.sign_in_begins(a, Background);
    s.note_download(a, Background, &refused);
    assert!(s.sign_in_trouble(a, false).is_some());
    // One that brought something was let in; one that brought nothing says nothing.
    s.note_download(a, Background, &GraphFetchResult { account: a, ..Default::default() });
    assert!(s.sign_in_trouble(a, false).is_some());
    s.note_download(a, Background, &GraphFetchResult { account: a, fetched: vec![Default::default()], ..Default::default() });
    assert!(s.sign_in_trouble(a, false).is_none());
}

/// The words of a file's own are shown to the owner: few, and none that show nothing or turn the text.
#[test]
fn what_a_file_says_a_server_said_is_cleaned() {
    let (mut s, a) = rig();
    s.note_sign_in_no(a, false, &SignInNo { said: format!("a\u{202e}b\u{7}\nc{}", "x".repeat(5000)), ask: true });
    let noted = s.sign_in_trouble(a, false).unwrap().said.clone();
    assert!(noted.chars().count() <= 400 && !noted.contains(['\u{202e}', '\u{7}', '\n']), "{noted}");
    let mut file = serde_json::to_value(&s.mailbox).unwrap();
    let account = file["accounts"].as_array_mut().unwrap().iter_mut().find(|x| x["id"] == json!(a)).unwrap();
    let mut wait = account["signInWaits"][0].clone();
    wait["said"] = json!(format!("a\u{202e}b\u{7}\nc{}", "x".repeat(5000)));
    account["signInWaits"] = json!([wait, wait, wait, "?", wait]);
    let read: mailcraft_model::Mailbox = serde_json::from_value(file).unwrap();
    let waits = &read.account(a).unwrap().sign_in_waits;
    assert_eq!((waits.len(), &waits[0].said), (2, &noted));
}
