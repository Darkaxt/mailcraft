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

use crate::Session;

use super::graph_down::{Down, ServerIndex, new_message, take_page, update};
use super::graph_sent_wait::{SENT_LISTED_WITHIN, awaited, not_there};

/// Whether `m`, a draft sent from here, is known to have left Drafts there. (The fork, #143: one that a
/// listing of Drafts afresh merely hasn't had yet may be in a page to come, under its own id: not
/// before that has ended.)
fn left_drafts(mb: &Mailbox, m: &Message) -> bool {
    let ended =
        |s: &ServerMessage| mb.folder_by_server(m.account, &s.folder).and_then(|f| mb.folder(f)?.server.as_ref()).is_some_and(|f| f.caught_up);
    let not_found = |s: &ServerMessage| s.filing.as_ref().is_some_and(|f| f.not_found);
    awaited(m).is_some() && m.server.as_ref().is_some_and(|s| s.sent_draft == SentDraft::Left || not_found(s) || ended(s))
}

/// Whether a listing of Drafts afresh is under way that hasn't had `m`, a draft sent from here, yet: its
/// end tells whether it left, and nothing else is to be made of its Sent Items copy before, however long
/// that takes.
fn being_looked_for(mb: &Mailbox, m: &Message) -> bool {
    let known = |s: &ServerMessage| mb.folder_by_server(m.account, &s.folder).is_some();
    awaited(m).is_some() && m.server.as_ref().is_some_and(known) && !left_drafts(mb, m)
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
/// known here yet, counted from when the server has it sent (whose clock may be ahead). It lasts as long
/// as the draft is looked for ([`being_looked_for`]).
pub(super) fn awaits_match(mb: &Mailbox, account: Id, found: &GraphMessage, now: Timestamp) -> bool {
    let sent = mb.folder_by_server(account, &found.server.folder).filter(|f| mb.folder(*f).is_some_and(|f| f.kind == FolderKind::Sent));
    let Some(folder) = sent else { return false };
    let message_id = new_message(folder, &found.server.folder, found).message_id;
    let Some(draft) = sent_by(mb, account, &message_id).and_then(|id| mb.message(id)) else { return false };
    if being_looked_for(mb, draft) {
        return true;
    }
    let held = mb.sent_listings.iter().find(|held| held.account == account && held.listed.server.id == found.server.id).map(|held| held.since);
    let since = held.or_else(|| awaited(draft).map(|(_, left)| left)).unwrap_or_else(|| found.sent.max(found.received));
    (-SENT_LISTED_WITHIN..SENT_LISTED_WITHIN).contains(&now.saturating_sub(since))
}

/// What `page` says of the listings held back. Those it lists again are held no more, and answered: what
/// it says of them counts now. Any other removed there is gone. One that a listing afresh begins without
/// is so only once that has ended without it, however often it is begun: until then it may be in a page
/// to come (#168). A read state alone is taken in.
pub(super) fn before(mb: &mut Mailbox, account: Id, page: &MessagePage) -> Vec<SentListing> {
    let (again, mut held): (Vec<SentListing>, Vec<SentListing>) = std::mem::take(&mut mb.sent_listings)
        .into_iter()
        .partition(|held| held.account == account && page.messages.iter().any(|there| there.server.id == held.listed.server.id));
    held.retain_mut(|held| {
        if held.account != account || held.listed.server.folder != page.folder {
            return true;
        }
        if let Some(there) = page.read.iter().find(|there| there.id == held.listed.server.id) {
            held.listed.server.read = Some(there.read);
        }
        held.unseen |= page.afresh;
        !(page.removed.contains(&held.listed.server.id) || (held.unseen && page.caught_up))
    });
    mb.sent_listings = held;
    again
}

/// Hold back `there`, which Sent Items lists and which would be `message`, new here, if it may be the
/// one draft sent from here with its Message-ID. Whether it was. Held before (`again`), it waits no
/// longer for that.
pub(super) fn hold(mb: &mut Mailbox, account: Id, message: &Message, there: &GraphMessage, again: &[SentListing], down: &mut Down) -> bool {
    if down.as_rows || sent_by(mb, account, &message.message_id).is_none() {
        return false;
    }
    let mut listed = GraphMessage { message_id: message.message_id.clone(), ..there.clone() };
    if let Some(server) = &message.server {
        listed.server.folder.clone_from(&server.folder);
    }
    let since = again.iter().find(|held| held.listed.server.id == there.server.id).map_or_else(|| down.rule_clock().now, |was| was.since);
    // (Listed twice in one page, it is held once.)
    mb.sent_listings.retain(|held| !(held.account == account && held.listed.server.id == there.server.id));
    mb.sent_listings.push(SentListing { account, since, listed, unseen: false });
    down.changed += 1;
    true
}

/// (#168.) `account` stops being a Microsoft account: no run of it, or of a shared mailbox opened through
/// it, comes any more to tell what is held back, so that it is told by what is known now. Nor to fetch a
/// message, theirs or one moved away from them, anew: what is whole here stays so (#182).
pub(super) fn settle_before_leaving(s: &mut Session, account: Id) {
    let accounts = s.mailbox.read_through(account);
    let mut index = std::mem::take(&mut s.graph_index);
    for &account in &accounts {
        for held in s.mailbox.sent_listings.iter_mut().filter(|held| held.account == account) {
            held.since = Timestamp::MIN;
        }
        settle(&mut s.mailbox, &mut index, account, &mut Down::default(), false);
    }
    s.graph_index = index;
    let theirs = |m: &Message| accounts.contains(&m.account) || m.moving_out.as_ref().is_some_and(|out| accounts.contains(&out.account));
    let waiting: Vec<Id> = s.mailbox.messages.values().filter(|m| (m.stale || m.whole_here) && theirs(m)).map(|m| m.id).collect();
    for id in waiting {
        if let Ok(m) = s.mailbox.message_mut(id) {
            m.stays_as_here();
        }
    }
}

/// What becomes of the listings held back, after each page and at the end of a run. The draft left
/// Drafts: it is the message listed, and stays the one it is here, with all that names it. It may still
/// be in Drafts: the listing waits, but no longer than [`SENT_LISTED_WITHIN`], or until a listing of
/// Drafts afresh that is under way has ended ([`being_looked_for`]). And a message of its own,
/// as one listed at any other time, when Drafts was read to its end since (`drafts_ended`) and still has
/// the draft, when two listings or two drafts have the Message-ID, or when the draft isn't here any more
/// (deleted, moved to another account, or listed elsewhere). One that a listing afresh hasn't had yet
/// becomes neither ([`before`]) but past its time, when it is a message that listing is to find there
/// still, as all that were in the folder are: gone if it doesn't, and what is changed of it meanwhile kept.
pub(super) fn settle(mb: &mut Mailbox, index: &mut ServerIndex, account: Id, down: &mut Down, drafts_ended: bool) {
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
        let early = held.waits(now);
        if held.unseen && early {
            mb.sent_listings.push(held);
            continue;
        }
        let unseen = held.unseen.then(|| held.listed.server.id.clone());
        let alone = ids.iter().filter(|id| **id == held.listed.message_id).count() == 1;
        // (A message here has its id by now, a copy made here say: this is what the server says of it.)
        let known = index.find(mb, account, &held.listed.server.id).is_some();
        let draft = sent_by(mb, account, &held.listed.message_id).filter(|_| alone && !known);
        let sent = draft.and_then(|id| mb.message(id));
        let left = sent.is_some_and(|m| left_drafts(mb, m) || (drafts_ended && awaited(m).is_some()));
        // (No run comes any more to end that listing: [`settle_before_leaving`].)
        let looked_for = held.since != Timestamp::MIN && sent.is_some_and(|m| being_looked_for(mb, m));
        match draft {
            Some(draft) if left => {
                index.note(mb, account, &held.listed.server.id, draft);
                update(mb, account, draft, folder, &held.listed.server.folder, &held.listed, answers);
                down.changed += 1;
            }
            Some(_) if (early || looked_for) && !drafts_ended => mb.sent_listings.push(held),
            _ => {
                let page = MessagePage { folder: held.listed.server.folder.clone(), messages: vec![held.listed], ..Default::default() };
                down.as_rows = true;
                take_page(mb, index, account, &page, down);
                down.as_rows = false;
            }
        }
        if let Some(id) = unseen.and_then(|id| index.find(mb, account, &id))
            && let Ok(m) = mb.message_mut(id)
            && let Some(server) = m.server.as_mut()
        {
            not_there(server, now);
        }
    }
}
