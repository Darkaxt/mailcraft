// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The online archive of an Exchange server account (#1818): one each, only an Exchange server
//! account's, gone with its owner, and nothing of its folders or mail written to the file.

use std::sync::Arc;

use crate::*;

fn exchange(mb: &mut Mailbox, email: &str) -> Id {
    let server = EwsServer { url: "https://mail.example.org/EWS/Exchange.asmx".into(), ..Default::default() };
    mb.add_account(Account { email: email.into(), kind: AccountKind::Exchange, ews: Some(server), ..Default::default() })
}

fn mailbox() -> (Mailbox, Id) {
    let mut mb = Mailbox::with_local_account("Ada Lovelace", "ada@example.org");
    let owner = exchange(&mut mb, "ada@corp.example.org");
    (mb, owner)
}

/// A folder of the archive's with a message in it, as a run would bring them. The folder's id.
fn archived(mb: &mut Mailbox, archive: Id) -> Id {
    let folder = mb.add_folder(archive, None, "2019").unwrap();
    let id = mb.alloc_id();
    mb.messages.insert(id, Arc::new(Message { id, account: archive, folder, subject: "Budget 2019".into(), ..Default::default() }));
    folder
}

#[test]
fn an_exchange_server_account_has_one_archive_with_no_folders_of_its_own() {
    let (mut mb, owner) = mailbox();
    let archive = mb.add_archive(owner).unwrap();
    assert_eq!(mb.add_archive(owner).unwrap(), archive, "one each: asking again finds it");
    let a = mb.account(archive).unwrap();
    assert!(a.is_archive() && !a.is_shared() && a.kind == AccountKind::Exchange);
    assert_eq!(a.email, "ada@corp.example.org");
    assert!(a.name.contains("Online Archive") && a.name.contains("ada@corp.example.org"));
    assert_eq!(a.ews, Some(EwsServer::default()), "no address and no sign-in of its own");
    assert!(mb.folders.iter().all(|f| f.account != archive), "its folders are the server's");
    assert_eq!(mb.archive_of(owner).map(|a| a.id), Some(archive));
    assert_eq!(mb.archive_owner(archive).map(|a| a.id), Some(owner));
    assert!(mb.archive_owner(owner).is_none());
}

#[test]
fn nothing_of_the_archive_is_written_to_the_file() {
    let (mut mb, owner) = mailbox();
    assert!(matches!(mb.for_disk(), std::borrow::Cow::Borrowed(_)), "nothing to leave out");
    let archive = mb.add_archive(owner).unwrap();
    assert!(matches!(mb.for_disk(), std::borrow::Cow::Borrowed(_)), "an archive with nothing held of it");
    let folder = archived(&mut mb, archive);
    mb.account_mut(archive).unwrap().ews.as_mut().unwrap().hierarchy = "H4sI-state".into();
    let disk = mb.for_disk();
    assert!(disk.account(archive).is_some_and(Account::is_archive), "the link to its owner is kept");
    assert!(disk.folder(folder).is_none() && disk.messages.values().all(|m| m.account != archive));
    assert_eq!(disk.account(archive).unwrap().ews, Some(EwsServer::default()), "nor where its folder list went on from");
    let written = serde_json::to_string(&*disk).unwrap();
    assert!(!written.contains("Budget 2019") && !written.contains("H4sI-state"));
    // The mailbox in hand is as it was.
    assert!(mb.folder(folder).is_some() && mb.messages.values().any(|m| m.subject == "Budget 2019"));
    // And the owner's mail is all there.
    assert_eq!(disk.folders.iter().filter(|f| f.account == owner).count(), mb.folders.iter().filter(|f| f.account == owner).count());
}

#[test]
fn a_file_that_holds_archive_mail_all_the_same_loses_it_when_read() {
    let (mut mb, owner) = mailbox();
    let archive = mb.add_archive(owner).unwrap();
    archived(&mut mb, archive);
    let written = serde_json::to_string(&mb).unwrap();
    let mut read: Mailbox = serde_json::from_str(&written).unwrap();
    let fixed = read.repair();
    assert!(fixed.iter().any(|f| f.contains("online archive")), "{fixed:?}");
    assert!(read.account(archive).is_some_and(Account::is_archive));
    assert!(read.folders.iter().all(|f| f.account != archive), "no folders, and no standard ones made for it");
    assert!(read.messages.values().all(|m| m.account != archive));
    assert!(read.repair().is_empty(), "once is enough: {:?}", read.repair());
}

/// A message of the owner's mailbox as a run brings it: in its Inbox, by the server's id.
fn on_owners_server(mb: &mut Mailbox, owner: Id) -> (Id, Id) {
    let inbox = mb.folder_of_kind(owner, FolderKind::Inbox).unwrap();
    mb.folder_mut(inbox).unwrap().server = Some(ServerFolder { id: "INBOX-ID".into(), ..Default::default() });
    let id = mb.alloc_id();
    let server = crate::sync::ServerMessage { id: "ITEM-1".into(), folder: "INBOX-ID".into(), ..Default::default() };
    mb.messages
        .insert(id, Arc::new(Message { id, account: owner, folder: inbox, subject: "Kickoff".into(), server: Some(server), ..Default::default() }));
    (id, inbox)
}

/// Mail moved into the archive that its server hasn't moved yet goes back where the server still
/// has it, when the archive is hidden or goes and in the mailbox file: never lost (#1818 review).
#[test]
fn a_move_into_the_archive_not_made_yet_is_put_back_not_lost() {
    let (mut mb, owner) = mailbox();
    let archive = mb.add_archive(owner).unwrap();
    let year = archived(&mut mb, archive);
    let (kickoff, inbox) = on_owners_server(&mut mb, owner);
    mb.move_messages(&[kickoff], year).unwrap();
    // Written to the file: where the server has it, in the owner's Inbox.
    let written = mb.for_disk();
    let m = written.message(kickoff).expect("written, not left out");
    assert_eq!((m.account, m.folder), (owner, inbox));
    assert!(written.messages.values().all(|m| m.subject != "Budget 2019"), "the archive's own mail stays out");
    drop(written);
    assert_eq!(mb.message(kickoff).unwrap().account, archive, "the mailbox in memory is as it was");
    // Hidden (or gone from the server): put back the same way.
    mb.remove_archive(archive).unwrap();
    let m = mb.message(kickoff).expect("kept");
    assert_eq!((m.account, m.folder), (owner, inbox));
    // Once the server has moved it, it is the archive's own and goes with it.
    let archive = mb.add_archive(owner).unwrap();
    let year = archived(&mut mb, archive);
    mb.move_messages(&[kickoff], year).unwrap();
    let folder_id = "YEAR-ID".to_string();
    mb.folder_mut(year).unwrap().server = Some(ServerFolder { id: folder_id.clone(), ..Default::default() });
    Arc::make_mut(mb.messages.get_mut(&kickoff).unwrap()).server.as_mut().unwrap().folder = folder_id;
    mb.remove_archive(archive).unwrap();
    assert!(mb.message(kickoff).is_none());
}

/// Mail is copied out of an online archive no more than into it: the server says no id for a
/// copy into another mailbox (#1834 review). And taking the archive away as an account puts back
/// what was moved into it, as hiding it does.
#[test]
fn nothing_is_copied_out_of_the_archive_and_removing_it_puts_moves_back() {
    let (mut mb, owner) = mailbox();
    let archive = mb.add_archive(owner).unwrap();
    let year = archived(&mut mb, archive);
    let (kickoff, inbox) = on_owners_server(&mut mb, owner);
    let budget = mb.messages.values().find(|m| m.subject == "Budget 2019").unwrap().id;
    assert!(matches!(mb.copy_message(budget, inbox), Err(ModelError::Invalid(why)) if why == COPY_OUT_OF_ARCHIVE));
    mb.move_messages(&[kickoff], year).unwrap();
    mb.remove_account(archive).unwrap();
    let m = mb.message(kickoff).expect("kept");
    assert_eq!((m.account, m.folder), (owner, inbox));
}

/// Mail moved into the archive that the server has since said is gone isn't put back: it would
/// come back here although the server no longer has it (#1834 review).
#[test]
fn a_move_into_the_archive_of_mail_the_server_says_is_gone_isnt_put_back() {
    let (mut mb, owner) = mailbox();
    let archive = mb.add_archive(owner).unwrap();
    let year = archived(&mut mb, archive);
    let (kickoff, _) = on_owners_server(&mut mb, owner);
    mb.move_messages(&[kickoff], year).unwrap();
    Arc::make_mut(mb.messages.get_mut(&kickoff).unwrap()).server.as_mut().unwrap().gone = true;
    assert!(mb.for_disk().message(kickoff).is_none(), "not written back");
    mb.remove_archive(archive).unwrap();
    assert!(mb.message(kickoff).is_none(), "not put back");
}
