// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

fn server(size: u64) -> Option<crate::sync::ServerMessage> {
    Some(crate::sync::ServerMessage { size, ..Default::default() })
}

fn whole() -> Message {
    Message { body: Body { text: "x".repeat(2000), html: None }, ..Default::default() }
}

fn preview() -> Body {
    Body { text: "Only the start".into(), html: None }
}

/// #273: a message all of which is here has its own size, whatever its server said.
#[test]
fn a_whole_message_has_its_own_size() {
    assert_eq!(whole().list_size(), Some(2000));
    assert_eq!(Message { server: server(30 << 20), ..whole() }.list_size(), Some(2000));
}

/// #300: an IMAP message too large to download has the size its server gave, whatever header
/// it has; without that, a header of the mark's name is not believed, whoever wrote it.
#[test]
fn a_message_too_large_to_download_has_its_size_on_the_server() {
    let header = |name: &str, size: &str| vec![(name.to_string(), size.to_string())];
    let too_large = Message { body: preview(), not_downloaded: 62_914_560, ..Default::default() };
    assert_eq!(too_large.list_size(), Some(62_914_560));
    let marked = Message { headers: header(NOT_DOWNLOADED, "62914560"), ..too_large.clone() };
    assert_eq!(marked.list_size(), Some(62_914_560));
    // A sender's header saying otherwise changes nothing.
    assert_eq!(Message { headers: header(NOT_DOWNLOADED, "1"), ..too_large.clone() }.list_size(), Some(62_914_560));
    // Only the header (a sender's, or one a file from before kept): no size, and a rule can't
    // tell how big it is (#566).
    for name in [NOT_DOWNLOADED, "x-mailcraft-not-downloaded"] {
        let only_header = Message { body: preview(), headers: header(name, "62914560"), ..Default::default() };
        assert_eq!(only_header.list_size(), None, "{name}");
        assert!(!only_header.size_known(), "{name}");
    }
    assert!(too_large.size_known() && whole().size_known());
}
