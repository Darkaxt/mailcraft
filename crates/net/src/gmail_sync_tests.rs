// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Gmail's inbox categories read with Gmail's own search (#911), against the fake server.

use mailcraft_model::GmailCategory;
use mailcraft_model::sync::{GmailMove, GmailSorted};

use super::*;
use crate::fake::GMAIL_IDS;

/// A server that behaves as Gmail does, its Inbox's message 2 in Social and 5 in Promotions.
fn gmail_world() -> ImapWorld {
    let categories = [("INBOX", 2, "social"), ("INBOX", 5, "promotions"), ("Projects", 1, "forums")];
    ImapWorld { gmail: true, gmail_categories: categories.iter().map(|(at, uid, c)| (at.to_string(), *uid, c.to_string())).collect(), ..imap_world() }
}

fn gmail() -> Host {
    Host { files_sent: true, gmail: true, ..Default::default() }
}

fn searches(imap: &FakeImap) -> Vec<String> {
    imap.world()
        .log
        .iter()
        .filter(|line| line.contains("X-GM-RAW"))
        .map(|line| line.split_once(' ').map_or("", |(_, rest)| rest).to_string())
        .collect()
}

fn sorted(uid: u32, category: GmailCategory) -> GmailSorted {
    GmailSorted { uid, category, id: GMAIL_IDS + u64::from(uid) }
}

#[test]
fn gmail_labels_are_nested_under_missing_parents() {
    let mut world = gmail_world();
    world.mailboxes.extend([
        mailbox("Home/Finances", "\\HasChildren", 71, Vec::new()),
        mailbox("Home/Finances/Bank", "\\HasNoChildren", 72, Vec::new()),
        mailbox("Home/Shops/Cars", "\\HasNoChildren", 73, Vec::new()),
        mailbox("Home/Shops/Bikes", "\\HasNoChildren", 74, Vec::new()),
        mailbox("OUTBOX/Travel", "\\HasNoChildren", 75, Vec::new()),
        mailbox("[Gmail]/Sent Mail", "\\Sent", 76, Vec::new()),
    ]);
    let imap = Fake::imap(world);
    let listed = || {
        let result = whole(&request(account(Some(&imap), None), local_folders()), Limits::in_pieces(), gmail());
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        result.listed
    };
    let first = listed();
    assert_eq!(first.iter().filter(|f| f.remote == "Home/Shops").count(), 1);
    for (remote, parent, name, holder) in [
        ("Home", "", "Home", true),
        ("Home/Finances", "Home", "Finances", false),
        ("Home/Finances/Bank", "Home/Finances", "Bank", false),
        ("Home/Shops", "Home", "Shops", true),
        ("Home/Shops/Cars", "Home/Shops", "Cars", false),
        ("Home/Shops/Bikes", "Home/Shops", "Bikes", false),
        ("OUTBOX", "", "OUTBOX", true),
        ("OUTBOX/Travel", "OUTBOX", "Travel", false),
    ] {
        let row = first.iter().find(|f| f.remote == remote).map(|f| (f.parent.as_str(), f.name.as_str(), f.holds_only));
        assert_eq!(row, Some((parent, name, holder)), "{remote}");
    }
    assert!(!first.iter().any(|f| f.remote == "[Gmail]"), "the system folder needs no grouping label");

    imap.world().mailboxes.push(mailbox("Home/Shops", "\\HasChildren", 77, Vec::new()));
    let again = listed();
    assert_eq!(again.iter().filter(|f| f.remote == "Home/Shops").count(), 1);
    let shops = again.iter().find(|f| f.remote == "Home/Shops").unwrap();
    assert_eq!((shops.parent.as_str(), shops.name.as_str(), shops.holds_only), ("Home", "Shops", false));
}

#[test]
fn an_inbox_on_gmail_comes_with_its_categories() {
    let imap = Fake::imap(gmail_world());
    let result = whole(&request(account(Some(&imap), None), local_folders()), Limits::in_pieces(), gmail());
    assert_eq!(result.errors, Vec::<String>::new());
    let inbox = delta(&result, "INBOX");
    // Each new message with its own, and Gmail's id of it; Primary is what no search found.
    let got: Vec<(u32, Option<GmailCategory>, u64)> = inbox.new.iter().map(|m| (m.uid, m.gmail_category, m.gmail_id)).collect();
    assert_eq!(
        got,
        [
            (1, Some(GmailCategory::Primary), GMAIL_IDS + 1),
            (2, Some(GmailCategory::Social), GMAIL_IDS + 2),
            (5, Some(GmailCategory::Promotions), GMAIL_IDS + 5)
        ]
    );
    // And every message of the Inbox's in the combined result.
    assert_eq!(inbox.gmail, [sorted(1, GmailCategory::Primary), sorted(2, GmailCategory::Social), sorted(5, GmailCategory::Promotions)]);
    // Four searches of the Inbox, over the messages it lists (6 is marked as deleted, and not
    // asked about); no other folder is asked.
    assert_eq!(
        searches(&imap),
        [
            "UID SEARCH UID 1:6 UNDELETED X-GM-RAW \"category:social\"",
            "UID SEARCH UID 1:6 UNDELETED X-GM-RAW \"category:promotions\"",
            "UID SEARCH UID 1:6 UNDELETED X-GM-RAW \"category:updates\"",
            "UID SEARCH UID 1:6 UNDELETED X-GM-RAW \"category:forums\""
        ]
    );
    let projects = delta(&result, "Projects");
    assert!(projects.gmail.is_empty() && projects.new.iter().all(|m| m.gmail_category.is_none() && m.gmail_id == 0));
    // The Inbox's listing asks for Gmail's ids and labels with the flags, every other folder's for
    // its labels alone (#1153), each in the one command.
    let log = imap.world().log.clone();
    let listings: Vec<&String> = log.iter().filter(|line| line.contains("UID FETCH 1:*")).collect();
    assert_eq!(listings.iter().filter(|line| line.contains("(UID FLAGS X-GM-MSGID X-GM-LABELS)")).count(), 1, "{listings:?}");
    assert!(listings.len() > 1 && listings.iter().all(|line| line.contains("X-GM-LABELS)")), "{listings:?}");

    // Gmail sorts a message again: the next run says so, for the messages already here.
    let folders = applied(&local_folders(), &result);
    imap.world().gmail_categories.retain(|(_, uid, _)| *uid != 2);
    imap.world().gmail_categories.push(("INBOX".into(), 2, "updates".into()));
    let again = whole(&request(account(Some(&imap), None), folders), Limits::in_pieces(), gmail());
    let inbox = delta(&again, "INBOX");
    assert!(inbox.new.is_empty());
    assert_eq!(inbox.gmail, [sorted(1, GmailCategory::Primary), sorted(2, GmailCategory::Updates), sorted(5, GmailCategory::Promotions)]);
}

#[test]
fn new_inbox_mail_is_handed_over_before_older_categories_are_refreshed() {
    check_new_mail_before_history(false);
    check_new_mail_before_history(true);
}

fn check_new_mail_before_history(retry_old_uid: bool) {
    let imap = Fake::imap(gmail_world());
    let first = whole(&request(account(Some(&imap), None), local_folders()), Limits::in_pieces(), gmail());
    let mut folders = applied(&local_folders(), &first);
    if retry_old_uid {
        let state = folders.iter_mut().find(|f| f.remote == "INBOX").unwrap();
        state.known_uids.retain(|uid| *uid != 1);
        state.failing.insert(1, 1);
    }
    {
        let mut world = imap.world();
        inbox(&mut world).messages.push(message(7, "", "New message"));
        world.gmail_categories.retain(|(_, uid, _)| *uid != 2);
        world.gmail_categories.extend([("INBOX".into(), 2, "updates".into()), ("INBOX".into(), 7, "forums".into())]);
        world.log.clear();
    }

    let mut at_delivery = None;
    let mut later_category_delta = None;
    let mut result = SyncResult::default();
    sync_as(&request(account(Some(&imap), None), folders), Limits::in_pieces(), gmail(), &AtomicBool::new(false), &mut |piece| {
        if let Some(message) = piece.folders.iter().filter(|f| f.remote == "INBOX").flat_map(|f| &f.new).find(|m| m.uid == 7) {
            at_delivery = Some((message.gmail_category, message.gmail_id, searches(&imap)));
        }
        if let Some(delta) = piece.folders.iter().find(|f| f.remote == "INBOX" && f.gmail.contains(&sorted(2, GmailCategory::Updates))) {
            assert!(at_delivery.is_some(), "historical categories arrived before the new message");
            later_category_delta = Some((delta.uid_validity, delta.uid_seen, delta.uid_from, delta.complete, delta.new.is_empty()));
        }
        result.absorb(piece);
    });

    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let (category, id, looked_for) = at_delivery.expect("new Inbox mail arrived");
    assert_eq!((category, id), (Some(GmailCategory::Forums), GMAIL_IDS + 7));
    let incoming = if retry_old_uid { "1,7" } else { "7" };
    let prefix = format!("UID SEARCH UID {incoming} UNDELETED ");
    assert!(looked_for.len() == GmailCategory::SEARCHED.len() && looked_for.iter().all(|search| search.starts_with(&prefix)), "{looked_for:?}");
    let inbox = delta(&result, "INBOX");
    let expected: &[_] = if retry_old_uid { &[1, 7] } else { &[7] };
    assert_eq!(uids(&inbox.new), expected);
    assert!(inbox.complete);
    assert_eq!(inbox.uid_seen, 7);
    assert_eq!(later_category_delta, Some((inbox.uid_validity, 0, 0, false, true)), "late categorization carries no cursor or completion update");
}

/// A Gmail account that signs in with Google, against the fake IMAP server, with moves between
/// categories to tell Gmail's API (the stand-in), whose token is the same as the IMAP server's.
fn signed_in(imap: &FakeImap, moves: Vec<GmailMove>) -> SyncRequest {
    let oauth = OAuth { provider: OAuthProvider::Google, client_id: "client-1".into(), ..Default::default() };
    let account = Account { oauth: Some(oauth), ..oauth_account(Some(imap), None) };
    SyncRequest { access_token: crate::gmail::standin::TOKEN.into(), gmail_moves: moves, ..request(account, local_folders()) }
}

fn google_world() -> ImapWorld {
    ImapWorld { user: "ada@example.org".into(), token: crate::gmail::standin::TOKEN.into(), ..gmail_world() }
}

fn moving(message: Id, uid: u32, category: GmailCategory) -> GmailMove {
    GmailMove { message, id: GMAIL_IDS + u64::from(uid), category }
}

/// The ids each batch the stand-in was sent named, in hex, in order.
fn batches(api: &crate::gmail::standin::StandIn) -> Vec<Vec<String>> {
    let ids = |body: &str| -> Option<Vec<String>> {
        serde_json::from_str::<serde_json::Value>(body).ok()?["ids"].as_array()?.iter().map(|v| v.as_str().map(str::to_string)).collect()
    };
    api.requests().iter().map(|a| ids(&a.body).unwrap_or_default()).collect()
}

fn hex(uid: u32) -> String {
    format!("{:x}", GMAIL_IDS + u64::from(uid))
}

#[test]
fn moves_between_categories_go_to_gmails_api_before_the_inbox_is_read() {
    let imap = Fake::imap(google_world());
    let api = crate::gmail::standin::StandIn::start().unwrap();
    api.state().add(GMAIL_IDS + 1, &["INBOX", "CATEGORY_SOCIAL"]);
    api.state().add(GMAIL_IDS + 2, &["INBOX", "CATEGORY_SOCIAL"]);
    api.state().add(GMAIL_IDS + 5, &["INBOX", "CATEGORY_PROMOTIONS"]);
    let _routed = api.route();
    let moves = vec![moving(32, 5, GmailCategory::Updates), moving(31, 2, GmailCategory::Primary), moving(30, 1, GmailCategory::Primary)];
    let result = whole(&signed_in(&imap, moves.clone()), Limits::in_pieces(), gmail());
    assert_eq!(result.errors, Vec::<String>::new());
    // One batch for each category moved to.
    assert_eq!(result.gmail_moved, [moves[2], moves[1], moves[0]]);
    assert!(api.requests().iter().all(|a| a.path == "/gmail/v1/users/me/messages/batchModify"));
    assert_eq!(batches(&api), [vec![hex(1), hex(2)], vec![hex(5)]]);
    assert_eq!(api.state().categories(GMAIL_IDS + 1), ["CATEGORY_PERSONAL"]);
    assert_eq!(api.state().categories(GMAIL_IDS + 2), ["CATEGORY_PERSONAL"]);
    assert_eq!(api.state().categories(GMAIL_IDS + 5), ["CATEGORY_UPDATES"]);
    // The Inbox was read after them, as ever.
    assert!(!delta(&result, "INBOX").gmail.is_empty());
}

#[test]
fn no_request_goes_to_gmails_api_without_moves_or_a_google_sign_in() {
    let imap = Fake::imap(google_world());
    let api = crate::gmail::standin::StandIn::start().unwrap();
    api.state().add(GMAIL_IDS + 2, &["INBOX", "CATEGORY_SOCIAL"]);
    let _routed = api.route();
    // No moves (what a mailbox sends while moves are switched off): nothing at all.
    let result = whole(&signed_in(&imap, Vec::new()), Limits::in_pieces(), gmail());
    assert_eq!(result.errors, Vec::<String>::new());
    assert!(result.gmail_moved.is_empty());
    // Moves, but for an account signed in with a password, or another provider, or a server that
    // isn't Gmail's: none goes either.
    let moves = vec![moving(31, 2, GmailCategory::Primary)];
    let with_password = Fake::imap(gmail_world());
    let request = SyncRequest { gmail_moves: moves.clone(), ..request(account(Some(&with_password), None), local_folders()) };
    assert!(whole(&request, Limits::in_pieces(), gmail()).gmail_moved.is_empty());
    let mut microsoft = signed_in(&imap, moves.clone());
    microsoft.account.oauth = Some(OAuth { provider: OAuthProvider::Microsoft, ..Default::default() });
    assert!(whole(&microsoft, Limits::in_pieces(), gmail()).gmail_moved.is_empty());
    assert!(whole(&signed_in(&imap, moves), Limits::in_pieces(), Host::default()).gmail_moved.is_empty());
    assert!(api.requests().is_empty(), "{:?}", api.requests());
    assert_eq!(api.state().categories(GMAIL_IDS + 2), ["CATEGORY_SOCIAL"]);
}

#[test]
fn a_lasting_403_refuses_every_move_left_and_a_rate_limit_403_only_waits() {
    let imap = Fake::imap(google_world());
    let api = crate::gmail::standin::StandIn::start().unwrap();
    for uid in [1u32, 2] {
        api.state().add(GMAIL_IDS + u64::from(uid), &["INBOX", "CATEGORY_PERSONAL"]);
    }
    let _routed = api.route();
    let moves = vec![moving(30, 1, GmailCategory::Social), moving(31, 2, GmailCategory::Forums)];
    api.state().reason = "userRateLimitExceeded".into();
    api.state().faults.push_back(403);
    let result = whole(&signed_in(&imap, moves.clone()), Limits::in_pieces(), gmail());
    assert!(result.gmail_refused.is_empty() && result.gmail_moved.is_empty());
    assert_eq!(api.requests().len(), 1);
    api.state().reason = "accessNotConfigured".into();
    api.state().faults.push_back(403);
    let result = whole(&signed_in(&imap, moves.clone()), Limits::in_pieces(), gmail());
    assert_eq!(api.requests().len(), 2, "the second batch isn't tried after a lasting 403");
    assert!(result.gmail_moved.is_empty());
    assert_eq!(result.gmail_refused.len(), 2);
    assert!(result.errors.iter().any(|e| e.contains("isn't switched on")), "{:?}", result.errors);
}

/// `uids`, each a message of Gmail's in Primary, moved here (as messages 100 + uid) to `category`.
fn all_to(api: &crate::gmail::standin::StandIn, uids: std::ops::RangeInclusive<u32>, category: GmailCategory) -> Vec<GmailMove> {
    uids.map(|uid| {
        api.state().add(GMAIL_IDS + u64::from(uid), &["INBOX", "CATEGORY_PERSONAL"]);
        moving(Id::from(uid) + 100, uid, category)
    })
    .collect()
}

fn sorted_by_message(mut moves: Vec<GmailMove>) -> Vec<GmailMove> {
    moves.sort_by_key(|m| m.message);
    moves
}

#[test]
fn a_stop_partway_through_halving_keeps_what_went_and_the_rest_waits() {
    for status in [401u16, 429, 500, 503] {
        let imap = Fake::imap(google_world());
        let api = crate::gmail::standin::StandIn::start().unwrap();
        let mut moves = all_to(&api, 1..=4, GmailCategory::Primary);
        let social = all_to(&api, 5..=5, GmailCategory::Social);
        moves.extend(&social);
        let _routed = api.route();
        api.state().echo = true;
        // Primary's 1-4 refused, Social's 5 taken, Primary's 1-2 taken, Primary's 3-4: `status`.
        api.state().faults.extend([400, 0, 0, status]);
        let result = whole(&signed_in(&imap, moves.clone()), Limits::in_pieces(), gmail());
        assert_eq!(sorted_by_message(result.gmail_moved.clone()), [moves[0], moves[1], social[0]], "{status}");
        assert!(result.gmail_refused.is_empty() && result.gmail_unsent == 0, "{status}");
        assert_eq!(api.requests().len(), 4, "{status}");
        assert_eq!(result.errors.len(), 1, "{status}: {:?}", result.errors);
        // Gmail turning the token down is the sign-in's refusal, said so; the others are not (#1556).
        assert_eq!(result.auth_refused, Some(status == 401), "{status}");
        let said = &result.errors[0];
        assert!(said.contains("2 messages") && !said.contains(crate::gmail::standin::TOKEN), "{status}: {said}");
        assert_eq!(api.state().categories(GMAIL_IDS + 3), ["CATEGORY_PERSONAL"], "{status}");
        // And the mail is read all the same.
        assert!(!delta(&result, "INBOX").gmail.is_empty(), "{status}");
    }
}
