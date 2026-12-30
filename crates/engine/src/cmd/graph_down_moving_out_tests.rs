// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a page asks of the messages being moved out of its account ([`MovingOut`]), against the
//! walk through every message of the mailbox that it stands for.

use mailcraft_model::messages::CHUNK;
use mailcraft_model::sync::MovingOut as Out;
use proptest::prelude::*;

use super::*;

/// The walk through every message.
fn walked(mb: &Mailbox, account: Id) -> HashSet<String> {
    mb.messages.values().filter_map(|m| m.moving_out.as_ref().filter(|out| out.account == account).map(|out| out.id.clone())).collect()
}

fn message(id: Id, out_of: Option<(Id, &str)>) -> Arc<Message> {
    let moving_out = out_of.map(|(account, id)| Out { account, id: id.into(), ..Default::default() });
    Arc::new(Message { id, moving_out, ..Default::default() })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Whatever happens to the messages between two pages (a move out begun, ended or of another
    /// account, messages gone, the mailbox as it was earlier put back), each account is told what
    /// the walk through every message finds.
    #[test]
    fn a_page_is_told_what_a_walk_through_every_message_finds(
        steps in proptest::collection::vec((0u8..5, 0..3 * CHUNK, 1u64..3, 0usize..3, any::<bool>()), 1..40)
    ) {
        let mut mb = Mailbox::default();
        let mut earlier = mb.messages.clone();
        let mut moving = MovingOut::default();
        for (what, id, account, name, look) in steps {
            // (Few places in each chunk, so that a message is often one that is there.)
            let id = id / 256 * 256 + 1;
            match what {
                0 => { mb.messages.insert(id, message(id, None)); }
                1 => { mb.messages.insert(id, message(id, Some((account, ["A", "B", "C"][name])))); }
                2 => { mb.messages.remove(&id); }
                3 => if let Ok(m) = mb.message_mut(id) { m.moving_out = None; },
                _ => std::mem::swap(&mut earlier, &mut mb.messages),
            }
            if look {
                prop_assert_eq!(moving.of(&mb, account), walked(&mb, account));
            }
        }
        for account in 1..3 {
            prop_assert_eq!(moving.of(&mb, account), walked(&mb, account));
        }
    }
}
