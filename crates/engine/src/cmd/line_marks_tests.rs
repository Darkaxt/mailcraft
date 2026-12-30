// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Items an earlier version read with a `\r` at the end of their lines are put right when the
//! mailbox is opened, and nothing goes to a server for it (#3439).

use mailcraft_model::{DavAsk, DavCalendar, DavChange, DavDownload, DavListing, DavRead, DavReadState, Id};
use serde_json::{Value, json};

use crate::Session;
use crate::cmd::file::after_opening;

const BOOK: &str = "https://dav.example.org/card/ada/people/";
const WORK: &str = "https://dav.example.org/cal/ada/work/";
const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:bea\r\nFN:Bea Lund\r\nTITLE:Head\\r\\nof stores\r\nADR;TYPE=WORK:;;1 Mill Lane\\r\\nYard;Riverton;;;\r\nTEL;TYPE=WORK:+1 555 010 0143\r\nNOTE:Rings twice\\r\\nKeys in C:\\reports\\r\\nAsk for Ada\\r\\n\r\nEND:VCARD\r\n";
const PLAN: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:p\r\nDTSTART:20261102T100000Z\r\nDTEND:20261102T110000Z\r\nSUMMARY:Plan\r\nLOCATION:Room 2\\r\\nMill Lane\r\nDESCRIPTION:Bring slides\\r\\nand tea\\r\\n\r\nCATEGORIES:Work\\r\\n\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

struct Desk {
    s: Session,
    id: Id,
    dir: std::path::PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A mailbox in a file with one contact and one event of a server, as an earlier version read them.
fn desk(name: &str) -> Desk {
    let dir = std::env::temp_dir().join(format!("mailcraft-line-marks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::empty();
    s.switch_dav(Some("1"));
    s.clock.offset = Some(0);
    s.path = Some(dir.join("box.mailcraft"));
    let account = json!({"email": "ada@example.org", "incoming": {"host": "imap.example.org"}, "outgoing": {"host": "smtp.example.org"}});
    let id = s.run("account.add", &account).unwrap()["id"].as_u64().unwrap();
    let homes = json!({"id": id, "contactHomes": ["https://dav.example.org/card/ada/"], "calendarHomes": ["https://dav.example.org/cal/ada/"]});
    s.run("account.davSet", &homes).unwrap();
    crate::cmd::dav_account::answer_sending(&mut s, id, Some(true), Some(true)).unwrap();
    let mut d = Desk { s, id, dir };
    d.read(true, "\"1\"", CARD);
    d.read(false, "\"1\"", PLAN);
    let (c, e) = (d.contact(), d.event());
    let c = d.s.mailbox.contact_mut(c).unwrap();
    assert_eq!(c.notes, "Rings twice\nKeys in C:\\reports\nAsk for Ada");
    c.notes = "Rings twice\\r\nKeys in C:\\reports\\r\nAsk for Ada\\r".into();
    c.title = "Head\\r of stores".into();
    c.addresses[0].street = "1 Mill Lane\\r\nYard".into();
    let e = d.s.mailbox.event_mut(e).unwrap();
    assert_eq!(e.description, "Bring slides\nand tea\n");
    e.description = "Bring slides\\r\nand tea\\r\n".into();
    e.location = "Room 2\\r Mill Lane".into();
    e.categories = vec!["Work\\r".into()];
    d
}

impl Desk {
    fn read(&mut self, contacts: bool, etag: &str, raw: &str) -> Value {
        let (href, name) = if contacts { (BOOK, "bea.vcf") } else { (WORK, "p.ics") };
        let change = DavChange { href: format!("{href}{name}"), etag: etag.into(), raw: Some(raw.into()), gone: false };
        let read = DavRead {
            href: href.into(),
            state: DavReadState::Read,
            complete: true,
            sync_token: format!("t{etag}").replace('"', ""),
            members: Some(vec![change.href.clone()]),
            changes: vec![change],
            ..Default::default()
        };
        let listed = DavCalendar { href: href.into(), name: "One".into(), ..Default::default() };
        let listing = Some(DavListing { calendars: vec![listed], complete: true, capped: false });
        self.take_in(DavDownload { contacts, listing, collections: vec![read], ..Default::default() })
    }

    fn take_in(&mut self, download: DavDownload) -> Value {
        let a = self.s.mailbox.account(self.id).unwrap();
        let server = a.dav.as_ref().unwrap().identity(&a.email);
        let generation = self.s.dav_generation.get(&self.id).copied().unwrap_or(0);
        let download = DavDownload { account: self.id, email: "ada@example.org".into(), server, generation, ..download };
        self.s.run("sync.applyDav", &json!({"result": download})).unwrap()
    }

    fn contact(&self) -> Id {
        self.s.mailbox.contacts.values().find(|c| c.last == "Lund" || c.display_name.starts_with("Bea")).unwrap().id
    }

    fn event(&self) -> Id {
        self.s.mailbox.events.values().find(|e| e.origin.id.starts_with(WORK)).unwrap().id
    }

    fn ask(&mut self, contacts: bool) -> DavAsk {
        self.s.clock.now = Some(self.s.now() + 3_600);
        let answer = self.s.run("sync.davRequest", &json!({"contacts": contacts, "account": self.id})).unwrap();
        serde_json::from_value(answer["ask"].clone()).unwrap()
    }

    /// The mailbox is opened again, as it was saved.
    fn open(&mut self) {
        let (mailbox, path) = (self.s.mailbox.clone(), self.s.path.clone());
        self.s.replace_mailbox(mailbox, path);
        after_opening(&mut self.s);
    }
}

#[test]
fn what_is_here_is_put_right_at_opening_and_nothing_is_sent_for_it() {
    let mut d = desk("open");
    let before = d.s.mailbox.account(d.id).unwrap().dav.clone();
    d.open();
    assert!(d.s.dirty, "saved, so that it is done once");
    let c = d.s.mailbox.contact(d.contact()).unwrap().clone();
    assert_eq!((c.notes.as_str(), c.title.as_str()), ("Rings twice\nKeys in C:\\reports\nAsk for Ada", "Head of stores"));
    assert_eq!((c.addresses[0].street.as_str(), c.origin.change_key.as_str()), ("1 Mill Lane\nYard", "\"1\""));
    let e = d.s.mailbox.event(d.event()).unwrap().clone();
    assert_eq!((e.description.as_str(), e.location.as_str()), ("Bring slides\nand tea\n", "Room 2 Mill Lane"));
    assert_eq!((e.categories.clone(), e.origin.change_key.as_str()), (vec!["Work".to_string()], "\"1\""));
    assert!(d.s.mailbox.contact_changes.is_empty() && d.s.mailbox.event_changes.is_empty());
    assert_eq!(d.s.mailbox.account(d.id).unwrap().dav, before, "nor is anything read again");
    assert!(d.ask(true).writes.is_empty() && d.ask(false).updates.is_empty());
    // It is what a read of the same gives, and a second opening finds nothing to do.
    let again = [d.read(true, "\"1\"", CARD), d.read(false, "\"1\"", PLAN)];
    assert!(again.iter().all(|a| a["updated"] == 0), "{again:?}");
    d.s.dirty = false;
    d.open();
    assert!(!d.s.dirty);
}

#[test]
fn a_change_not_sent_yet_stays_the_change_it_was() {
    let mut d = desk("waits");
    let (c, e) = (d.contact(), d.event());
    // As an earlier version would have noted them: the server's copy has the marks too.
    d.s.run("people.edit", &json!({"id": c, "company": "Lund & Co"})).unwrap();
    d.s.run("calendar.edit", &json!({"id": e, "title": "Plan B"})).unwrap();
    d.open();
    let note = &d.s.mailbox.contact_changes[0];
    let base = note.base.as_deref().unwrap();
    let here = d.s.mailbox.contact(c).unwrap();
    assert_eq!((here.company.as_str(), &here.notes, base.title.as_str()), ("Lund & Co", &base.notes, "Head of stores"));
    assert_eq!(mailcraft_model::contact_sync::ContactField::changed(base, here), note.fields);
    let sent = d.ask(true).writes[0].raw.clone();
    assert!(sent.contains("ORG:Lund & Co") && CARD.lines().all(|l| sent.contains(l)), "{sent}");
    let base = d.s.mailbox.event_changes[0].base.clone().unwrap();
    let here = d.s.mailbox.event(e).unwrap();
    assert_eq!((here.title.as_str(), &here.description, base.location.as_str()), ("Plan B", &base.description, "Room 2 Mill Lane"));
    let sent = d.ask(false).updates[0].body.clone();
    assert!(sent.contains("SUMMARY:Plan B") && sent.contains("DESCRIPTION:Bring slides\\r\\nand tea\\r\\n\r\n"), "{sent}");
}
