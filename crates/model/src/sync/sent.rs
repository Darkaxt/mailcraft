// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What is known of a draft sent from here until its server lists it in Sent Items.

use mailcraft_time::Timestamp;
use serde::{Deserialize, Serialize};

use super::{GraphMessage, is_false, lenient};
use crate::Id;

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
}
