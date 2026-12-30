// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The reader of `SyncFolderItems`' answer, over answers made by hand: which changes make a page
//! and which make it no page (#252, E6). A page is whole or it is an error; what an item lacks is
//! read as nothing said. And the flag that says a page is the last (#3141), in an answer and in a
//! run.

use crate::standin::{AUTHORIZATION, response};
use crate::standin_mail::ok_message;
use crate::*;

fn page(changes: &str, max: u32) -> Result<ItemsPage, Error> {
    page_with(Some("true"), changes, max)
}

/// An answer whose `IncludesLastItemInRange` says `flag` (`None`: it has no such element).
fn page_with(flag: Option<&str>, changes: &str, max: u32) -> Result<ItemsPage, Error> {
    let flag = flag.map(last_item).unwrap_or_default();
    let inner = format!("<m:SyncState>S-NEW</m:SyncState>{flag}<m:Changes>{changes}</m:Changes>");
    let body = response("SyncFolderItems", &ok_message("SyncFolderItems", &inner));
    let reply = Reply::parse(body.as_bytes()).unwrap();
    SyncFolderItems::new("FOLDER", "S-OLD", max, Shape::Full).answer(&reply)
}

fn last_item(flag: &str) -> String {
    format!("<m:IncludesLastItemInRange>{flag}</m:IncludesLastItemInRange>")
}

fn bare(id: &str) -> String {
    format!("<t:Message><t:ItemId Id=\"{id}\" ChangeKey=\"CK\"/></t:Message>")
}

#[test]
fn more_changes_than_were_asked_for_are_taken_in_when_every_one_is_readable() {
    let changes: String = (0..50).map(|n| format!("<t:Create>{}</t:Create>", bare(&format!("ID{n}")))).collect();
    let got = page(&changes, 5).unwrap();
    assert_eq!((got.messages.len(), got.state.as_str(), got.last), (50, "S-NEW", true));
}

#[test]
fn a_change_with_no_usable_id_or_item_makes_the_page_no_page() {
    let long = "x".repeat(2_000);
    let bad: Vec<(&str, String)> = vec![
        ("a delete with no id", "<t:Delete><t:ItemId ChangeKey=\"CK\"/></t:Delete>".into()),
        ("a delete with an empty id", "<t:Delete><t:ItemId Id=\"\"/></t:Delete>".into()),
        ("a delete with a long id", format!("<t:Delete><t:ItemId Id=\"{long}\"/></t:Delete>")),
        ("a delete with a control character in the id", "<t:Delete><t:ItemId Id=\"A&#9;B\"/></t:Delete>".into()),
        ("a delete with no item", "<t:Delete/>".into()),
        ("a read-state change with a long id", format!("<t:ReadFlagChange><t:ItemId Id=\"{long}\"/><t:IsRead>true</t:IsRead></t:ReadFlagChange>")),
        ("a read-state change with no id", "<t:ReadFlagChange><t:IsRead>true</t:IsRead></t:ReadFlagChange>".into()),
        ("a create with nothing in it", "<t:Create/>".into()),
        ("a create with an item that has no id", "<t:Create><t:Message><t:Subject>Hello</t:Subject></t:Message></t:Create>".into()),
        ("an update with a long id", format!("<t:Update>{}</t:Update>", bare(&long))),
        ("an update with an empty id", format!("<t:Update>{}</t:Update>", bare(""))),
    ];
    for (what, change) in bad {
        // Alone, and after changes that are fine: either way nothing of the page is handed on.
        assert_eq!(page(&change, 10).unwrap_err(), Error::Unreadable, "{what}");
        let after = format!("<t:Create>{}</t:Create>{change}", bare("ID1"));
        assert_eq!(page(&after, 10).unwrap_err(), Error::Unreadable, "{what}, after a good one");
    }
    // A delete with a good id is a removal.
    let good = page("<t:Delete><t:ItemId Id=\"ID9\" ChangeKey=\"CK\"/></t:Delete>", 10).unwrap();
    assert_eq!(good.removed, ["ID9"]);
}

#[test]
fn a_page_larger_than_the_model_takes_in_is_no_page() {
    let changes: String =
        (0..mailcraft_model::sync::MAX_EWS_PAGE_MESSAGES + 1).map(|n| format!("<t:Create>{}</t:Create>", bare(&format!("ID{n}")))).collect();
    assert_eq!(page(&changes, 512).unwrap_err(), Error::Unreadable);
}

/// The server `.0`, beginning each list again from its start, whatever state it is asked from.
pub(crate) struct StartsOver<'a, E>(pub(crate) &'a E);

impl<E: HttpExchange> HttpExchange for StartsOver<'_, E> {
    async fn exchange(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let body = String::from_utf8_lossy(request.body()).into_owned();
        let without = match (body.find("<m:SyncState>"), body.split_once("</m:SyncState>")) {
            (Some(at), Some((_, after))) => format!("{}{after}", &body[..at]),
            _ => body,
        };
        self.0.exchange(&HttpRequest::soap(URL, &Secret::new(AUTHORIZATION), without).unwrap()).await
    }
}

const URL: &str = "https://mail.example.org/EWS/Exchange.asmx";

/// The server `.0`, with the last-page flag of a folder's items written otherwise, as a server that
/// speaks EWS other than Exchange may write it: `.1` for `false` and `.2` for `true` (`None`: the
/// answer has no such element).
pub(crate) struct ItemFlags<'a, E>(pub(crate) &'a E, pub(crate) Option<&'a str>, pub(crate) Option<&'a str>);

impl<E: HttpExchange> HttpExchange for ItemFlags<'_, E> {
    async fn exchange(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let reply = self.0.exchange(request).await?;
        let text = String::from_utf8_lossy(reply.body()).into_owned();
        let (from, to) = if text.contains(&last_item("false")) { ("false", self.1) } else { ("true", self.2) };
        let text = text.replace(&last_item(from), &to.map(last_item).unwrap_or_default());
        Ok(HttpResponse::new(reply.status(), text.into_bytes()))
    }
}
