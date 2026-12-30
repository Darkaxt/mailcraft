// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! (The fork, #184, #191.) The files of a message in undo and redo: a removed file comes back with the
//! bytes the message came as, and is taken off again, the very file that was, whatever its server gave of
//! the message meanwhile. One that can't be told from another there is not taken off.

use mailcraft_model::{Attachment, Mailbox, Message};

use super::Touched;
use crate::CmdError;
use crate::cmd::mail::{check_again, comes_whole, file_still_comes, no_such_attachment};

/// Why the step that did `touched` can't be undone to `target`, taking a file off a message again: all of
/// the message is still to come from its server, or which file it was can't be told in what came since.
pub(crate) fn refused(target: &Mailbox, touched: &Touched, now: &Mailbox) -> Option<CmdError> {
    touched.messages.iter().find_map(|(id, a)| {
        let (t, a, c) = (target.message(*id)?, a.as_deref()?, now.message(*id)?);
        if !removed(a, t) {
            None
        } else if comes_whole(c) {
            Some(file_still_comes())
        } else {
            taken_off(t, a, c).is_none().then(no_such_attachment)
        }
    })
}

/// The files of `m`, a message as it is now, go back to those of `t`, `a` being right after the change:
/// with a file removed or put back, so do the bytes it came as and whether anything was removed. A version
/// its server gave since stays as it is, but for the file that is removed again.
pub(super) fn back(m: &mut Message, t: &Message, a: &Message, now: &Mailbox) {
    if removed(t, a) {
        // (All of it came since, and the file with it.)
        if !m.parts_removed {
            return;
        }
        restore(m, t, now);
    } else if removed(a, t) {
        let other = !same_files(a, m);
        let Some(gone) = taken_off(t, a, m).filter(|gone| !gone.is_empty()) else { return };
        for at in gone.into_iter().rev() {
            m.attachments.remove(at);
        }
        (m.original, m.parts_removed, m.refresh_wanted) = (None, true, false);
        if other {
            // (What `t` says of having files is of the files it had.)
            m.attachments_on_server = false;
            m.attachments_changed_here = (!m.draft).then(|| crate::columns::by_parts(m));
            return;
        }
    } else if t.attachments != a.attachments {
        m.attachments.clone_from(&t.attachments);
    }
    // With its attachments, what stood for them (#575), whether or not the change changed that:
    // the server's answer then, if it has said otherwise since.
    if t.attachments != a.attachments && !m.draft {
        m.attachments_changed_here = match t.attachments_changed_here {
            None if m.server_attachments != t.server_attachments => t.server_attachments,
            kept => kept,
        };
    }
    if t.attachments_on_server != a.attachments_on_server {
        m.attachments_on_server = t.attachments_on_server;
    }
}

/// `m` has the files of `t` again, and all that went with the one removed.
fn restore(m: &mut Message, t: &Message, now: &Mailbox) {
    m.attachments.clone_from(&t.attachments);
    m.original.clone_from(&t.original);
    m.parts_removed = t.parts_removed;
    // Listed under a new id since it was sent, or asked for anew before the file went: asked for as
    // it would have been with the file (`Message::asks_refresh`).
    let id = |m: &Message| m.server.as_ref().map(|s| s.id.clone());
    let filed = t.server.as_ref().is_some_and(|s| !s.sent_draft.is_no()) && m.server.is_some() && id(m) != id(t);
    let whole = !m.parts_removed && !m.partly_here();
    m.refresh_wanted = whole && m.account == t.account && m.moving_out.is_none() && (t.refresh_wanted || filed);
    // The bytes it came as were asked for, and what came was dropped as the file was gone.
    if t.original_wanted && !m.original_wanted && !m.original_asked {
        check_again::ask(now.account(m.account).map(|a| a.kind), m);
    }
}

/// Whether a file was taken off the message between `from` and `to` (Remove Attachment).
fn removed(from: &Message, to: &Message) -> bool {
    to.parts_removed && to.attachments.len() < from.attachments.len()
}

/// Where in `c`, the message as it is now, the files are that it had in `a` and hasn't in `t`, in order.
/// None of them for one its server's version came without. `None` when that can't be told.
fn taken_off(t: &Message, a: &Message, c: &Message) -> Option<Vec<usize>> {
    let gone = between(a, t)?;
    if same_files(a, c) {
        return Some(gone);
    }
    // Another version of it: by what the file holds, and by its name among those that hold the same.
    let mut out: Vec<usize> = Vec::new();
    for file in gone.iter().filter_map(|at| a.attachments.get(*at)) {
        let holds = |x: &Attachment| same_bytes(x, file);
        let very = |x: &Attachment| x.name == file.name && holds(x);
        let stay = |is: &dyn Fn(&Attachment) -> bool| t.attachments.iter().filter(|x| is(x)).count();
        let here = |is: &dyn Fn(&Attachment) -> bool| -> Vec<usize> {
            c.attachments.iter().enumerate().filter(|(at, x)| !out.contains(at) && is(x)).map(|(at, _)| at).collect()
        };
        let (named, like) = (here(&very), here(&holds));
        let found = if named.len() > stay(&very) {
            named.first().copied()
        } else if named.is_empty() && like.len() > stay(&holds) {
            match like.as_slice() {
                [only] => Some(*only),
                _ => return None,
            }
        } else if c.attachments.iter().any(|x| x.name == file.name && !a.attachments.iter().any(|had| same_bytes(x, had))) {
            // (One of its name that holds something else: that file as its server has it, or another.)
            return None;
        } else {
            None
        };
        out.extend(found);
    }
    out.sort_unstable();
    Some(out)
}

/// Which files of `from` are not in `to`, which has the others in their order; `None` when it hasn't.
fn between(from: &Message, to: &Message) -> Option<Vec<usize>> {
    let mut left = to.attachments.iter().peekable();
    let mut gone = Vec::new();
    for (at, file) in from.attachments.iter().enumerate() {
        if left.peek().is_some_and(|kept| same_file(kept, file)) {
            left.next();
        } else {
            gone.push(at);
        }
    }
    left.next().is_none().then_some(gone)
}

fn same_files(x: &Message, y: &Message) -> bool {
    x.attachments.len() == y.attachments.len() && x.attachments.iter().zip(&y.attachments).all(|(x, y)| same_file(x, y))
}

fn same_file(x: &Attachment, y: &Attachment) -> bool {
    (&x.name, &x.mime, &x.content_id, x.inline) == (&y.name, &y.mime, &y.content_id, y.inline) && same_bytes(x, y)
}

/// Whether two files hold the same bytes, in memory or kept on disk under the digest of them.
fn same_bytes(x: &Attachment, y: &Attachment) -> bool {
    match (x.kept, y.kept) {
        (Some(x), Some(y)) => x == y,
        (None, None) => x.data == y.data,
        (Some(kept), None) => holds(&y.data, kept),
        (None, Some(kept)) => holds(&x.data, kept),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn holds(data: &[u8], kept: mailcraft_model::ContentRef) -> bool {
    kept.len == data.len() as u64 && kept.sha256 == crate::store::Digest::of(data).bytes()
}

/// (Nothing is kept on disk in a browser.)
#[cfg(target_arch = "wasm32")]
fn holds(_: &[u8], _: mailcraft_model::ContentRef) -> bool {
    false
}
