// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What is kept of the server's copy of a message on its way out of a Microsoft account, until the
//! copy goes or the message comes back to it.

use mailcraft_time::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Filing, SentDraft, ServerMessage, is_false, lenient, lenient_or_default};
use crate::{FlagStatus, Id, Importance, Message};

/// The server's copy of a message that is **being moved** out of a Microsoft account
/// ([`Message::moving_out`], R3 spec S19): the account and the copy's server id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MovingOut {
    pub account: Id,
    pub id: String,
    /// The server id of the folder the copy is in there, when it is known: where the message goes
    /// back to when its move into another mailbox of the same owner's is refused (#70).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// What the server had said of the copy's read state when the move went out: a copy coming
    /// back is restored with this, not with the local mark — the server's opinion is what the
    /// next comparison measures against, and a mark that never went up must still be seen as
    /// waiting (review, #2406).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read: Option<bool>,
    /// The server said the copy left that folder (deleted, or moved on by another program) and
    /// hasn't shown it in another since: there may be nothing there to go back to (#451).
    #[serde(skip_serializing_if = "is_false")]
    pub left: bool,
    /// `left` was said by a listing of that folder afresh that hasn't ended (#30): the copy may
    /// still be there, in a page to come, and counts as one that may hold the bytes the message
    /// came as until the listing ends without it.
    #[serde(skip_serializing_if = "is_false")]
    pub listing: bool,
    /// Moved into the local archive (v0.12.10): the server's copy goes for good, and only once
    /// the message is in a backup too.
    #[serde(skip_serializing_if = "is_false")]
    pub archive: bool,
    /// (The fork, #155.) What was known of the sending of the copy, a draft sent from here
    /// ([`ServerMessage::sent_draft`], [`ServerMessage::filing`]): the copy's alone, known again
    /// when the message comes back to it.
    #[serde(skip_serializing_if = "SentDraft::is_no", deserialize_with = "lenient_or_default")]
    pub sent_draft: SentDraft,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub filing: Option<Box<Filing>>,
    /// (The fork, #160, #163.) The marks the server last said the copy has: what a change made here is
    /// told by when the message comes back to it. `None` in a file from before.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub marks: Option<Box<SyncedMarks>>,
}

/// The marks of a message as its server last said them ([`MovingOut::marks`]; the read state is kept
/// beside them).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncedMarks {
    pub flag: FlagStatus,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub flag_start: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub flag_due: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub flag_completed: Option<Timestamp>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    pub importance: Importance,
    /// Of a JMAP account ([`ServerMessage::answered`]).
    #[serde(skip_serializing_if = "is_false")]
    pub answered: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub forwarded: bool,
}

impl SyncedMarks {
    fn of(server: &ServerMessage) -> SyncedMarks {
        SyncedMarks {
            flag: server.flag,
            flag_start: server.flag_start,
            flag_due: server.flag_due,
            flag_completed: server.flag_completed,
            categories: server.categories.clone(),
            importance: server.importance,
            answered: server.answered,
            forwarded: server.forwarded,
        }
    }
}

impl MovingOut {
    /// Out of `account`, whose server has it as `server` says.
    pub fn of(account: Id, server: &ServerMessage) -> MovingOut {
        MovingOut {
            account,
            id: server.id.clone(),
            folder: server.folder.clone(),
            read: server.read,
            sent_draft: server.sent_draft,
            filing: server.filing.clone(),
            marks: Some(Box::new(SyncedMarks::of(server))),
            ..Default::default()
        }
    }

    /// The server's copy, come back to: what was kept of it, with the marks the server last said, so
    /// that one given or taken away here since still goes up, and any other is the server's. (The fork,
    /// #160, #163. Of a file from before, which has none: of a draft sent from here none, and of any
    /// other those `m` has, which the server is taken to have too.)
    pub fn server_again(&self, m: &Message) -> ServerMessage {
        let marks = match &self.marks {
            Some(marks) => SyncedMarks::clone(marks),
            None if !self.sent_draft.is_no() => SyncedMarks::default(),
            None => {
                SyncedMarks { flag: m.flag, flag_due: m.flag_due, categories: m.categories.clone(), importance: m.importance, ..Default::default() }
            }
        };
        ServerMessage {
            id: self.id.clone(),
            folder: self.folder.clone(),
            read: self.read,
            flag: marks.flag,
            flag_start: marks.flag_start,
            flag_due: marks.flag_due,
            flag_completed: marks.flag_completed,
            categories: marks.categories,
            importance: marks.importance,
            answered: marks.answered,
            forwarded: marks.forwarded,
            sent_draft: self.sent_draft,
            filing: self.filing.clone(),
            ..Default::default()
        }
    }
}
