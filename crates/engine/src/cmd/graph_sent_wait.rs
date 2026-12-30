// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A draft sent from here that left Drafts on the server, until Sent Items lists it (#1175; the
//! fork, #134, #143): what it waits for, and how long. And what is known here of its sending
//! ([`ServerMessage::sent_draft`], [`ServerMessage::filing`]) on every way it can take until then: said
//! to be gone ([`not_there`]), told of anew by the server ([`carry`]), come down again beside what was
//! kept of it ([`known_as_sent`]), or listed as a message of its own ([`filed_meanwhile`]).

use std::collections::HashSet;
use std::sync::Arc;

use mailcraft_model::sync::{GraphMessage, SentDraft, ServerMessage, merge_categories};
use mailcraft_model::time::Timestamp;
use mailcraft_model::{AccountKind, FolderKind, Id, Mailbox, Message};

/// How long after a draft sent here left Drafts it stays without Sent Items listing it, in seconds.
pub(super) const SENT_LISTED_WITHIN: i64 = 15 * 60;

/// The Message-ID Sent Items is to list `m` by, a draft sent here, if the server gave it one, and
/// when it left Drafts (#1175), or was first missing there (the fork, #143).
pub(super) fn awaited(m: &Message) -> Option<(Option<&String>, Timestamp)> {
    let filing = m.server.as_ref()?.filing.as_deref()?;
    Some((Some(&filing.message_id).filter(|id| !id.is_empty()), filing.left.or(filing.missing)?))
}

/// The drafts sent here that left Drafts there a short while ago and that Sent Items may be yet to
/// list (#1175): still gone, but not removed. Not one beside its copy in Sent Items, nor one beside
/// another that waits by the same Message-ID (they can't be told from each other). A clock set back
/// ends it. (The fork, #143: also one moved here since it was sent, for what was changed of it. That
/// one waits also without a Message-ID, for the id it had: listed under a new one, that is a message
/// of its own, and this one goes when its time is up. Its copy is looked for in Sent Items alone: mail
/// to oneself has the same Message-ID in the Inbox.)
pub(super) fn awaiting_sent_items(mb: &Mailbox, account: Id, now: Timestamp) -> HashSet<Id> {
    let sent = mb.folder_of_kind(account, FolderKind::Sent);
    let here = || mb.messages.values().filter(|m| m.account == account && m.server.is_some());
    let waits = |m: &&Arc<Message>| {
        let Some((id, left)) = awaited(m) else { return false };
        let in_sent = |o: &Message| Some(o.folder) == sent;
        let alone = match id {
            Some(id) => {
                let twin = |o: &Arc<Message>| {
                    o.id != m.id && ((in_sent(o) && o.message_id == *id) || awaited(o).is_some_and(|(other, _)| other == Some(id)))
                };
                !here().any(twin)
            }
            None => !in_sent(m),
        };
        (0..SENT_LISTED_WITHIN).contains(&now.saturating_sub(left)) && alone
    };
    here().filter(waits).map(|m| m.id).collect()
}

/// (The fork, #143, #152.) The server hasn't the message where it was, by a listing afresh or by its
/// answer to a change: gone. Of a draft sent from here that says no more than that it wasn't there, so
/// since when is kept, for as long as it is gone.
pub(super) fn not_there(server: &mut ServerMessage, now: Timestamp) {
    if !server.sent_draft.is_no() {
        let filing = server.filing.get_or_insert_default();
        if filing.left.is_none() {
            filing.missing.get_or_insert(now);
        }
    }
    server.gone = true;
}

/// (The fork, #134, #145.) What was known of the sending of a server's draft, `last`, goes on being
/// known by what the server says of it `now`, for as long as it is a draft sent (`still`): the server
/// has it in Drafts, and it is no draft here. It is there, so not missing.
pub(super) fn carry(last: &ServerMessage, now: &mut ServerMessage, still: bool) {
    let still = still && !last.sent_draft.is_no();
    now.sent_draft = if still { last.sent_draft } else { SentDraft::No };
    now.filing = last.filing.clone().filter(|_| still);
    if let Some(filing) = now.filing.as_mut() {
        filing.missing = None;
    }
}

/// (The fork, #151.) `id` came down again while the delete of what was `kept` of it waited, and the
/// delete was refused: the same draft in Drafts there, it is the one sent from here. Its marks and its
/// place are as they are now, and one its owner wrote in or sent since is what that made of it.
pub(super) fn known_as_sent(mb: &mut Mailbox, id: Id, kept: Option<&Message>, there: Option<&GraphMessage>) {
    let Some(last) = kept.and_then(|m| m.server.as_ref()).filter(|s| !s.sent_draft.is_no()) else { return };
    let Some(m) = mb.message(id) else { return };
    let drafts =
        |s: &ServerMessage| mb.folder_by_server(m.account, &s.folder).and_then(|f| mb.folder(f)).is_some_and(|f| f.kind == FolderKind::Drafts);
    let same = |s: &ServerMessage| s.id == last.id && s.sent_draft.is_no() && drafts(s);
    let untouched = m.server_draft.is_none() && !m.sending && m.held.is_empty();
    if !untouched || !m.server.as_ref().is_some_and(same) || there.is_some_and(|t| t.server.id == last.id && !drafts(&t.server)) {
        return;
    }
    if let Ok(m) = mb.message_mut(id) {
        m.no_longer_draft();
        if let Some(server) = m.server.as_mut() {
            carry(last, server, true);
        }
    }
}

/// (The fork, #153.) Every folder was read. A draft sent from here that is gone, and that Sent Items
/// listed under a new id before it was known to have left Drafts, came down as a message of its own:
/// it is this one, which takes its place with what was changed of either. Only where the two can't be
/// others: one copy by that Message-ID in Sent Items, and one draft that waits by it. How many.
pub(super) fn filed_meanwhile(mb: &mut Mailbox, account: Id) -> usize {
    let Some(sent) = mb.folder_of_kind(account, FolderKind::Sent) else { return 0 };
    let Some(there) = mb.folder(sent).and_then(|f| f.server.as_ref()).map(|s| s.id.clone()) else { return 0 };
    let here = || mb.messages.values().filter(|m| m.account == account);
    let copy_of = |m: &Arc<Message>| {
        let gone = m.server.as_ref().is_some_and(|s| s.gone && !s.sent_draft.is_no());
        let id = awaited(m).filter(|_| gone)?.0?;
        if here().any(|o| o.id != m.id && awaited(o).is_some_and(|(other, _)| other == Some(id))) {
            return None;
        }
        let mut copies = here().filter(|o| o.id != m.id && o.folder == sent && o.message_id == *id);
        let copy = copies.next().filter(|o| o.server.as_ref().is_some_and(|s| !s.gone && s.folder == there))?;
        copies.next().is_none().then(|| (m.id, copy.clone()))
    };
    let found: Vec<(Id, Arc<Message>)> = here().filter_map(copy_of).collect();
    let answers = mb.account(account).is_some_and(|a| a.kind == AccountKind::Microsoft);
    for (id, copy) in &found {
        let Some(server) = copy.server.clone() else { continue };
        let listed = GraphMessage {
            message_id: copy.message_id.clone(),
            subject: copy.subject.clone(),
            from: copy.from.clone(),
            to: copy.to.clone(),
            cc: copy.cc.clone(),
            reply_to: Some(copy.reply_to.clone()),
            sent: copy.date,
            received: copy.received,
            has_attachments: copy.server_attachments,
            draft: Some(false),
            cut: copy.headers_cut,
            categories_cut: copy.categories_cut,
            sealed_listing: copy.sealed_listing,
            server: server.clone(),
            ..Default::default()
        };
        super::graph_down::update(mb, account, *id, sent, &there, &listed, answers);
        if let Ok(m) = mb.message_mut(*id) {
            // (What was changed of the copy, but for what was changed of this one.)
            if m.read == server.read.unwrap_or(false) {
                m.read = copy.read;
            }
            if (m.flag, m.flag_due) == (server.flag, server.flag_due) {
                (m.flag, m.flag_due) = (copy.flag, copy.flag_due);
            }
            if m.importance == server.importance {
                m.importance = copy.importance;
            }
            if copy.categories != server.categories {
                m.categories = merge_categories(&server.categories, &m.categories, &copy.categories);
            }
        }
        let _ = mb.forget_message(copy.id);
    }
    found.len()
}
