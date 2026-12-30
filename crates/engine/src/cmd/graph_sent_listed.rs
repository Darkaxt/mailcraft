// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! (The fork, #153.) What Sent Items lists under a new id, by the Message-ID of a draft sent from here.
//! Once that draft is known to have left Drafts, it is that message. Before that it may be another, the
//! draft still being in a page of Drafts to come: the listing is held back ([`Mailbox::sent_listings`])
//! and is no message meanwhile, so that nothing can be done to it that would be lost as the two become
//! one. It ends as the draft's, as a message of its own, or removed by its server ([`settle`]).

use mailcraft_model::sync::{GraphMessage, MessagePage, SentDraft, SentListing, ServerMessage};
use mailcraft_model::time::Timestamp;
use mailcraft_model::{AccountKind, FolderKind, Id, Mailbox, Message};

use super::graph_down::{Down, ServerIndex, new_message, take_page, update};
use super::graph_sent_wait::{SENT_LISTED_WITHIN, awaited};

/// Whether `m`, a draft sent from here, is known to have left Drafts there. (The fork, #143: one that a
/// listing of Drafts afresh merely hasn't had yet may be in a page to come, under its own id: not
/// before that has ended.)
fn left_drafts(mb: &Mailbox, m: &Message) -> bool {
    let ended =
        |s: &ServerMessage| mb.folder_by_server(m.account, &s.folder).and_then(|f| mb.folder(f)?.server.as_ref()).is_some_and(|f| f.caught_up);
    let not_found = |s: &ServerMessage| s.filing.as_ref().is_some_and(|f| f.not_found);
    awaited(m).is_some() && m.server.as_ref().is_some_and(|s| s.sent_draft == SentDraft::Left || not_found(s) || ended(s))
}

/// The drafts sent from here that left Drafts, wherever in the account they were moved here meanwhile
/// (#143), and that have a Message-ID to be known by in Sent Items. Not what `page` lists under the
/// draft's own id: that is it, whatever else has its Message-ID.
pub(super) fn unlisted(mb: &Mailbox, account: Id, page: &MessagePage) -> Vec<Id> {
    let own = |m: &Message| page.messages.iter().any(|there| m.server.as_ref().is_some_and(|s| s.id == there.server.id));
    mb.messages
        .values()
        .filter(|m| m.account == account && awaited(m).is_some_and(|(id, _)| id.is_some()) && left_drafts(mb, m) && !own(m))
        .map(|m| m.id)
        .collect()
}

/// The one draft sent from here that Sent Items is to list by `message_id`, known to have left Drafts
/// or not. `None` when there are two.
fn sent_by(mb: &Mailbox, account: Id, message_id: &str) -> Option<Id> {
    let known = |s: &ServerMessage| !s.sent_draft.is_no() && s.filing.as_ref().is_some_and(|f| !message_id.is_empty() && f.message_id == message_id);
    let mut drafts = mb.messages.values().filter(|m| m.account == account && m.server.as_ref().is_some_and(known));
    let draft = drafts.next()?.id;
    drafts.next().is_none().then_some(draft)
}

/// Whether `found`, which a search of the server has in Sent Items under an id not known here, may be the
/// copy of the draft sent from here with its Message-ID, for as long as that is awaited: which message it
/// is can't be said yet, so that it is neither opened as that draft nor put beside it (#165, #166, #167).
/// The wait is that of the listing held back, or else of the draft that left Drafts, or else, with neither
/// known here yet, counted from when the server has it sent (whose clock may be ahead).
pub(super) fn awaits_match(mb: &Mailbox, account: Id, found: &GraphMessage, now: Timestamp) -> bool {
    let sent = mb.folder_by_server(account, &found.server.folder).filter(|f| mb.folder(*f).is_some_and(|f| f.kind == FolderKind::Sent));
    let Some(folder) = sent else { return false };
    let message_id = new_message(folder, &found.server.folder, found).message_id;
    let Some(draft) = sent_by(mb, account, &message_id).and_then(|id| mb.message(id)) else { return false };
    let held = mb.sent_listings.iter().find(|held| held.account == account && held.listed.server.id == found.server.id).map(|held| held.since);
    let since = held.or_else(|| awaited(draft).map(|(_, left)| left)).unwrap_or_else(|| found.sent.max(found.received));
    (-SENT_LISTED_WITHIN..SENT_LISTED_WITHIN).contains(&now.saturating_sub(since))
}

/// What `page` says of the listings held back. Those it lists again are held no more, and answered: what
/// it says of them counts now. Any other removed there is gone, and so is one not listed again by a
/// listing afresh. A read state alone is taken in.
pub(super) fn before(mb: &mut Mailbox, account: Id, page: &MessagePage) -> Vec<SentListing> {
    let (again, mut held): (Vec<SentListing>, Vec<SentListing>) = std::mem::take(&mut mb.sent_listings)
        .into_iter()
        .partition(|held| held.account == account && page.messages.iter().any(|there| there.server.id == held.listed.server.id));
    held.retain(|held| {
        let here = held.account == account && held.listed.server.folder == page.folder;
        !(here && (page.afresh || page.removed.contains(&held.listed.server.id)))
    });
    for held in held.iter_mut().filter(|held| held.account == account && held.listed.server.folder == page.folder) {
        if let Some(there) = page.read.iter().find(|there| there.id == held.listed.server.id) {
            held.listed.server.read = Some(there.read);
        }
    }
    mb.sent_listings = held;
    again
}

/// Hold back `there`, which Sent Items lists and which would be `message`, new here, if it may be the
/// one draft sent from here with its Message-ID. Whether it was. Held before (`again`), it waits no
/// longer for that, and keeps what was changed of its categories here.
pub(super) fn hold(mb: &mut Mailbox, account: Id, message: &Message, there: &GraphMessage, again: &[SentListing], down: &mut Down) -> bool {
    if down.as_rows || sent_by(mb, account, &message.message_id).is_none() {
        return false;
    }
    let mut listed = GraphMessage { message_id: message.message_id.clone(), ..there.clone() };
    if let Some(server) = &message.server {
        listed.server.folder.clone_from(&server.folder);
    }
    let was = again.iter().find(|held| held.listed.server.id == there.server.id);
    let categories = was.and_then(|was| was.categories_onto(&listed.server.categories)).filter(|here| *here != listed.server.categories);
    let since = was.map_or_else(|| down.rule_clock().now, |was| was.since);
    // (Listed twice in one page, it is held once.)
    mb.sent_listings.retain(|held| !(held.account == account && held.listed.server.id == there.server.id));
    mb.sent_listings.push(SentListing { account, since, listed, categories });
    down.changed += 1;
    true
}

/// (The fork, #168.) What was changed of the categories of `held` here, on the message it became: what its
/// server said of them stays as it was said, so that the change goes up.
fn categories_here(mb: &mut Mailbox, index: &mut ServerIndex, account: Id, held: &SentListing) {
    let Some(id) = index.find(mb, account, &held.listed.server.id) else { return };
    let Some(categories) = mb.message(id).and_then(|m| held.categories_onto(&m.categories)) else { return };
    if let Ok(m) = mb.message_mut(id) {
        m.categories = categories;
    }
}

/// What becomes of the listings held back, after each page and at the end of a run. The draft left
/// Drafts: it is the message listed, and stays the one it is here, with all that names it. It may still
/// be in Drafts: the listing waits, but no longer than [`SENT_LISTED_WITHIN`]. And a message of its own,
/// as one listed at any other time, when Drafts was read to its end since (`drafts_ended`) and still has
/// the draft, when two listings or two drafts have the Message-ID, or when the draft isn't here any more
/// (deleted, moved to another account, or listed elsewhere). `again`: those the page listed again
/// ([`before`]), which may have become a message by that.
pub(super) fn settle(mb: &mut Mailbox, index: &mut ServerIndex, account: Id, again: &[SentListing], down: &mut Down, drafts_ended: bool) {
    for was in again {
        categories_here(mb, index, account, was);
    }
    if down.as_rows || !mb.sent_listings.iter().any(|held| held.account == account) {
        return;
    }
    let now = down.rule_clock().now;
    let (mine, others): (Vec<SentListing>, Vec<SentListing>) =
        std::mem::take(&mut mb.sent_listings).into_iter().partition(|held| held.account == account);
    mb.sent_listings = others;
    let ids: Vec<String> = mine.iter().map(|held| held.listed.message_id.clone()).collect();
    let answers = mb.account(account).is_some_and(|a| a.kind == AccountKind::Microsoft);
    for held in mine {
        // (Its folder gone, it went with the mail in it.)
        let Some(folder) = mb.folder_by_server(account, &held.listed.server.folder) else { continue };
        let alone = ids.iter().filter(|id| **id == held.listed.message_id).count() == 1;
        // (A message here has its id by now, a copy made here say: this is what the server says of it.)
        let known = index.find(mb, account, &held.listed.server.id).is_some();
        let draft = sent_by(mb, account, &held.listed.message_id).filter(|_| alone && !known);
        let left = draft.and_then(|id| mb.message(id)).is_some_and(|m| left_drafts(mb, m) || (drafts_ended && awaited(m).is_some()));
        let early = (0..SENT_LISTED_WITHIN).contains(&now.saturating_sub(held.since));
        match draft {
            Some(draft) if left => {
                index.note(mb, account, &held.listed.server.id, draft);
                update(mb, account, draft, folder, &held.listed.server.folder, &held.listed, answers);
                down.changed += 1;
            }
            Some(_) if early && !drafts_ended => {
                mb.sent_listings.push(held);
                continue;
            }
            _ => {
                let page = MessagePage { folder: held.listed.server.folder.clone(), messages: vec![held.listed.clone()], ..Default::default() };
                down.as_rows = true;
                take_page(mb, index, account, &page, down);
                down.as_rows = false;
            }
        }
        categories_here(mb, index, account, &held);
    }
}
