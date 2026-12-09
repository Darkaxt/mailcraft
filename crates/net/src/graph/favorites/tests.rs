// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Favorites of Outlook against the strict stand-in, and the readers of the document and of
//! its ids against whatever can be thrown at them. Nothing here leaves this machine; every name
//! and every id is invented.

use std::cell::RefCell;

use proptest::prelude::*;

use super::xml::{MAX_ENTRIES, favorites_of};
use super::*;
use crate::graph::standin::{CONFIGURATION_CANARY, Favorite, StandIn, TOKEN};

/// An id that could be a folder's and is nobody's here: of another mailbox, or of a folder that
/// is long gone.
fn stranger(n: usize) -> String {
    format!("AAMkAGFub3RoZXItbWFpbGJveC1leGFtcGxlLm9yZwAuAAAAAAB7Q+x/Lm9SnT4qB3L0d9EBAFh2c/Kp+0aTmWvN4uYx1RoAAAIB{n:04}AAAA=")
}

/// Read the Favorites from a stand-in, noting how long was waited instead of waiting.
fn read(server: &StandIn) -> (Result<FavoritesDownload, NetError>, Vec<Duration>) {
    let pauses = RefCell::new(Vec::new());
    let read = favorites_at(&server.url(), TOKEN, &|pause| pauses.borrow_mut().push(pause));
    (read, pauses.into_inner())
}

fn names(download: &FavoritesDownload) -> Vec<String> {
    download.folders.iter().map(|folder| folder.path.join("/")).collect()
}

/// The mailbox of the tests: folders in the Inbox and at the top, three levels down at the
/// deepest, and Favorites that name seven of them among entries for folders that are gone.
fn mailbox() -> (StandIn, Vec<String>) {
    let server = StandIn::start().unwrap();
    let mut state = server.state();
    let inbox = state.well_known("inbox");
    let sent = state.well_known("sentitems");
    let projects = state.add_folder("Projects", Some(&inbox));
    let apollo = state.add_folder("Apollo", Some(&projects));
    let launch = state.add_folder("Launch", Some(&apollo));
    let receipts = state.add_folder("Receipts", None);
    let team = state.add_folder("Team Lumen", None);
    let travel = state.add_folder("Travel", Some(&receipts));
    // Outlook's order is the order of the indexes, whatever order the document has them in.
    state.add_favorite(&receipts, 12);
    state.add_favorite(&inbox, 0);
    state.add_favorite(&launch, 9);
    state.add_favorite(&sent, 3);
    state.add_favorite(&team, 15);
    state.add_favorite(&travel, 20);
    state.add_favorite(&projects, 5);
    let listed = state.favorites.get_or_insert_with(Vec::new);
    // Entries of long ago: the folders they name are not folders of this mailbox today.
    for n in 0..14 {
        listed.push(Favorite { name: "Inbox".into(), index: Some(1 + n), kind: "Folder".into(), folder_id: stranger(n as usize) });
    }
    drop(state);
    (server, vec![inbox, sent, projects, apollo, launch, receipts, team, travel])
}

#[test]
fn the_favorites_come_in_outlooks_order_and_the_stale_ones_are_left_out() {
    let (server, _) = mailbox();
    let (download, pauses) = read(&server);
    let download = download.unwrap();
    assert_eq!(download.outcome, FavoritesOutcome::Read);
    assert_eq!(
        names(&download),
        ["Inbox", "Sent Items", "Inbox/Projects", "Inbox/Projects/Apollo/Launch", "Receipts", "Team Lumen", "Receipts/Travel"]
    );
    let kinds: Vec<(FolderKind, FolderKind)> = download.folders.iter().map(|folder| (folder.kind, folder.root)).collect();
    assert_eq!(
        kinds,
        [
            (FolderKind::Inbox, FolderKind::Inbox),
            (FolderKind::Sent, FolderKind::Sent),
            (FolderKind::Custom, FolderKind::Inbox),
            (FolderKind::Custom, FolderKind::Inbox),
            (FolderKind::Custom, FolderKind::Custom),
            (FolderKind::Custom, FolderKind::Custom),
            (FolderKind::Custom, FolderKind::Custom),
        ]
    );
    assert_eq!((download.skipped, download.unresolved), (0, 14));
    assert!(pauses.is_empty());

    // What was asked, and how: the one item by its name, with the token and nothing else; then
    // folders, twenty to a batch, each by its id as one piece of an address and for three of
    // its properties. Nothing was written, and nothing was asked that the service doesn't take.
    let state = server.state();
    let first = &state.requests[0];
    assert_eq!((first.method.as_str(), first.status), ("GET", 200));
    assert_eq!(first.target, "/beta/me/mailFolders/root/userConfigurations/Aggregated.OwaUserConfiguration");
    assert_eq!(first.header("authorization"), format!("Bearer {TOKEN}"));
    let batches: Vec<_> = state.requests.iter().filter(|asked| asked.path.last().is_some_and(|last| last == "$batch")).collect();
    assert!(batches.iter().all(|batch| batch.method == "POST" && batch.target == "/v1.0/$batch" && batch.status == 200));
    let sizes: Vec<usize> = batches.iter().map(|batch| batch.json()["requests"].as_array().unwrap().len()).collect();
    // Twenty-one entries and the eight folders that are known by name; then the folders above.
    assert_eq!(sizes, [20, 9, 1]);
    let folders: Vec<_> = state.requests.iter().filter(|asked| asked.path.len() == 4 && asked.path[2] == "mailFolders").collect();
    assert_eq!(folders.len(), 30);
    for asked in &folders {
        assert_eq!(asked.method, "GET");
        assert_eq!(asked.query, [("$select".to_string(), "id,displayName,parentFolderId".to_string())], "{}", asked.target);
        assert!(!asked.target.contains('+') && asked.target.matches('/').count() == 4, "{}", asked.target);
    }
    assert!(state.writes().is_empty());
    let refused: Vec<u16> = state.requests.iter().map(|asked| asked.status).filter(|status| *status >= 400).collect();
    assert_eq!(refused, [404; 14]);
    // Of the folders above the favourites only those that weren't known already were asked
    // about: "Apollo" (the Inbox, "Projects" and "Receipts" had been told).
    assert_eq!(batches[2].json()["requests"].as_array().unwrap().len(), 1);

    // Nothing of the rest of the document, and no id, is in what comes back.
    let shown = format!("{download:?} {}", serde_json::to_string(&download).unwrap());
    assert!(!shown.contains(CONFIGURATION_CANARY) && !shown.contains("AQMk") && !shown.contains("AAMk"), "{shown}");
}

#[test]
fn a_document_that_is_huge_or_broken_is_an_error_and_never_a_list() {
    let whole = StandIn::start().unwrap().state().configuration_xml();
    let cut: String = {
        let (server, _) = mailbox();
        let document = server.state().configuration_xml();
        // Cut in the middle of the list.
        let at = document.find("OutlookFavorite>").unwrap() + 40;
        document[..at].to_string()
    };
    let nested = format!("{}{}", "<a>".repeat(200), "</a>".repeat(200));
    let with_dtd = format!("<!DOCTYPE x [<!ENTITY e \"{}\">]>{whole}", "boom ".repeat(10));
    for (document, what) in [
        (cut, "cut short"),
        ("not XML at all".to_string(), "no XML"),
        ("<a><b></a></b>".to_string(), "crossed"),
        (nested, "too deep"),
        (with_dtd, "a DTD"),
        ("\u{0}\u{1}<".to_string(), "control characters"),
    ] {
        let server = StandIn::start().unwrap();
        server.state().configuration_document = Some(document);
        match what {
            // (Text with no element in it has no list, and is no list.)
            "no XML" => assert_eq!(read(&server).0.unwrap().outcome, FavoritesOutcome::Missing),
            _ => {
                let refused = read(&server).0.unwrap_err();
                assert!(matches!(refused, NetError::Proto(ProtoError::Protocol(_))), "{what}: {refused:?}");
                assert_eq!(server.state().requests.len(), 1, "{what}: nothing more is asked");
            }
        }
    }
    // Larger than is read: the answer is not taken at all.
    let server = StandIn::start().unwrap();
    server.state().configuration_document = Some(format!("<a>{}</a>", "x".repeat(7 * 1024 * 1024)));
    assert!(read(&server).0.is_err());
    assert_eq!(server.state().requests.len(), 1);

    // A list of a thousand entries: as many as are read are asked about, the rest are counted.
    let server = StandIn::start().unwrap();
    {
        let mut state = server.state();
        let listed: Vec<Favorite> =
            (0..1_000usize).map(|n| Favorite { name: "x".into(), index: Some(n as i64), kind: "Folder".into(), folder_id: stranger(n) }).collect();
        state.favorites = Some(listed);
    }
    let download = read(&server).0.unwrap();
    assert_eq!((download.folders.len(), download.skipped as usize, download.unresolved as usize), (0, 1_000 - MAX_ENTRIES, MAX_ENTRIES));
}

proptest! {
    #[test]
    fn any_bytes_are_a_document_or_none(bytes in proptest::collection::vec(any::<u8>(), 0..300), text in "\\PC{0,200}") {
        use mailcraft_charset::base64::STANDARD;
        let _ = document(&text);
        if let Some(unpacked) = document(&STANDARD.encode(&bytes)) {
            let _ = favorites_of(&unpacked);
        }
    }

}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn whatever_the_list_holds_the_read_ends_without_a_panic(
        entries in proptest::collection::vec((proptest::option::of(any::<i64>()), "(Folder|folder|Persona|\\PC{0,6})", "(\\PC{0,30}|[A-Za-z0-9+/]{24,40}={0,2})"), 0..12)
    ) {
        let server = StandIn::start().unwrap();
        let listed = entries.iter().map(|(index, kind, id)| Favorite { name: "n".into(), index: *index, kind: kind.clone(), folder_id: id.clone() }).collect();
        server.state().favorites = Some(listed);
        let download = favorites_at(&server.url(), TOKEN, &|_| {});
        // The stand-in writes what it is given into the document as it is: a text that is no
        // XML makes no document, and that is an error and nothing worse.
        if let Ok(download) = download {
            prop_assert!(download.folders.is_empty());
            prop_assert!(download.skipped as usize + download.unresolved as usize <= entries.len());
        }
    }
}
