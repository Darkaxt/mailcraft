// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Categories and the forwarded mark of an IMAP account, both ways, as the server's keywords: the
//! engine's request and answer with `mailcraft_net::sync` in between, against the in-process fake
//! server.
#![cfg(not(target_arch = "wasm32"))]
#![allow(dead_code)]

#[path = "../../../crates/net/src/fake.rs"]
mod fake;

use fake::{Fake, FakeImap, FakeMailbox, FakeMessage, ImapWorld};
use mailcraft_engine::Session;
use mailcraft_engine::cmd::account::{answer_categories, apply_sync, sync_request, unpushed};
use mailcraft_model::{Id, Mailbox};
use serde_json::{Value, json};

const PASSWORD: &str = "hunter2";
const ANY: &str = "\\Seen \\Flagged \\Answered \\*";

fn message(uid: u32, flags: &str, subject: &str, header: &str) -> FakeMessage {
    let body = format!(
        "From: Bob <bob@example.org>\r\nTo: Ada <ada@example.org>\r\nSubject: {subject}\r\nDate: Tue, 01 Jul 2003 10:52:37 +0200\r\n\
         Message-ID: <{}@example.org>\r\n{header}\r\nThe body of {subject}.\r\n",
        subject.to_lowercase()
    );
    FakeMessage::new(uid, flags, body)
}

struct Rig {
    imap: FakeImap,
    s: Session,
    account: Id,
    /// What the last run had to tell.
    told: Vec<String>,
}

impl Rig {
    /// An account whose server says it keeps `permanent` with a message.
    fn new(permanent: &str) -> Rig {
        let imap = Rig::server(Some(permanent));
        let mut s = Session::at(Mailbox::with_local_account("", ""), 1_800_000_000, 0);
        let account = Rig::account(&mut s, &imap, "ada@example.org");
        let mut r = Rig { imap, s, account, told: Vec::new() };
        r.sync();
        r
    }

    fn account(s: &mut Session, imap: &FakeImap, email: &str) -> Id {
        let id = Rig::unasked(s, imap, email);
        answer_categories(s, id, true).unwrap();
        id
    }

    /// An account whose owner hasn't said whether its categories go to its server.
    fn unasked(s: &mut Session, imap: &FakeImap, email: &str) -> Id {
        let server = json!({"host": "127.0.0.1", "port": imap.port, "security": "none"});
        let params = json!({"email": email, "username": "ada@example.org", "incoming": server, "outgoing": server});
        s.run("account.add", &params).unwrap()["id"].as_u64().unwrap()
    }

    fn server(permanent: Option<&str>) -> FakeImap {
        Fake::imap(ImapWorld {
            user: "ada@example.org".into(),
            password: PASSWORD.into(),
            can_move: true,
            uidplus: true,
            permanent_flags: permanent.map(str::to_string),
            small_keywords: true,
            mailboxes: vec![
                FakeMailbox::new("INBOX", "\\HasNoChildren", 11, vec![message(1, "\\Seen", "One", ""), message(2, "", "Two", "Keywords: Sale\r\n")]),
                FakeMailbox::new("Archive", "\\HasNoChildren \\Archive", 21, Vec::new()),
                FakeMailbox::new("Drafts", "\\HasNoChildren \\Drafts", 31, vec![message(1, "\\Seen \\Draft $forwarded", "Draft", "")]),
                FakeMailbox::new("Trash", "\\HasNoChildren \\Trash", 41, Vec::new()),
            ],
            ..Default::default()
        })
    }

    fn run(&mut self, id: &str, params: Value) {
        self.s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"));
    }

    fn sync(&mut self) -> Value {
        self.sync_of(self.account)
    }

    fn sync_of(&mut self, account: Id) -> Value {
        let mut request = sync_request(&self.s, account).unwrap();
        request.password = PASSWORD.into();
        // (The answer crosses as JSON too, from a host that isn't this process.)
        let result = mailcraft_net::sync(&request);
        let result = serde_json::from_value(serde_json::to_value(&result).unwrap()).unwrap();
        let applied = apply_sync(&mut self.s, result).unwrap();
        self.told = serde_json::from_value(applied["errors"].clone()).unwrap_or_default();
        assert!(self.s.mailbox.clone().repair().is_empty(), "{:?}", self.s.mailbox.clone().repair());
        applied
    }

    fn id(&self, subject: &str) -> Id {
        self.s.mailbox.messages.values().find(|m| m.subject == subject).map(|m| m.id).unwrap()
    }

    fn categorize(&mut self, subject: &str, category: &str, on: bool) {
        let id = self.id(subject);
        self.run("mail.categorize", json!({"id": id, "category": category, "value": on}));
    }

    fn categories(&self, subject: &str) -> Vec<String> {
        self.s.mailbox.message(self.id(subject)).unwrap().categories.clone()
    }

    fn there(&self, raw: &str, uid: u32) -> String {
        self.imap.world().mailbox(raw).messages.iter().find(|m| m.uid == uid).unwrap().flags.clone()
    }

    fn set_there(&self, raw: &str, uid: u32, flags: &str) {
        self.imap.world().mailbox(raw).messages.iter_mut().find(|m| m.uid == uid).unwrap().flags = flags.into();
    }

    fn sent(&self, text: &str) -> usize {
        self.imap.world().sent(text)
    }
}

#[test]
fn a_category_goes_up_and_only_the_difference_is_sent() {
    let mut r = Rig::new(ANY);
    r.set_there("INBOX", 1, "\\Seen $label1 other");
    r.categorize("One", "Project Red", true);
    assert_eq!(unpushed(&r.s, r.account), 1);
    r.sync();
    assert_eq!(r.there("INBOX", 1), "\\Seen $label1 other project&20red");
    // The capitals are the list's, whatever the server made of them; the other program's comes down.
    assert_eq!(r.categories("One"), ["Project Red", "other"]);
    assert_eq!((unpushed(&r.s, r.account), r.told.len()), (0, 0));

    r.categorize("One", "Project Red", false);
    r.sync();
    assert_eq!(r.there("INBOX", 1), "\\Seen $label1 other");
    assert_eq!(r.categories("One"), ["other"]);
    let stores = r.sent("UID STORE");
    assert_eq!(r.sync()["updated"], 0);
    assert_eq!((stores, r.sent("UID STORE")), (2, 2));
}

#[test]
fn what_another_program_changes_comes_down_and_a_change_waiting_here_wins() {
    let mut r = Rig::new(ANY);
    r.categorize("One", "Work", true);
    r.categorize("One", "Home", true);
    r.sync();
    // There: Home goes, Later comes. Here, not sent yet: Work goes, Red comes.
    r.set_there("INBOX", 1, "\\Seen work later junk $mdnsent");
    r.categorize("One", "Work", false);
    r.categorize("One", "Red", true);
    r.sync();
    assert_eq!(r.categories("One"), ["Red", "later"]);
    assert_eq!(r.there("INBOX", 1), "\\Seen later junk $mdnsent red");
}

#[test]
fn a_category_the_server_drops_or_refuses_is_not_lost() {
    let mut r = Rig::new(ANY);
    r.imap.world().drops = vec!["dropped".into()];
    r.imap.world().refuse = vec!["(Refused)".into()];
    for name in ["Dropped", "Refused", "Good"] {
        r.categorize("One", name, true);
    }
    r.sync();
    assert_eq!(r.there("INBOX", 1), "\\Seen good");
    assert_eq!((r.told.len(), unpushed(&r.s, r.account)), (1, 0));
    r.sync();
    assert_eq!(r.categories("One"), ["Dropped", "Refused", "Good"]);
}

/// Until the owner says yes, no category's name leaves this computer: not of those given before
/// there was a question, and not of those given since.
#[test]
fn no_category_goes_up_before_the_owner_says_yes() {
    let imap = Rig::server(Some(ANY));
    let mut s = Session::at(Mailbox::with_local_account("", ""), 1_800_000_000, 0);
    let account = Rig::unasked(&mut s, &imap, "ada@example.org");
    let mut r = Rig { imap, s, account, told: Vec::new() };
    r.sync();
    r.categorize("One", "Private", true);
    let one = r.id("One");
    r.s.mailbox.message_mut(one).unwrap().forwarded = true;
    r.sync();
    r.sync();
    assert_eq!((r.there("INBOX", 1), r.categories("One")), ("\\Seen $forwarded".to_string(), vec!["Private".to_string()]));
    assert_eq!((r.sent("rivate"), unpushed(&r.s, r.account)), (0, 0));
    // One given there shows here, and taken off here stays there.
    r.set_there("INBOX", 2, "later");
    r.sync();
    assert_eq!(r.categories("Two"), ["Sale", "later"]);
    r.categorize("Two", "later", false);
    r.sync();
    assert_eq!((r.there("INBOX", 2), r.categories("Two")), ("later".to_string(), vec!["Sale".to_string()]));
    // Nor after a no, whenever it was given.
    answer_categories(&mut r.s, account, false).unwrap();
    r.categorize("Two", "Private", true);
    r.sync();
    assert_eq!((r.sent("rivate"), unpushed(&r.s, r.account)), (0, 0));
    // After a yes, all of it: those given before too.
    answer_categories(&mut r.s, account, true).unwrap();
    assert_eq!(unpushed(&r.s, r.account), 2);
    r.sync();
    assert_eq!((r.there("INBOX", 1), r.there("INBOX", 2)), ("\\Seen $forwarded private".to_string(), "private".to_string()));
    // A no later sends no more, and takes nothing off there.
    answer_categories(&mut r.s, account, false).unwrap();
    r.categorize("One", "Private", false);
    r.sync();
    assert_eq!((r.there("INBOX", 1), r.categories("One").len()), ("\\Seen $forwarded private".to_string(), 0));
}

/// The answer is no change of the mailbox's: an undo (an agent's too) neither brings a yes back nor
/// takes a no away; and it is about the server and the name it was asked about.
#[test]
fn the_answer_outlives_an_undo_and_not_another_server() {
    let mut r = Rig::new(ANY);
    let answer = |r: &Rig| r.s.mailbox.account(r.account).unwrap().categories_on_server();
    r.categorize("One", "Work", true);
    r.run("account.edit", json!({"id": r.account, "displayName": "Ada"}));
    answer_categories(&mut r.s, r.account, false).unwrap();
    r.run("edit.undo", json!({}));
    assert_eq!(answer(&r), Some(false));
    r.run("edit.undo", json!({}));
    assert_eq!(answer(&r), Some(false));
    answer_categories(&mut r.s, r.account, true).unwrap();
    r.run("edit.redo", json!({}));
    assert_eq!(answer(&r), Some(true));
    // No command gives it: not a field of the account's, nor one of the window's here.
    answer_categories(&mut r.s, r.account, false).unwrap();
    r.run("account.edit", json!({"id": r.account, "categoriesOnServer": true, "keepCategories": {"keep": true}}));
    assert!(r.s.run("ui.categoriesOnServer", &json!({"account": r.account, "value": true})).is_err());
    assert_eq!(answer(&r), Some(false));
    answer_categories(&mut r.s, r.account, true).unwrap();
    r.run("account.edit", json!({"id": r.account, "username": "someone.else"}));
    assert_eq!(answer(&r), None);
}
