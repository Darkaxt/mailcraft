// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The check before a folder is deleted for good on an Exchange server (AU3-H7) needs the server's
//! lists to their end (#3189): a folder isn't taken for gone, nor deleted, where there may be more than
//! was read, or where a folder of the list lies in one that the list doesn't have. In the mailbox and in
//! its online archive, against the strict stand-in as each kind of server. Every name and id is invented.

use mailcraft_model::sync::{ChangeOutcome, EwsMailRequest, GraphFolder};

use crate::delete_check_tests::{Heavy, Made, add, asked, delete, entry, on_each_server, request, run_of, standin_in, still_there, unchecked};
use crate::hierarchy::hierarchy_tests::{Flagged, UNSAID};
use crate::items_tests::ItemFlags;
use crate::standin::{StandIn, State, error_message};
use crate::*;

/// A folder and a message that the owner isn't shown, as an answer names them.
const FOLDER: &str = "<t:Folder><t:FolderId Id=\"NEW\"/><t:DisplayName>Made on the phone</t:DisplayName></t:Folder>";
const MESSAGE: &str = "<t:Message><t:ItemId Id=\"NEW\"/></t:Message>";
/// How an answer says that it was done, and that it was stopped before its end.
pub(crate) const SUCCESS: &str = "ResponseClass=\"Success\"><m:ResponseCode>NoError<";
pub(crate) const WARNING: &str = "ResponseClass=\"Warning\"><m:ResponseCode>ErrorBatchProcessingStopped<";

/// Deletes the folder for good, in a run that only goes up, on `server`, which has the stand-in of `made`
/// behind it: what becomes of the deletion, and whether the stand-in still has the folder.
fn deleted_on(server: &impl HttpExchange, archive: bool, (standin, top, sub, messages): &Made) -> (ChangeOutcome, bool) {
    let changes = vec![delete(top, &[top, sub], messages)];
    let mut result = run_of(server, &EwsMailRequest { archive, push_only: true, ..request(changes) });
    let outcome = result.changes.remove(0).outcome;
    assert_eq!(standin.state().deletes.len(), usize::from(matches!(outcome, ChangeOutcome::Done { .. })), "{outcome:?}");
    (outcome, still_there(standin, top))
}

/// What [`deleted_on`] says of a folder that was deleted.
fn done() -> (ChangeOutcome, bool) {
    (ChangeOutcome::Done { folder: GraphFolder::default() }, false)
}

/// The server `.0`, with its answers to the operation `.1` as `.2` makes them.
pub(crate) struct Rewritten<'a, E>(pub(crate) &'a E, pub(crate) &'a str, pub(crate) &'a dyn Fn(&str) -> String);

impl<E: HttpExchange> HttpExchange for Rewritten<'_, E> {
    async fn exchange(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let reply = self.0.exchange(request).await?;
        let text = String::from_utf8_lossy(reply.body()).into_owned();
        let of_it = text.contains(&format!("<m:{}Response", self.1)) && text.contains("<m:Changes>");
        Ok(if of_it { HttpResponse::new(reply.status(), self.2(&text).into_bytes()) } else { reply })
    }
}

/// The answer `text`, with `changes` for all that it brings.
fn bringing(text: &str, changes: &str) -> String {
    let (before, rest) = text.split_once("<m:Changes>").unwrap();
    let (_, after) = rest.split_once("</m:Changes>").unwrap();
    format!("{before}<m:Changes>{changes}</m:Changes>{after}")
}

/// A folder is gone when the server said that its folder list ended and the folder isn't in it. Where
/// the server never says that, the folder may be in what it left out: its deletion was dropped as done,
/// without a word (Martin's review of #3188). Now it is refused, and that ends it: a folder that really
/// is gone doesn't come back, and isn't asked about again (`ews_up_tests.rs` in the engine). Nor is a
/// list with no mail folder in it at all a whole one, whatever it says, nor one without the folder that
/// names a folder lying in it.
#[test]
fn a_folder_is_gone_only_from_a_list_that_is_said_to_end() {
    type Listed = fn(&str, &str) -> String;
    let as_it_is: Listed = |text, _| text.to_owned();
    let without: Listed = |text, top| text.split("<t:Create>").filter(|f| !f.contains(&entry(top))).collect::<Vec<_>>().join("<t:Create>");
    let nothing: Listed = |text, _| bringing(text, "");
    let calendar: Listed = |text, _| {
        let calendar = "<t:CalendarFolder><t:FolderId Id=\"C\"/><t:ParentFolderId Id=\"Root\"/></t:CalendarFolder>";
        bringing(text, &format!("<t:Create>{calendar}</t:Create>"))
    };
    let calendar_in_it: Listed = |text, top| {
        let calendar = format!("<t:CalendarFolder><t:FolderId Id=\"C\"/><t:ParentFolderId Id=\"{top}\"/></t:CalendarFolder>");
        bringing(text, &format!("<t:Create>{FOLDER}</t:Create><t:Create>{calendar}</t:Create>"))
    };
    let cases = [
        ("gone", "true", true, as_it_is, ChangeOutcome::Gone),
        ("gone", UNSAID, true, as_it_is, unchecked()),
        ("left out", UNSAID, false, without, unchecked()),
        ("no folder at all", UNSAID, false, nothing, unchecked()),
        ("no folder at all", "true", false, nothing, unchecked()),
        ("no mail folder", "true", false, calendar, unchecked()),
        ("left out, with the folder in it listed", "true", false, without, unchecked()),
        ("left out, with a calendar in it listed", "true", false, calendar_in_it, unchecked()),
    ];
    for (case, flag, gone, listed, outcome) in cases {
        for (server, archive, made) in on_each_server(standin_in) {
            if gone {
                assert!(made.0.state().delete_folder(&made.1));
            }
            let flags = [flag];
            let list = Flagged::new(&made.0, &flags);
            let got = deleted_on(&Rewritten(&list, "SyncFolderHierarchy", &|text| listed(text, &made.1)), archive, &made);
            assert_eq!(got, (outcome.clone(), !gone), "{server}, {case}, {flag:?}");
        }
    }
}

/// An answer, of either list, with something in it that its reader passes over may name a folder or a
/// message the owner wasn't shown: the folder is kept (#3189). It was deleted. So may what an answer of
/// the class `Warning` left out: its request wasn't carried through to its end. A run's read passes over
/// it as before, so the folder is in the list that a run that reads then reads afresh, and that list takes
/// away nothing it doesn't have (`hierarchy_tests.rs`).
#[test]
fn an_answer_with_something_passed_over_keeps_the_folder() {
    let lists =
        [("SyncFolderHierarchy", FOLDER, "FolderId", "IncludesLastFolderInRange"), ("SyncFolderItems", MESSAGE, "ItemId", "IncludesLastItemInRange")];
    for (op, what, id, flag) in lists {
        let other = "xmlns:o=\"urn:example:other\"";
        let cases = [
            ("a kind of change it doesn't know", "<m:Changes>", format!("<m:Changes><t:Restore>{what}</t:Restore>")),
            ("a change of another namespace", "<m:Changes>", format!("<m:Changes><o:Create {other}>{what}</o:Create>")),
            ("two in one change", "</t:Create>", format!("{what}</t:Create>")),
            ("one beside the id of one deleted", "</m:Changes>", format!("<t:Delete><t:{id} Id=\"GONE\"/>{what}</t:Delete></m:Changes>")),
            ("changes twice", "</m:Changes>", format!("</m:Changes><m:Changes><t:Create>{what}</t:Create></m:Changes>")),
            ("changes of another namespace", "<m:Changes>", format!("<o:Changes {other}><t:Create>{what}</t:Create></o:Changes><m:Changes>")),
            ("the last-page flag twice", "<m:Changes>", format!("<m:{flag}>false</m:{flag}><m:Changes>")),
            ("a warning", SUCCESS, WARNING.to_owned()),
        ];
        for (case, from, to) in &cases {
            for (server, archive, made) in on_each_server(standin_in) {
                let got = deleted_on(&Rewritten(&made.0, op, &|text| text.replacen(from, to, 1)), archive, &made);
                assert_eq!(got, (unchecked(), true), "{server}, {op}, {case}");
            }
            let (standin, top, sub, messages) = standin_in(false);
            let result = run_of(&Rewritten(&standin, op, &|text| text.replacen(from, to, 1)), &request(vec![delete(&top, &[&top, &sub], &messages)]));
            let (whole, folders) = (op != "SyncFolderHierarchy", result.folders.unwrap());
            assert!(folders.afresh && folders.unreadable_anywhere != whole && folders.changed.iter().any(|f| f.id == top), "{op}, {case}");
            assert!(result.errors.is_empty() && !result.pages.is_empty(), "{op}, {case}: {:?}", result.errors);
        }
    }
}

/// An answer too heavy to read had something in it. When the smaller pages asked for after it bring
/// nothing, or only say that an item is gone, their end is no end of the folder, said or not, and the
/// folder is kept (#3189). When they bring it, it is.
#[test]
fn nothing_after_a_page_too_heavy_to_read_keeps_the_folder() {
    let gone = "<t:Delete><t:ItemId Id=\"GONE\"/></t:Delete>";
    for (more, last, changes) in [(Some("false"), Some("true"), ""), (None, None, ""), (Some("false"), Some("true"), gone)] {
        for (server, archive, made) in on_each_server(standin_in) {
            let heavy = Heavy(&made.0);
            let only = |text: &str| bringing(text, changes);
            let got = deleted_on(&ItemFlags(&Rewritten(&heavy, "SyncFolderItems", &only), more, last), archive, &made);
            assert_eq!(got, (unchecked(), true), "{server}, {last:?}, {changes}");
            assert_eq!(deleted_on(&ItemFlags(&heavy, more, last), archive, &made), done(), "{server}, {last:?}");
        }
    }
}

/// The answer `text` without the entries of the folders `hidden`.
fn without(text: &str, hidden: &[String]) -> String {
    hidden.iter().fold(text.to_owned(), |text, id| {
        let Some(at) = text.find(&entry(id)) else { return text };
        let (from, to) = (text[..at].rfind("<t:Create>").unwrap(), text[at..].find("</t:Create>").unwrap());
        format!("{}{}", &text[..from], &text[at + to + "</t:Create>".len()..])
    })
}

/// Makes `deep` folders in one another, the first in `parent`, for the list to leave out, and in the last
/// of them a mail folder that it has, with a message the owner isn't shown; the ids of those left out.
fn hide(s: &mut State, parent: &str, deep: usize) -> Vec<String> {
    let mut hidden: Vec<String> = Vec::new();
    for _ in 0..deep {
        let made = add(s, "Hidden", "IPF.Note", hidden.last().map_or(parent, String::as_str));
        hidden.push(made);
    }
    let listed = add(s, "Listed", "IPF.Note", hidden.last().map_or(parent, String::as_str));
    s.deliver(&listed, "Never shown there", false);
    hidden
}

/// The folder that the folder `id` lies in.
fn place_of(s: &State, id: &str) -> String {
    s.folders.iter().find(|f| f.id == id).map(|f| f.parent.clone()).unwrap()
}

/// Whether the request `body` asks where folders lie.
fn asks_places(body: &str) -> bool {
    body.contains("<m:GetFolder>") && body.contains("folder:ParentFolderId")
}

/// The requests of `standin` that ask where folders lie.
fn places_asked(standin: &StandIn) -> Vec<String> {
    standin.state().requests.iter().map(|r| r.body.clone()).filter(|body| asks_places(body)).collect()
}

/// The server `.0`, with its answers that say where folders lie as `.1` makes them.
struct Places<'a, E>(&'a E, &'a dyn Fn(&str) -> String);

impl<E: HttpExchange> HttpExchange for Places<'_, E> {
    async fn exchange(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let reply = self.0.exchange(request).await?;
        let of_it = asks_places(&String::from_utf8_lossy(request.body()));
        Ok(if of_it { HttpResponse::new(200, self.1(&String::from_utf8_lossy(reply.body())).into_bytes()) } else { reply })
    }
}

/// The answer `text`, where the last folder asked for isn't found.
fn last_not_found(text: &str) -> String {
    let (before, rest) = text.rsplit_once("<m:GetFolderResponseMessage ").unwrap();
    let (_, after) = rest.split_once("</m:GetFolderResponseMessage>").unwrap();
    format!("{before}{}{after}", error_message("GetFolder", "ErrorFolderNotFound"))
}

/// A list that leaves the folder to delete out may leave out one in it too, and have a folder in that one.
/// The folder isn't gone then, though the list doesn't name it (CodeRabbit on #3241): its deletion was dropped
/// as done, without a word. So the server is asked where those lie that the list doesn't have, the top of the
/// mail always among them. Where it doesn't say, the deletion is refused, as one of them may lie in the folder.
/// Else a folder that is gone is gone.
#[test]
fn a_folder_the_list_leaves_out_isnt_gone_while_one_it_names_may_lie_in_it() {
    // Makes folders, given the one to delete, the one in it and the one it lies in: those the list leaves out too.
    type Now = fn(&mut State, [&str; 3]) -> Vec<String>;
    // What the server says of where they lie, given what it would say and the last of them.
    type Says = fn(&str, &str) -> String;
    let none: Now = |_, _| Vec::new();
    let elsewhere: Now = |s, [.., beside]| hide(s, beside, 1);
    let as_it_is: Says = |text, _| text.to_owned();
    let cases: [(&str, bool, Now, Says, ChangeOutcome, usize); 10] = [
        ("one in it", false, |s, [top, ..]| hide(s, top, 1), as_it_is, unchecked(), 1),
        ("one in it, two deep", false, |s, [top, ..]| hide(s, top, 2), as_it_is, unchecked(), 2),
        ("one in the one in it", false, |s, [_, sub, _]| hide(s, sub, 1), as_it_is, unchecked(), 2),
        ("one that it doesn't place", false, |s, [top, ..]| hide(s, top, 1), |text, last| text.replace(last, "OTHER"), unchecked(), 1),
        ("gone, and one elsewhere that it doesn't place", true, elsewhere, |text, last| text.replace(last, "OTHER"), unchecked(), 1),
        ("gone, and no answer", true, none, |_, _| "<oops/>".to_owned(), unchecked(), 1),
        ("gone, and one elsewhere", true, elsewhere, as_it_is, ChangeOutcome::Gone, 1),
        ("gone, and one elsewhere, two deep", true, |s, [.., beside]| hide(s, beside, 2), as_it_is, ChangeOutcome::Gone, 2),
        ("gone", true, none, as_it_is, ChangeOutcome::Gone, 1),
        // (It is asked for by its name too.)
        ("gone, and the top isn't found by its id", true, none, |text, _| last_not_found(text), ChangeOutcome::Gone, 1),
    ];
    let mut wrong = Vec::new();
    for (case, gone, now, says, outcome, asked) in cases {
        for (server, archive, made) in on_each_server(standin_in) {
            let hidden = {
                let mut s = made.0.state();
                let beside = place_of(&s, &made.1);
                let hidden = now(&mut s, [&made.1, &made.2, &beside]);
                assert!(!gone || s.delete_folder(&made.1));
                hidden
            };
            let left_out = [&hidden[..], &[made.1.clone(), made.2.clone()]].concat();
            let list = Rewritten(&made.0, "SyncFolderHierarchy", &|text| without(text, &left_out));
            let places = |text: &str| says(text, hidden.last().map_or("", String::as_str));
            let got = deleted_on(&Places(&list, &places), archive, &made);
            let places = places_asked(&made.0).len();
            if (&got, places) != (&(outcome.clone(), !gone), asked) {
                wrong.push(format!("{server}, {case}: {got:?}, asked {places} times"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    // Nor is it gone when the list has it as one that can't be read, or may, or has one in it that isn't a mail
    // folder, or one whose place it doesn't say.
    for (own, place, asked) in [("top", "beside", 0), ("", "beside", 0), ("C", "top", 1), ("C", "", 0)] {
        for (server, archive, made) in on_each_server(standin_in) {
            let beside = place_of(&made.0.state(), &made.1);
            assert!(made.0.state().delete_folder(&made.1));
            let id = |of: &str| if of == "top" { made.1.clone() } else { of.replace("beside", &beside) };
            let kind = if own == "C" { "CalendarFolder" } else { "Folder" };
            let entry = format!("<t:{kind}><t:FolderId Id=\"{}\"/><t:ParentFolderId Id=\"{}\"/></t:{kind}>", id(own), id(place));
            let more = |text: &str| text.replacen("<m:Changes>", &format!("<m:Changes><t:Create>{entry}</t:Create>"), 1);
            let got = deleted_on(&Rewritten(&made.0, "SyncFolderHierarchy", &more), archive, &made);
            assert_eq!((got, places_asked(&made.0).len()), ((unchecked(), false), asked), "{server}, {entry}");
        }
    }
}
