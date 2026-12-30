// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What is known of a draft sent from here until its server lists it in Sent Items.

use mailcraft_time::Timestamp;
use serde::{Deserialize, Serialize};

use super::{GraphMessage, is_false, lenient, same_category};
use crate::{Id, Mailbox, Message, ModelError};

/// (The fork, #134.) What is known here of the sending of a server's draft
/// ([`super::ServerMessage::sent_draft`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SentDraft {
    /// Not sent from here, or listed outside Drafts since, or a draft again.
    #[default]
    No,
    /// Sent from here: the server said so.
    Sent,
    /// Sent from here, and the server said since that it left Drafts (never merely not listed yet by
    /// a listing afresh): listed there as a draft after that, it is one again.
    Left,
}

impl SentDraft {
    pub fn is_no(&self) -> bool {
        *self == SentDraft::No
    }
}

/// What tells the Sent Items copy of a draft sent here ([`super::ServerMessage::filing`], #1175), which the
/// server may list a run after it says the draft left Drafts, under the draft's id or a new one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Filing {
    /// The Message-ID the server gave the draft, which its copy in Sent Items has too. (The fork,
    /// #143: empty when it gave none; the copy is then known by the draft's id alone.)
    pub message_id: String,
    /// When the server said it left Drafts, wherever it lay in the account here: gone since, but not
    /// removed for a while (`graph_down::sweep`).
    pub left: Option<Timestamp>,
    /// (The fork, #143.) When a listing of Drafts afresh first didn't have it, while the server hasn't
    /// said that it left: no word that it did, but it isn't removed for as long. Listed there again,
    /// it is there.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub missing: Option<Timestamp>,
    /// (The fork, #153.) The server answered a change of it with "not found": it left, whatever of
    /// Drafts is still to be listed. Listed there again, it is there.
    #[serde(skip_serializing_if = "is_false")]
    pub not_found: bool,
}

/// (The fork, #153.) What Sent Items of `account` listed under a new id, by the Message-ID of a draft
/// sent from here that isn't known to have left Drafts yet: that message or another, told once Drafts
/// was read ([`crate::Mailbox::sent_listings`]). No message of the mailbox until then.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SentListing {
    pub account: Id,
    /// When it was listed first.
    pub since: Timestamp,
    /// What was listed, its folder and its Message-ID as a message has them.
    pub listed: GraphMessage,
    /// (#168.) A listing of its folder afresh hasn't had it yet: it may be in a page to come, and is
    /// neither a message nor gone before that listing has ended, or its time is over.
    #[serde(skip_serializing_if = "is_false")]
    pub unseen: bool,
}

/// How long after a draft sent here left Drafts it stays without Sent Items listing it, and what Sent
/// Items listed waits to be told apart, in seconds.
pub const SENT_LISTED_WITHIN: i64 = 15 * 60;

impl SentListing {
    /// Whether it still waits at `now`: past its time it is told apart by the next run, whenever that is.
    pub fn waits(&self, now: Timestamp) -> bool {
        (0..SENT_LISTED_WITHIN).contains(&now.saturating_sub(self.since))
    }
}

impl Message {
    /// The Message-ID its server gave a message sent from here ([`Filing::message_id`]), when it goes by
    /// another here.
    fn filed_id(&self) -> Option<&str> {
        let here = self.server.as_ref().and_then(|server| server.filing.as_deref());
        let filing = here.or_else(|| self.moving_out.as_ref().and_then(|out| out.filing.as_deref()))?;
        Some(filing.message_id.as_str()).filter(|id| !id.is_empty() && *id != self.message_id)
    }

    /// (The fork, #178, #181.) From its sending on it goes by the Message-ID its server gave it, by which
    /// everybody else has it, whatever becomes of the wait for Sent Items. The one it was written with
    /// stays beside it, for what answered it by that.
    pub fn take_filed_id(&mut self) {
        let Some(id) = self.filed_id().map(str::to_string) else { return };
        let written = std::mem::replace(&mut self.message_id, id);
        if self.written_id.is_empty() {
            self.written_id = written;
        }
    }

    /// Whether `id` is its Message-ID, or the one it was written with.
    pub fn goes_by(&self, id: &str) -> bool {
        self.message_id == id || (!id.is_empty() && self.written_id == id)
    }

    /// (The fork, #182.) Its server lists another version of it, to be fetched whole in place of what is
    /// here ([`Message::stale`]). `same`: this very message, under another id only. Said before it is
    /// marked not fetched, which tells whether all of it was here.
    pub fn awaits_version(&mut self, same: bool) {
        self.whole_here = same && (self.whole_here || !self.partly_here());
        self.stale = true;
    }

    /// No server is asked for it any more (its account left it, the copy there is gone, or a file was
    /// removed here, which that would bring back): what is here is all there is. One that is whole here
    /// ([`Message::whole_here`]) is no longer to be fetched; any other stays so.
    pub fn stays_as_here(&mut self) {
        self.stale = false;
        if std::mem::take(&mut self.whole_here) {
            (self.unfetched, self.original_wanted) = (false, false);
            (self.not_downloaded, self.attachments_on_server) = (0, false);
        }
    }
}

/// (The fork, #168, #176.) What a change of a category says that such a listing keeps from being made.
pub fn held_category_refusal() -> ModelError {
    ModelError::Invalid("Sent Items still has to be brought up to date for a message with this category: use Send/Receive, then try again".into())
}

impl Mailbox {
    /// Microsoft account `account`, and the shared mailboxes read with its sign-in.
    pub fn read_through(&self, account: Id) -> Vec<Id> {
        let theirs = |a: &Id| *a == account || self.owner_of(*a).is_some_and(|owner| owner.id == account);
        self.accounts.iter().map(|a| a.id).filter(theirs).collect()
    }

    /// (The fork, #182.) No run of the accounts `leaving` comes any more: nor is a message, theirs or one
    /// moved away from them, fetched anew ([`Message::stays_as_here`]).
    pub fn stay_as_here(&mut self, leaving: impl Fn(Id) -> bool) {
        let theirs = |m: &Message| leaving(m.account) || m.moving_out.as_ref().is_some_and(|out| leaving(out.account));
        let waiting: Vec<Id> = self.messages.values().filter(|m| (m.stale || m.whole_here) && theirs(m)).map(|m| m.id).collect();
        for id in waiting {
            if let Ok(m) = self.message_mut(id) {
                m.stays_as_here();
            }
        }
    }

    /// [`Message::take_filed_id`], of those an earlier version sent, which kept the id for the wait alone.
    pub(crate) fn take_filed_ids(&mut self) {
        let sent: Vec<Id> = self.messages.values().filter(|m| m.filed_id().is_some()).map(|m| m.id).collect();
        for id in sent {
            if let Ok(m) = self.message_mut(id) {
                m.take_filed_id();
            }
        }
    }

    /// Whether a change of the list of categories `account`'s items use changes them too: not a shared
    /// mailbox's of an account with its own list (as for its messages, `each_category_list`).
    fn follows_its_list(&self, account: Id) -> bool {
        self.category_list_owner(account).is_none() || !self.account(account).is_some_and(|a| a.is_shared())
    }

    /// (The fork, #168, #176.) The categories, each with its account, of the listings held back, however
    /// long: the first run past their time makes messages of them. None is renamed or removed before
    /// that: the change would miss the message it becomes, and undoing it too.
    pub fn held_categories(&self) -> impl Iterator<Item = (Id, &str)> {
        let waiting = self.sent_listings.iter().filter(move |held| self.follows_its_list(held.account));
        waiting.flat_map(|held| held.listed.server.categories.iter().map(move |name| (held.account, name.as_str())))
    }

    /// An error when `name`, of the list `account`'s items use, is one of [`Mailbox::held_categories`].
    pub(crate) fn refuse_held(&self, account: Id, name: &str) -> Result<(), ModelError> {
        let list = self.category_list_owner(account);
        let held = self.held_categories().any(|(account, held)| self.category_list_owner(account) == list && same_category(held, name));
        if held { Err(held_category_refusal()) } else { Ok(()) }
    }

    /// Apply `f`, by which the server of the list `account`'s items use writes its categories otherwise,
    /// to what was listed and waits, as if it had been listed so.
    pub(crate) fn respell_held(&mut self, account: Id, f: impl Fn(&mut Vec<String>)) {
        let list = self.category_list_owner(account);
        let follows = |account: &Id| self.category_list_owner(*account) == list && self.follows_its_list(*account);
        let accounts: Vec<Id> = self.sent_listings.iter().map(|held| held.account).filter(follows).collect();
        for held in self.sent_listings.iter_mut().filter(|held| accounts.contains(&held.account)) {
            f(&mut held.listed.server.categories);
        }
    }
}
