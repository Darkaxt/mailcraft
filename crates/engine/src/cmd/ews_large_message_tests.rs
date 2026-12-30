// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A message of an Exchange server account that is larger than MailCraft takes (#3129): it stays
//! as its headers, says so, is told of once, and is never asked for again.

use mailcraft_model::Message;
use mailcraft_model::sync::{EwsFolderDeltas, EwsMessagePage, GraphFetched, GraphFolder, GraphMessage, ServerMessage};
use serde_json::json;

use super::*;

const ME: &str = "ada@example.org";
const URL: &str = "https://exchange.example.org/EWS/Exchange.asmx";

fn piece(account: Id) -> EwsMailResult {
    EwsMailResult { account, email: ME.into(), url: URL.into(), partial: true, ..Default::default() }
}

fn listed(id: &str, key: &str, draft: bool) -> GraphMessage {
    GraphMessage {
        server: ServerMessage { id: id.into(), size: 60 << 20, change_key: key.into(), ..Default::default() },
        subject: format!("About {id}"),
        received: 1_000,
        preview: "Attached are the drawings".into(),
        draft: Some(draft),
        ..Default::default()
    }
}

/// An account with "Drawings" (`big`) and "Kickoff" (`small`) listed in its Inbox, and a draft
/// (`draft`), keeping all its mail.
fn session() -> (Session, Id) {
    let mut s = Session::empty();
    let added = s.run("account.add", &json!({"email": ME, "kind": "exchange", "ews": {"url": URL}})).unwrap();
    let account = added["id"].as_u64().unwrap();
    s.run("account.edit", &json!({"id": account, "keepOffline": "all", "downloadInFull": "everything"})).unwrap();
    let folder = |id: &str, name: &str, kind| GraphFolder { id: id.into(), name: name.into(), kind, ..Default::default() };
    let changed = vec![folder("F1", "Inbox", FolderKind::Inbox), folder("F2", "Drafts", FolderKind::Drafts)];
    let folders = Some(EwsFolderDeltas { changed, afresh: true, ..Default::default() });
    apply_ews_mail(&mut s, EwsMailResult { folders, hierarchy: "H1".into(), ..piece(account) }).unwrap();
    page(&mut s, account, "F1", "", "S1", vec![listed("big", "K1", false), listed("small", "K1", false)]);
    page(&mut s, account, "F2", "", "D1", vec![listed("draft", "K1", true)]);
    (s, account)
}

fn page(s: &mut Session, account: Id, folder: &str, from: &str, state: &str, messages: Vec<GraphMessage>) {
    let page = EwsMessagePage {
        folder: folder.into(),
        messages,
        afresh: from.is_empty(),
        last: true,
        from: from.into(),
        state: state.into(),
        ..Default::default()
    };
    apply_ews_mail(s, EwsMailResult { pages: vec![page], ..piece(account) }).unwrap();
}

fn here<'s>(s: &'s Session, id: &str) -> &'s Message {
    s.mailbox.messages.values().find(|m| m.server.as_ref().is_some_and(|server| server.id == id)).unwrap()
}

fn too_large(account: Id, ids: &[&str]) -> GraphFetchResult {
    let ids: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    GraphFetchResult { account, email: ME.into(), failed: ids.clone(), too_large: ids, versions: versions("K1"), ..Default::default() }
}

/// "draft" asked for in the version `key`.
fn versions(key: &str) -> std::collections::BTreeMap<String, String> {
    [("draft".to_owned(), key.to_owned())].into()
}

fn queue(s: &Session, account: Id) -> Vec<String> {
    let mut ids = ews_fetch_request(s, account, None, 100).unwrap().ids;
    ids.sort();
    ids
}

/// The mailbox saved and opened again: what this session alone remembered is gone.
fn opened_again(s: &Session) -> Session {
    let mut again = Session::empty();
    again.mailbox = serde_json::from_value(serde_json::to_value(&s.mailbox).unwrap()).unwrap();
    again
}

/// Before, it was asked for again at every start, and each time its reading pane showed it.
#[test]
fn a_message_too_large_is_asked_for_once_and_not_again_after_a_restart() {
    let (mut s, account) = session();
    assert_eq!(queue(&s, account), ["big", "draft", "small"]);
    apply_ews_fetch(&mut s, too_large(account, &["big"])).unwrap();
    assert_eq!(queue(&s, account), ["draft", "small"]);
    let again = opened_again(&s);
    assert_eq!(queue(&again, account), ["draft", "small"], "it is not asked for at every start");
    let big = here(&again, "big");
    assert!(ews_fetch_request(&again, account, Some(big.id), 1).unwrap().ids.is_empty(), "nor when it is opened");
    assert!(!again.mailbox.fetchable(big));
    // It is still only its headers, on the server, and known to be: nothing takes it for whole.
    assert!(big.unfetched && big.not_downloaded > 50 << 20 && big.partly_here());
    assert_eq!((big.subject.as_str(), big.body.text.as_str()), ("About big", "Attached are the drawings"));
}

/// (The fork, #182.) One that is whole here, whose new copy or the bytes it came as are too large, keeps
/// what is here: nothing calls it too large, and it is not asked for again.
#[test]
fn a_message_whole_here_whose_new_copy_is_too_large_stays_as_it_is() {
    for original in [false, true] {
        let (mut s, account) = session();
        let id = here(&s, "big").id;
        let m = s.mailbox.message_mut(id).unwrap();
        m.unfetched = false;
        m.awaits_version(true);
        (m.unfetched, m.stale, m.original_wanted) = (true, !original, original);
        assert_eq!(queue(&s, account), ["big", "draft", "small"]);
        let answer = apply_ews_fetch(&mut s, too_large(account, &["big"])).unwrap();
        assert_eq!(answer["tooLarge"], json!([]), "original {original}");
        let again = opened_again(&s);
        assert_eq!(queue(&again, account), ["draft", "small"], "original {original}");
        let big = here(&again, "big");
        assert!(!big.partly_here() && !big.stale && !big.whole_here && !big.original_wanted, "original {original}");
        assert_eq!(big.original_tries > 0, original);
    }
}

/// It can't be moved to another account, whose copy would be the headers alone, nor forwarded as
/// a file; and a draft made smaller elsewhere is fetched again.
#[test]
fn a_message_too_large_stays_where_it_is_and_a_draft_changed_there_is_fetched_again() {
    let (mut s, account) = session();
    apply_ews_fetch(&mut s, too_large(account, &["big", "draft"])).unwrap();
    let big = here(&s, "big").id;
    let why = s.run("mail.forwardAsAttachment", &json!({"ids": [big]})).unwrap_err().to_string();
    assert!(why.contains("too large to download"), "{why}");
    let local = s.run("account.add", &json!({"email": "zoe@example.org", "kind": "local"})).unwrap()["id"].as_u64().unwrap();
    let to = s.mailbox.folders.iter().find(|f| f.account == local).unwrap().id;
    let _ = s.run("mail.move", &json!({"ids": [big], "folder": to}));
    let big = here_or_moving(&s, big);
    assert!(big.unfetched && big.not_downloaded > 0, "never taken for whole, so its original is never let go");
    page(&mut s, account, "F2", "D1", "D2", vec![listed("draft", "K2", true)]);
    assert_eq!(here(&s, "draft").not_downloaded, 0);
    assert!(opened_again(&s).mailbox.fetchable(here(&s, "draft")));
}

fn here_or_moving(s: &Session, id: Id) -> &Message {
    s.mailbox.message(id).unwrap()
}

/// Nothing sends or prints the headers and preview as the message, and each says why: that it is
/// too large, not that it will come once it is opened. A reply only quotes what is here, as one to
/// an IMAP message too large to download does.
#[test]
fn a_message_too_large_is_never_sent_on_from_its_preview() {
    let (mut s, account) = session();
    apply_ews_fetch(&mut s, too_large(account, &["big", "draft"])).unwrap();
    let (big, draft) = (here(&s, "big").id, here(&s, "draft").id);
    s.mailbox.message_mut(big).unwrap().from = mailcraft_model::Address { email: ME.into(), ..Default::default() };
    let mut wrong = Vec::new();
    for (command, id) in [("mail.forward", big), ("mail.resend", big), ("mail.editDraft", draft)] {
        let params = json!({"id": id});
        // (The window waits for no download of it, so the command is what refuses.)
        assert!(s.fetch_first_plan(command, &params).ok().flatten().is_none(), "{command}");
        match s.run(command, &params) {
            Err(why) if why.to_string().contains("50.0 MB") => {}
            other => wrong.push((command, format!("{other:?}"))),
        }
    }
    match s.print_ids(&[big]) {
        Err(why) if why.to_string().contains("50.0 MB") => {}
        other => wrong.push(("file.print", format!("{other:?}"))),
    }
    for command in ["mail.reply", "mail.replyAll"] {
        s.run(command, &json!({"id": big})).unwrap();
    }
    match s.run("compose.attachItem", &json!({"id": big})) {
        Err(why) if why.to_string().contains("too large to download") => {}
        other => wrong.push(("compose.attachItem", format!("{other:?}"))),
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn small_draft(key: &str) -> Vec<GraphMessage> {
    let mut draft = listed("draft", key, true);
    draft.server.size = 2_000;
    vec![draft]
}

/// Nor is an older version's text taken for the new one, whose mark stays: written on from there,
/// the draft would lose what the new version has.
#[test]
fn a_draft_that_comes_in_an_older_version_is_not_taken() {
    let (mut s, account) = session();
    page(&mut s, account, "F2", "D1", "D2", small_draft("K2"));
    let came = |key: &str| GraphFetchResult {
        fetched: vec![GraphFetched { id: "draft".into(), mime: b"Subject: About draft\r\n\r\nThe text.\r\n".to_vec() }],
        versions: versions(key),
        ..too_large(account, &[])
    };
    apply_ews_fetch(&mut s, came("K1")).unwrap();
    assert!(here(&s, "draft").unfetched);
    apply_ews_fetch(&mut s, GraphFetchResult { versions: versions("K2"), ..too_large(account, &["draft"]) }).unwrap();
    apply_ews_fetch(&mut s, came("K1")).unwrap();
    assert!(here(&s, "draft").never_coming());
    apply_ews_fetch(&mut s, came("K2")).unwrap();
    assert!(!here(&s, "draft").partly_here(), "the version here is taken");
}
