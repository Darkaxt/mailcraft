// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Names as they are kept (#454): a folder's, a calendar's, a rule's or a signature's goes through
//! the names crate's step, a category's keeps its server's spelling, and a mailbox opened again
//! is cleaned the same way without anything going up to its server as a change.

use crate::*;

#[test]
fn a_name_is_one_line_of_words_and_shows_all_it_has() {
    // Words a line break or a tab parted stay parted, by one space.
    assert_eq!(clean_name("Project\nApollo").as_deref(), Some("Project Apollo"));
    assert_eq!(clean_name("  Project \t\r\n  Apollo  ").as_deref(), Some("Project Apollo"));
    // What shows nothing goes; a control character that isn't white space goes without a space.
    assert_eq!(clean_name("Pro\u{200b}jects\u{202e}").as_deref(), Some("Projects"));
    assert_eq!(clean_name("Pro\u{7}jects").as_deref(), Some("Projects"));
    // A joiner inside a word, and an emoji's selector, are part of what shows.
    assert_eq!(clean_name("👩\u{200d}💻 Code ❤\u{fe0f}").as_deref(), Some("👩\u{200d}💻 Code ❤\u{fe0f}"));
    // Nothing that shows is no name.
    for nothing in ["", " \t\n ", "\u{200b}\u{feff}", "\u{3164}"] {
        assert_eq!(clean_name(nothing), None, "{nothing:?}");
    }
    // Invisible characters don't take up the length.
    let hidden = format!("{}Apollo", "\u{200b}".repeat(MAX_NAME * 2));
    assert_eq!(clean_name(&hidden).as_deref(), Some("Apollo"));
    assert_eq!(clean_name(&"x".repeat(500)).map(|s| s.chars().count()), Some(MAX_NAME));
}

#[test]
fn opening_a_mailbox_cleans_a_folders_name_and_the_servers_with_it() {
    let mut mb = Mailbox::with_local_account("Ada Lovelace", "ada@example.org");
    let account = mb.accounts[0].id;
    let server = |name: &str| Some(ServerFolder { id: format!("F-{name}"), name: name.into(), ..Default::default() });
    // As an earlier version kept them: the server's name, and the folder's, alike.
    mb.folders.push(Folder { id: 900, account, name: "Team  Projects".into(), server: server("Team  Projects"), ..Default::default() });
    mb.folders.push(Folder { id: 901, account, name: "\u{200b}".into(), server: server("\u{200b}"), ..Default::default() });
    // Renamed here, and the server not told yet: the rename still goes.
    mb.folders.push(Folder { id: 902, account, name: "New  name".into(), server: server("Old name"), ..Default::default() });
    // On this computer only.
    mb.folders.push(Folder { id: 903, account, name: "Line\nbreak".into(), ..Default::default() });
    mb.repair();
    let names = |id: Id| mb.folder(id).map(|f| (f.name.clone(), f.server.as_ref().map(|s| s.name.clone())));
    assert_eq!(names(900), Some(("Team Projects".into(), Some("Team Projects".into()))));
    assert_eq!(names(901), Some(("Folder".into(), Some("Folder".into()))));
    assert_eq!(names(902), Some(("New name".into(), Some("Old name".into()))));
    assert_eq!(names(903), Some(("Line break".into(), None)));
    // The name the server's list gives it now is the one it has: nothing is a rename.
    for (id, listed) in [(900, "Team  Projects"), (901, "\u{200b}")] {
        assert_eq!(listed_folder_name(listed), mb.folder(id).map(|f| f.name.clone()));
    }
}
