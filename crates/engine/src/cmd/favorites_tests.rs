// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Favorites of the folder pane when an account's server has a list of its own (the folders
//! Outlook shows under Favorites): what `sync.applyFavorites` makes of a download, what the pane
//! then lists, what `folder.favorite` says, and what a mailbox file holds of it.

use mailcraft_model::remote::{FavoritesDownload, FavoritesOutcome, RemoteFavorite};
use mailcraft_model::{FolderKind, Id, Mailbox};
use serde_json::{Value, json};

use super::folder::{FROM_OUTLOOK, favorites, favorites_from_server};
use super::remote::apply_favorites;
use crate::{CmdError, Session};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// A mailbox with the owner's local account and an account that signs in with Microsoft, which
/// has folders in its Inbox and at the top, and two favourites of the owner's own making.
struct Setup {
    s: Session,
    account: Id,
    inbox: Id,
    sent: Id,
    projects: Id,
    apollo: Id,
    receipts: Id,
    team: Id,
    local_inbox: Id,
}

fn setup() -> Setup {
    let mut s = Session::at(Mailbox::with_local_account("Avery Quinn", "avery@lumen.example"), 1_791_993_600, 0);
    let local = s.mailbox.accounts[0].id;
    let local_inbox = s.mailbox.folder_of_kind(local, FolderKind::Inbox).unwrap();
    let added = run(&mut s, "account.add", json!({"email": "avery@mail.example", "incoming": {"host": "outlook.example.org"}, "auth": "oauth2"}));
    let account = added["id"].as_u64().unwrap();
    let kind = |s: &Session, kind: FolderKind| s.mailbox.folder_of_kind(account, kind).unwrap();
    let (inbox, sent) = (kind(&s, FolderKind::Inbox), kind(&s, FolderKind::Sent));
    let mut folder = |name: &str, parent: Option<Id>| {
        run(&mut s, "folder.new", json!({"name": name, "parent": parent, "account": account}))["id"].as_u64().unwrap()
    };
    let projects = folder("Projects", Some(inbox));
    let apollo = folder("Apollo", Some(projects));
    let receipts = folder("Receipts", None);
    let team = folder("Team Lumen", None);
    // The owner's own favourites of that account: its Inbox (as every account's is) and Apollo.
    run(&mut s, "folder.favorite", json!({"id": apollo, "value": true}));
    Setup { s, account, inbox, sent, projects, apollo, receipts, team, local_inbox }
}

fn favorite(path: &[&str], kind: FolderKind, root: FolderKind) -> RemoteFavorite {
    RemoteFavorite { path: path.iter().map(|name| name.to_string()).collect(), kind, root }
}

fn read(account: Id, folders: Vec<RemoteFavorite>) -> FavoritesDownload {
    FavoritesDownload { account, email: "avery@mail.example".into(), outcome: FavoritesOutcome::Read, folders, skipped: 0, unresolved: 0 }
}

fn marked(s: &Session) -> Vec<Id> {
    s.mailbox.folders.iter().filter(|f| f.favorite).map(|f| f.id).collect()
}

#[test]
fn the_servers_list_is_what_the_pane_shows_and_the_marks_made_here_are_kept() {
    let mut t = setup();
    let own = vec![t.local_inbox, t.inbox, t.apollo];
    assert_eq!((favorites(&t.s), marked(&t.s)), (own.clone(), own.clone()));
    assert!(!favorites_from_server(&t.s, t.account));

    // Outlook's list, in Outlook's order: found by what a folder is first, then by where it is,
    // whatever it is called there and whatever the case; one the mailbox doesn't have is left out.
    let download = read(
        t.account,
        vec![
            favorite(&["RECEIPTS"], FolderKind::Custom, FolderKind::Custom),
            favorite(&["Gesendete Elemente"], FolderKind::Sent, FolderKind::Sent),
            favorite(&["Posteingang", "projects"], FolderKind::Custom, FolderKind::Inbox),
            favorite(&["Nowhere", "At all"], FolderKind::Custom, FolderKind::Custom),
            favorite(&["Posteingang"], FolderKind::Inbox, FolderKind::Inbox),
            favorite(&["Receipts"], FolderKind::Custom, FolderKind::Custom),
            favorite(&[" Team Lumen "], FolderKind::Custom, FolderKind::Custom),
        ],
    );
    let rev = t.s.rev();
    let answer = apply_favorites(&mut t.s, &download).unwrap();
    assert_eq!(
        answer,
        json!({"outcome": "read", "from": "server", "favorites": [t.receipts, t.sent, t.projects, t.inbox, t.team], "absent": 1, "changed": true})
    );
    assert!(t.s.rev() > rev && t.s.dirty);
    assert!(favorites_from_server(&t.s, t.account));
    // That account's list first, in the server's order; the other account's own after it.
    assert_eq!(favorites(&t.s), [t.receipts, t.sent, t.projects, t.inbox, t.team, t.local_inbox]);
    // The marks made here are as they were: kept aside, not lost.
    assert_eq!(marked(&t.s), own);
    let listed = run(&mut t.s, "folder.list", json!({}));
    assert_eq!(listed["favorites"], json!([t.receipts, t.sent, t.projects, t.inbox, t.team, t.local_inbox]));
    let from: Vec<&str> = listed["accounts"].as_array().unwrap().iter().map(|a| a["favoritesFrom"].as_str().unwrap()).collect();
    assert_eq!(from, ["mailbox", "server"]);

    // The list comes from Outlook and is changed there: a folder of that account is not made
    // a favourite or taken off here, and nothing changes for the asking.
    for (id, value) in [(t.apollo, json!(false)), (t.receipts, json!(true)), (t.team, Value::Null), (t.inbox, json!(false))] {
        let params = if value.is_null() { json!({"id": id}) } else { json!({"id": id, "value": value}) };
        assert_eq!(t.s.run("folder.favorite", &params), Err(CmdError::Failed(FROM_OUTLOOK.into())), "{params}");
    }
    assert_eq!(marked(&t.s), own);
    // A folder of an account whose list is its own is marked as ever.
    run(&mut t.s, "folder.favorite", json!({"id": t.local_inbox, "value": false}));
    run(&mut t.s, "folder.favorite", json!({"id": t.local_inbox, "value": true}));

    // The same list again changes nothing; the same folders in another order do.
    let rev = t.s.rev();
    assert_eq!(apply_favorites(&mut t.s, &download).unwrap()["changed"], false);
    assert_eq!(t.s.rev(), rev);

    // The owner would rather have the ones kept here: they are back exactly, and can be changed.
    let shown = run(&mut t.s, "view.favorites", json!({"own": true}));
    assert_eq!(shown["own"], true);
    assert_eq!(
        shown["accounts"],
        json!([{"account": t.s.mailbox.accounts[0].id, "from": "mailbox", "listed": 1}, {"account": t.account, "from": "mailbox", "listed": 2}])
    );
    // (The local Inbox, taken off and added again above, now comes last: v0.12.17.)
    assert_eq!(favorites(&t.s), [t.inbox, t.apollo, t.local_inbox]);
    run(&mut t.s, "folder.favorite", json!({"id": t.team, "value": true}));
    assert_eq!(favorites(&t.s), [t.inbox, t.apollo, t.local_inbox, t.team]);
    // And Outlook's again: the server's list was kept meanwhile, and so were the owner's marks.
    let shown = run(&mut t.s, "view.favorites", json!({"own": false}));
    let ids: Vec<u64> = shown["favorites"].as_array().unwrap().iter().map(|f| f["id"].as_u64().unwrap()).collect();
    assert_eq!(ids, [t.receipts, t.sent, t.projects, t.inbox, t.team, t.local_inbox]);
    assert_eq!(shown["favorites"][2]["path"], "Inbox/Projects");
    assert_eq!(marked(&t.s), [t.local_inbox, t.inbox, t.apollo, t.team]);
    assert!(t.s.run("view.favorites", &json!({"own": "yes"})).is_err());
    assert_eq!(run(&mut t.s, "view.favorites", json!({}))["own"], false);
}

#[test]
fn a_favourite_removed_in_outlook_goes_and_a_list_that_cannot_be_had_gives_way_to_the_mailboxs_own() {
    let mut t = setup();
    let own = favorites(&t.s);
    let sent = favorite(&[], FolderKind::Sent, FolderKind::Sent);
    let receipts = favorite(&["Receipts"], FolderKind::Custom, FolderKind::Custom);
    let apollo = favorite(&["Inbox", "Projects", "Apollo"], FolderKind::Custom, FolderKind::Custom);
    apply_favorites(&mut t.s, &read(t.account, vec![sent.clone(), receipts.clone(), apollo.clone()])).unwrap();
    assert_eq!(favorites(&t.s)[..3], [t.sent, t.receipts, t.apollo]);
    // Taken off in Outlook, and put in another order there: so it is here at the next look.
    apply_favorites(&mut t.s, &read(t.account, vec![apollo.clone(), sent.clone()])).unwrap();
    assert_eq!(favorites(&t.s), [t.apollo, t.sent, t.local_inbox]);
    // All of them taken off there: the account has no favourites, which is not "no list".
    apply_favorites(&mut t.s, &read(t.account, Vec::new())).unwrap();
    assert_eq!(favorites(&t.s), [t.local_inbox]);
    assert!(favorites_from_server(&t.s, t.account));

    // It couldn't be read this time: what was kept stays, whatever came along with the word.
    apply_favorites(&mut t.s, &read(t.account, vec![sent.clone()])).unwrap();
    let failed = FavoritesDownload { outcome: FavoritesOutcome::Failed, ..read(t.account, vec![receipts.clone()]) };
    let answer = apply_favorites(&mut t.s, &failed).unwrap();
    assert_eq!((answer["changed"].clone(), answer["from"].clone()), (json!(false), json!("server")));
    assert_eq!(favorites(&t.s), [t.sent, t.local_inbox]);
    // The server has no such list, or it may not be read: the mailbox's own are what there is,
    // exactly as they were, and `folder.favorite` works again.
    for outcome in [FavoritesOutcome::Missing, FavoritesOutcome::NotPermitted] {
        apply_favorites(&mut t.s, &read(t.account, vec![sent.clone()])).unwrap();
        let gone = FavoritesDownload { outcome, ..read(t.account, vec![receipts.clone()]) };
        let answer = apply_favorites(&mut t.s, &gone).unwrap();
        assert_eq!((answer["changed"].clone(), answer["from"].clone(), answer["favorites"].clone()), (json!(true), json!("mailbox"), json!([])));
        assert_eq!(favorites(&t.s), own, "{outcome:?}");
        assert!(t.s.mailbox.favorites_from_server.is_empty());
        // (Nothing to drop the second time.)
        assert_eq!(apply_favorites(&mut t.s, &gone).unwrap()["changed"], false);
    }
    run(&mut t.s, "folder.favorite", json!({"id": t.receipts, "value": true}));
    run(&mut t.s, "folder.favorite", json!({"id": t.receipts, "value": false}));
    assert_eq!(favorites(&t.s), own);
}

/// Favourites kept here are listed in the order they were added, those from before that was kept
/// first; dragging one (`folder.favoriteMove`) puts it before or after another (v0.12.17).
#[test]
fn favorites_keep_the_order_they_were_added_and_dragged_in() {
    let Setup { mut s, inbox, apollo, receipts, team, local_inbox, .. } = setup();
    run(&mut s, "folder.favorite", json!({"id": team, "value": true}));
    run(&mut s, "folder.favorite", json!({"id": receipts, "value": true}));
    // Receipts was made before Team Lumen, but added after it.
    assert_eq!(favorites(&s), [local_inbox, inbox, apollo, team, receipts]);
    run(&mut s, "folder.favoriteMove", json!({"id": receipts, "before": local_inbox}));
    assert_eq!(favorites(&s), [receipts, local_inbox, inbox, apollo, team]);
    run(&mut s, "folder.favoriteMove", json!({"id": receipts, "after": apollo}));
    assert_eq!(favorites(&s), [local_inbox, inbox, apollo, receipts, team]);
    run(&mut s, "folder.favoriteMove", json!({"id": local_inbox}));
    assert_eq!(favorites(&s), [inbox, apollo, receipts, team, local_inbox]);
    // Taken off and added again, it goes last.
    run(&mut s, "folder.favorite", json!({"id": apollo, "value": false}));
    run(&mut s, "folder.favorite", json!({"id": apollo, "value": true}));
    assert_eq!(favorites(&s), [inbox, receipts, team, local_inbox, apollo]);
    // Only favourites are moved, and only one place is named.
    assert!(s.run("folder.favoriteMove", &json!({"id": inbox, "before": team, "after": apollo})).is_err());
    let sent = s.mailbox.folder_of_kind(s.mailbox.folder(inbox).unwrap().account, FolderKind::Sent).unwrap();
    assert!(s.run("folder.favoriteMove", &json!({"id": sent})).is_err());
    // And the order is kept in the mailbox file.
    let saved: Mailbox = serde_json::from_value(serde_json::to_value(&s.mailbox).unwrap()).unwrap();
    assert_eq!(saved.folder(apollo).unwrap().favorite_rank, s.mailbox.folder(apollo).unwrap().favorite_rank);
}
