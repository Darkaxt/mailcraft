// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #2594: where an Exchange server account's calendars and address books were read up to goes
//! with its next request, a calendar or a folder the server found unchanged changes nothing
//! here, and where a calendar is at is kept from a run that went through, for this opening of the
//! mailbox alone.

use mailcraft_model::Rights;
use mailcraft_model::contact_sync::{EWS_CONTACT_READER, RemoteContactFolder};
use mailcraft_model::remote::{CalendarsDownload, ContactsDownload, EventsDownload, RemoteCalendar, RemoteContact, RemoteEvent, RemoteEventKind};
use mailcraft_model::sync::{EwsCalendarState, EwsFolderState};
use serde_json::json;

use super::*;

const ME: &str = "ada@example.org";
const URL: &str = "https://exchange.example.org/EWS/Exchange.asmx";

/// When everything here is read, unless a test moves the clock.
const NOW: i64 = 1_000_000;

fn session() -> (Session, Id) {
    let mut s = Session::empty();
    s.clock.now = Some(NOW);
    let added = s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": URL}})).unwrap();
    (s, added["id"].as_u64().unwrap())
}

fn state(state: &str, from: i64, to: i64) -> EwsCalendarState {
    EwsCalendarState { calendar: String::new(), state: state.into(), from, to }
}

/// A run's result: the main calendar with one event (or found unchanged), and the main address
/// book with one contact (or found unchanged, asked from `at`), each read up to `at`.
fn result(account: Id, unchanged: bool, at: &str, from: i64, to: i64) -> EwsDirectoryResult {
    let calendars = CalendarsDownload {
        account,
        email: ME.into(),
        complete: true,
        calendars: vec![RemoteCalendar { id: "AAMkCalendar".into(), main: true, rights: Rights::Edit, ..Default::default() }],
        ..Default::default()
    };
    let event = RemoteEvent {
        id: "event-1".into(),
        title: "Budget review".into(),
        start: from + 100,
        end: from + 700,
        kind: RemoteEventKind::Single,
        ..Default::default()
    };
    let events = EventsDownload {
        account,
        email: ME.into(),
        from,
        to,
        complete: true,
        unchanged,
        events: if unchanged { Vec::new() } else { vec![event] },
        ..Default::default()
    };
    let book = RemoteContactFolder { name: "Contacts".into(), writable: true, ..Default::default() };
    let contact = RemoteContact { id: "contact-1".into(), display_name: "Kit Lee".into(), ..Default::default() };
    let contacts = ContactsDownload {
        account,
        email: ME.into(),
        complete: !unchanged,
        contacts: if unchanged { Vec::new() } else { vec![contact] },
        folder: Some(book),
        delta: at.into(),
        read_at: NOW,
        ..Default::default()
    };
    EwsDirectoryResult {
        account,
        email: ME.into(),
        calendars: Some(calendars),
        events: vec![events],
        contacts: vec![contacts],
        calendar_states: vec![state(at, from, to)],
        // (Asked from where it is read up to now, unless a test says otherwise.)
        calendars_unchanged_since: if unchanged { vec![state(at, from, to)] } else { Vec::new() },
        contacts_unchanged_since: if unchanged { vec![EwsFolderState { folder: String::new(), state: at.into() }] } else { Vec::new() },
        ..Default::default()
    }
}

#[test]
fn what_was_found_unchanged_changes_nothing_and_where_it_is_at_goes_with_the_next_request() {
    let (mut s, account) = session();
    let first = ews_directory_request(&s, account, Some(1_000), Some(9_000), Part::Whole, false).unwrap();
    assert!(first.calendar_states.is_empty() && first.contact_states.is_empty(), "nothing read yet");
    let applied = apply_ews_directory(&mut s, &result(account, false, "S1", 1_000, 9_000)).unwrap();
    assert_eq!(applied["calendarsTaken"], true);
    let (events, contacts) = (s.mailbox.events.len(), s.mailbox.contacts.len());
    assert_eq!((events, contacts), (1, 1));
    let next = ews_directory_request(&s, account, Some(1_600), Some(9_600), Part::Whole, false).unwrap();
    assert_eq!(next.calendar_states, vec![state("S1", 1_000, 9_000)]);
    assert_eq!(next.contact_states.iter().map(|c| (c.folder.as_str(), c.state.as_str())).collect::<Vec<_>>(), [("", "S1")]);
    // Found unchanged: the event and the contact stay, as they are. (Asked from where it is kept.)
    let before = (s.mailbox.events.clone(), s.mailbox.contacts.clone());
    let mut answer = result(account, true, "S1", 1_600, 9_600);
    answer.calendars_unchanged_since = vec![state("S1", 1_000, 9_000)];
    let applied = apply_ews_directory(&mut s, &answer).unwrap();
    assert_eq!(applied["calendarsTaken"], true, "the stretch counts as read");
    assert_eq!((s.mailbox.events.clone(), s.mailbox.contacts.clone()), before);
}

/// The calendar `id` (not the main one) with one event, `title`, read whole up to `at`; or found
/// unchanged.
fn other_calendar(account: Id, id: &str, title: &str, unchanged: bool, at: &str) -> EwsDirectoryResult {
    let mut r = result(account, unchanged, at, 1_000, 9_000);
    if let Some(list) = r.calendars.as_mut() {
        list.calendars.push(RemoteCalendar { id: id.into(), name: "Team".into(), rights: Rights::Edit, ..Default::default() });
    }
    let event =
        RemoteEvent { id: format!("{id}-1"), title: title.into(), start: 1_100, end: 1_700, kind: RemoteEventKind::Single, ..Default::default() };
    let events = EventsDownload {
        account,
        email: ME.into(),
        calendar: id.into(),
        from: 1_000,
        to: 9_000,
        complete: true,
        unchanged,
        events: if unchanged { Vec::new() } else { vec![event] },
        ..Default::default()
    };
    r.events.push(events);
    r.calendar_states.push(EwsCalendarState { calendar: id.into(), ..state(at, 1_000, 9_000) });
    if unchanged {
        r.calendars_unchanged_since.push(EwsCalendarState { calendar: id.into(), ..state(at, 1_000, 9_000) });
    }
    r
}

/// An undo or a redo puts back a mailbox as it was: where its calendars were read up to stands for
/// nothing in it (it may lack a calendar, and with it the calendar's events). A run asked for
/// before it and answered after: what it found unchanged in the calendars stood on what was read
/// into the mailbox it replaced, and is not taken in; the next run reads them whole. The contacts
/// folders, and the contacts their servers have, stay as they are now through an undo, so what the
/// run found of those still stands (#3027 review).
#[test]
fn what_was_found_unchanged_before_an_undo_or_a_redo_is_not_taken_in_after_it() {
    let (mut s, account) = session();
    apply_ews_directory(&mut s, &result(account, false, "S1", 1_000, 9_000)).unwrap();
    // Something the owner does: the step back is to a mailbox without the Team calendar.
    s.run("folder.new", &json!({"name": "Projects"})).unwrap();
    let mut read = other_calendar(account, "AAMkTeam", "Sprint review", false, "S2");
    read.contacts[0].contacts.push(RemoteContact { id: "contact-2".into(), display_name: "Ivo Hart".into(), ..Default::default() });
    apply_ews_directory(&mut s, &read).unwrap();
    assert!(s.mailbox.events.values().any(|e| e.title == "Sprint review"));
    let asked = ews_directory_request(&s, account, Some(1_000), Some(9_000), Part::Whole, false).unwrap();
    assert!(asked.calendar_states.iter().any(|c| c.calendar == "AAMkTeam"));
    assert_eq!(asked.contact_states.iter().map(|c| c.state.as_str()).collect::<Vec<_>>(), ["S2"]);

    s.run("edit.undo", &json!({})).unwrap();
    assert!(!s.mailbox.events.values().any(|e| e.title == "Sprint review"), "the Team calendar went with the undo");
    let folder = |s: &Session| s.mailbox.contact_folders.iter().find(|f| f.account == account).map(|f| f.delta.clone());
    assert_eq!(folder(&s).as_deref(), Some("S2"), "the address book stays as it is now");
    assert_eq!(s.mailbox.contacts.len(), 2, "and so do its contacts");
    // The run's answer: nothing changed since.
    let applied = apply_ews_directory(&mut s, &other_calendar(account, "AAMkTeam", "Sprint review", true, "S2")).unwrap();
    assert_eq!(applied["calendarsTaken"], false, "the days don't count as read");
    assert_eq!((folder(&s).as_deref(), s.mailbox.contacts.len()), (Some("S2"), 2), "the address book's answer stands");
    let next = ews_directory_request(&s, account, Some(1_000), Some(9_000), Part::Whole, false).unwrap();
    assert!(next.calendar_states.is_empty(), "the calendars are read whole");
    // Read whole by that run: the Team calendar's event is back.
    apply_ews_directory(&mut s, &other_calendar(account, "AAMkTeam", "Sprint review", false, "S3")).unwrap();
    assert!(s.mailbox.events.values().any(|e| e.title == "Sprint review"));

    // A redo the same.
    let asked = ews_directory_request(&s, account, Some(1_000), Some(9_000), Part::Whole, false).unwrap();
    assert!(!asked.calendar_states.is_empty());
    s.run("edit.redo", &json!({})).unwrap();
    let applied = apply_ews_directory(&mut s, &other_calendar(account, "AAMkTeam", "Sprint review", true, "S3")).unwrap();
    assert_eq!(applied["calendarsTaken"], false);
    assert!(ews_directory_request(&s, account, Some(1_000), Some(9_000), Part::Whole, false).unwrap().calendar_states.is_empty());
}

/// The event of [`result`] as another device changed it: a newer version, under another title.
const MOVED: &str = "Budget review, moved";

/// What a server whose folders are at `at` answers `asked` with, `contacts` in the address book:
/// what was asked from there hasn't changed; the rest is read whole, the event as another device
/// changed it.
fn answer(asked: &EwsDirectoryRequest, at: &str, contacts: Vec<RemoteContact>) -> EwsDirectoryResult {
    let (from, to) = (asked.from, asked.to);
    let kept = asked.calendar_states.iter().find(|c| c.calendar.is_empty() && c.state == at);
    let mut r = result(asked.account, kept.is_some(), at, from, to);
    r.calendars_unchanged_since = kept.cloned().into_iter().collect();
    for event in r.events.iter_mut().flat_map(|d| d.events.iter_mut()) {
        (event.title, event.change_key) = (MOVED.into(), "CK2".into());
    }
    let same = asked.contact_states.iter().find(|c| c.state == at);
    r.contacts[0].complete = same.is_none();
    r.contacts[0].contacts = if same.is_some() { Vec::new() } else { contacts };
    r.contacts_unchanged_since = same.cloned().into_iter().collect();
    r
}

/// The next whole request, for the same days each time.
fn asks(s: &Session, account: Id) -> EwsDirectoryRequest {
    ews_directory_request(s, account, Some(1_000), Some(9_000), Part::Whole, false).unwrap()
}

/// `r`, saying the changes `asked` took up came to `outcome`.
fn told(mut r: EwsDirectoryResult, asked: &EwsDirectoryRequest, outcome: mailcraft_model::remote::EventResult) -> EwsDirectoryResult {
    use mailcraft_model::remote::{EventOutcome, EventsUploaded};
    let ops = asked.changes.as_ref().expect("the edit goes up").ops.clone();
    assert_eq!(ops.len(), 1);
    let outcomes = ops.into_iter().map(|op| EventOutcome { op, result: outcome, ..Default::default() }).collect();
    r.uploaded = Some(EventsUploaded { account: r.account, email: ME.into(), outcomes, ..Default::default() });
    r
}

/// A mailbox read up to `S1`, and the event's id.
fn read_once() -> (Session, Id, Id) {
    let (mut s, account) = session();
    s.clock.now = Some(1_000_000);
    let mut first = result(account, false, "S1", 1_000, 9_000);
    first.events[0].events[0].change_key = "CK1".into();
    first.contacts[0].contacts[0].change_key = "CK1".into();
    apply_ews_directory(&mut s, &first).unwrap();
    let event = s.mailbox.events.keys().copied().next().unwrap();
    (s, account, event)
}

fn title(s: &Session, event: Id) -> String {
    s.mailbox.event(event).unwrap().title.clone()
}

/// An appointment changed here and on another device: while the change here waits, a read passes
/// over the newer version. Where the calendar is read up to stays where it was, so that once the
/// server refuses the change, the newer version arrives (#3027 review).
#[test]
fn a_newer_version_passed_over_while_an_edit_waits_arrives_once_the_edit_is_refused() {
    use mailcraft_model::remote::EventResult;
    let (mut s, account, event) = read_once();
    s.run("calendar.edit", &json!({"id": event, "title": "Budget and forecast"})).unwrap();
    // The upload gets a passing error, and the calendar is read all the same.
    let asked = asks(&s, account);
    apply_ews_directory(&mut s, &told(answer(&asked, "S2", Vec::new()), &asked, EventResult::Failed)).unwrap();
    assert_eq!(title(&s, event), "Budget and forecast", "the change here waits");
    // Later it goes up again, and is refused.
    s.clock.now = Some(1_100_000);
    let asked = asks(&s, account);
    apply_ews_directory(&mut s, &told(answer(&asked, "S2", Vec::new()), &asked, EventResult::Refused)).unwrap();
    assert!(s.mailbox.event_changes.is_empty());
    assert_eq!(title(&s, event), MOVED);
    // Nothing waits: found unchanged from then on.
    assert_eq!(asks(&s, account).calendar_states, vec![state("S2", 1_000, 9_000)]);
}

/// The one contacts folder of `account`.
fn book(s: &mut Session, account: Id) -> &mut mailcraft_model::contact_sync::ContactFolder {
    s.mailbox.contact_folders.iter_mut().find(|f| f.account == account).unwrap()
}

fn states(states: &[EwsFolderState]) -> Vec<&str> {
    states.iter().map(|kept| kept.state.as_str()).collect()
}

/// A later run that changed a contact of a book and stopped before it read that book: an older read
/// of it doesn't take the change back. One that only listed the book, and one of an older request
/// whose changes come late, leave the order as it was.
#[test]
fn an_older_read_does_not_undo_what_a_later_run_sent_to_the_book() {
    use mailcraft_model::contact_sync::{ContactOutcome, ContactsUploaded};
    for (result, stays) in [(ContactResult::Done, true), (ContactResult::Failed, false)] {
        let (mut s, account, _) = read_once();
        let kit = contact(&s, "contact-1").unwrap();
        let older = asks(&s, account);
        s.run("people.edit", &json!({"id": kit, "company": "Moss & Co"})).unwrap();
        let newer = asks(&s, account);
        let ops = newer.contact_changes.as_ref().expect("the change goes up").ops.clone();
        let outcomes = ops.into_iter().map(|op| ContactOutcome { op, result, change_key: "CK2".into(), ..Default::default() }).collect();
        let nothing = |asked| EwsDirectoryResult { contacts: Vec::new(), ..of(asked, answer(asked, "S2", Vec::new())) };
        let mut sent = nothing(&newer);
        sent.contacts_uploaded = Some(ContactsUploaded { account, email: ME.into(), outcomes, ..Default::default() });
        apply_ews_directory(&mut s, &sent).unwrap();
        if stays {
            // (The same said of the older one: the later turn stands.)
            sent.turn = older.turn;
            apply_ews_directory(&mut s, &sent).unwrap();
            // (And the book is left to be read whole again: said away its word of when, while
            // the reader that read it stands - saying that away would make a later whole read
            // take a server-deleted number for one never sent, #3444.)
            let book = s.mailbox.contact_folders.iter().find(|f| f.account == account).unwrap();
            assert_eq!((book.read_as, book.read_at), (EWS_CONTACT_READER, 0), "{result:?}");
        }
        let applied = apply_ews_directory(&mut s, &of(&older, answer(&older, "S2", vec![named("contact-1", "Kit Lee")]))).unwrap();
        assert_eq!(applied["refused"].as_u64(), Some(u64::from(stays)), "{result:?}");
        assert_eq!(s.mailbox.contact(kit).unwrap().company, "Moss & Co", "{result:?}");
    }
    // Listed and left unread.
    let (mut s, account, _) = read_once();
    let (older, newer) = (asks(&s, account), asks(&s, account));
    let mut unread = of(&newer, answer(&newer, "S3", Vec::new()));
    unread.contacts[0].complete = false;
    unread.contacts[0].delta.clear();
    apply_ews_directory(&mut s, &unread).unwrap();
    let applied = apply_ews_directory(&mut s, &of(&older, answer(&older, "S2", vec![named("contact-1", "Kit Moss")]))).unwrap();
    assert_eq!(applied["refused"].as_u64(), Some(0));
    assert!(contact(&s, "contact-1").and_then(|id| s.mailbox.contact(id)).is_some_and(|c| c.name() == "Kit Moss"));
}

/// Two whole reads of the own book asked for before either was taken in: the first answer brings
/// a card the mailbox didn't have, the second's listing doesn't know it. Taken in after the
/// first, the second knows nothing of the card — it may not sweep it away, nor settle the
/// deletion the owner queued for it, and what it did see still comes in (CodeRabbit on #3093).
#[test]
fn a_read_asked_before_another_answer_came_in_sweeps_no_card_that_answer_brought() {
    for deleted in [false, true] {
        let (mut s, account, _) = read_once();
        let (first, later) = (asks(&s, account), asks(&s, account));
        // The first answer brings a card the mailbox doesn't have yet.
        let both = vec![named("contact-1", "Kit Lee-Moss"), named("contact-9", "Di Fox-Lund")];
        apply_ews_directory(&mut s, &of(&first, answer(&first, "S2", both))).unwrap();
        let fox = contact(&s, "contact-9").expect("the card came in with the first answer");
        if deleted {
            // The owner deletes it while the second answer is on its way: the deletion waits to
            // go up.
            s.run("people.delete", &json!({"id": fox})).unwrap();
        }
        let kept = (s.mailbox.contacts.clone(), s.mailbox.contact_changes.clone());
        // The second was asked for before the first answer came in, and its listing doesn't know
        // the card: taken whole, it would sweep the card away, or settle the queued deletion
        // while the server still has the card.
        let sweeping = of(&later, answer(&later, "S3", vec![named("contact-1", "Kit Lee-Moss")]));
        let applied = apply_ews_directory(&mut s, &sweeping).unwrap();
        assert_eq!(applied["refused"].as_u64(), Some(0), "taken in for what it does know, deleted: {deleted}");
        assert_eq!(
            (s.mailbox.contacts.clone(), s.mailbox.contact_changes.clone()),
            kept,
            "the card the first answer brought stands, deleted: {deleted}"
        );
        // (The withheld read's position is no standing ground for the next run: it predates the
        // card the earlier answer brought, and an "unchanged since" from it would leave that
        // card's older look standing until the day's end.)
        let asked = asks(&s, account);
        assert!(
            asked.contact_states.iter().all(|st| !st.folder.is_empty()),
            "the main book stands in no state the next run could be told unchanged: {:?}",
            asked.contact_states
        );
        // A read asked for now knows the card: whole again, it says what became of it.
        apply_ews_directory(&mut s, &of(&asked, answer(&asked, "S4", vec![named("contact-1", "Kit Lee-Moss")]))).unwrap();
        assert!(contact(&s, "contact-9").is_none(), "a read of the mailbox that holds it sweeps it, deleted: {deleted}");
        assert!(s.mailbox.contact_changes.is_empty(), "and the queued deletion settles, deleted: {deleted}");
    }
}

fn named(id: &str, name: &str) -> RemoteContact {
    RemoteContact { id: id.into(), display_name: name.into(), ..Default::default() }
}

/// `result` as the answer to `asked`.
fn of(asked: &mailcraft_model::sync::EwsDirectoryRequest, mut result: EwsDirectoryResult) -> EwsDirectoryResult {
    result.turn = asked.turn;
    result.contacts.iter_mut().for_each(|c| c.read_at = asked.read_at);
    result
}

/// The list of the account's address books: the main one and `others`.
fn list(others: &[&str]) -> Vec<mailcraft_model::sync::JmapContactPlace> {
    let books = std::iter::once("").chain(others.iter().copied()).map(str::to_owned).collect();
    vec![mailcraft_model::sync::JmapContactPlace { owner: FolderOwner::Own, state: String::new(), books }]
}

fn contact(s: &Session, remote: &str) -> Option<Id> {
    s.mailbox.contacts.values().find(|c| c.origin.id == remote).map(|c| c.id)
}
