// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A draft sent from here that left Drafts on the server, until Sent Items lists it (#1175; the
//! fork, #134, #143): what it waits for, and how long.

use std::collections::HashSet;
use std::sync::Arc;

use mailcraft_model::time::Timestamp;
use mailcraft_model::{FolderKind, Id, Mailbox, Message};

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
