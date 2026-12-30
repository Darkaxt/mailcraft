// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a [`ChunkFollower`] keeps is what reading every message afresh finds, through any run of
//! changes, and only the chunks changed since are read for it.

use std::sync::Arc;

use proptest::prelude::*;

use crate::chunk_follower::ChunkFollower;
use crate::messages::{CHUNK, Chunk};
use crate::{Id, Message, Messages};

/// What the tests keep of a chunk: each of its messages with its subject.
type Read = Vec<(Id, String)>;

fn message(id: Id, subject: &str) -> Arc<Message> {
    Arc::new(Message { id, subject: subject.into(), ..Default::default() })
}

fn read(chunk: &Chunk) -> Read {
    chunk.iter().map(|(id, m)| (*id, m.subject.clone())).collect()
}

/// Every message, read afresh.
fn afresh(messages: &Messages) -> Read {
    messages.iter().map(|(id, m)| (*id, m.subject.clone())).collect()
}

/// `follower` brought up to date with `messages`: how many chunks were gone and how many read.
fn step(follower: &mut ChunkFollower<Read>, messages: &Messages) -> (usize, usize) {
    let step = follower.step(messages);
    let counts = (step.gone.len(), step.changed.len());
    for changed in step.changed {
        follower.keep(changed.chunk, read(changed.chunk));
    }
    let kept: Read = follower.values().flatten().cloned().collect();
    assert_eq!(kept, afresh(messages));
    assert_eq!(follower.len(), messages.chunks().len());
    counts
}

fn change(messages: &mut Messages, id: Id, subject: &str) {
    Arc::make_mut(messages.get_mut(&id).unwrap()).subject = subject.into();
}

#[derive(Clone, Debug)]
enum Op {
    Insert(Id, u8),
    Remove(Id),
    Change(Id, u8),
    /// The messages at every nth id go.
    Retain(u8),
    ChangeAll(u8),
    /// A copy to go back to, as every command keeps.
    Copy,
    /// The copy and the map change places: an undo, or a redo.
    Swap,
    /// The copy is let go of: the map alone has its chunks.
    Drop,
    /// Another mailbox, with some of the same ids.
    Other(u8),
    LookAgain(Id),
    /// A step, in which the chunks whose bit is set aren't kept.
    Step(u8),
}

fn op() -> impl Strategy<Value = Op> {
    let id = || (0..5u64, 0..3u64).prop_map(|(chunk, at)| chunk * CHUNK + at);
    prop_oneof![
        5 => (id(), any::<u8>()).prop_map(|(i, s)| Op::Insert(i, s)),
        4 => id().prop_map(Op::Remove),
        5 => (id(), any::<u8>()).prop_map(|(i, s)| Op::Change(i, s)),
        1 => any::<u8>().prop_map(Op::Retain),
        1 => any::<u8>().prop_map(Op::ChangeAll),
        3 => Just(Op::Copy),
        3 => Just(Op::Swap),
        2 => Just(Op::Drop),
        1 => any::<u8>().prop_map(Op::Other),
        1 => id().prop_map(Op::LookAgain),
        8 => prop_oneof![2 => Just(0), 1 => any::<u8>()].prop_map(Op::Step),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// Whatever happens between two steps, and whichever chunks a step leaves unfinished: a total
    /// that takes off what a step gives back and adds what it reads is that of a full recount.
    #[test]
    fn what_is_kept_is_what_a_full_recount_finds(ops in proptest::collection::vec(op(), 1..60)) {
        let mut messages = Messages::new();
        let mut copy = Messages::new();
        let mut follower: ChunkFollower<Read> = ChunkFollower::default();
        for op in ops.into_iter().chain([Op::Step(0)]) {
            match op {
                Op::Insert(id, s) => { messages.insert(id, message(id, &s.to_string())); }
                Op::Remove(id) => { messages.remove(&id); }
                Op::Change(id, s) => if messages.contains_key(&id) { change(&mut messages, id, &s.to_string()) },
                Op::Retain(n) => messages.retain(|id, _| !id.is_multiple_of(u64::from(n.max(2)))),
                Op::ChangeAll(s) => for m in messages.values_mut() { Arc::make_mut(m).subject = s.to_string(); },
                Op::Copy => copy = messages.clone(),
                Op::Swap => std::mem::swap(&mut copy, &mut messages),
                Op::Drop => copy = Messages::new(),
                Op::Other(s) => messages = (0..4).map(|c| (c * CHUNK, message(c * CHUNK, &s.to_string()))).collect(),
                Op::LookAgain(id) => follower.look_again(id),
                Op::Step(unfinished) => {
                    let had = follower.values().map(Vec::len).sum::<usize>();
                    let step = follower.step(&messages);
                    let given = step.gone.iter().chain(step.changed.iter().filter_map(|c| c.was.as_ref())).map(Vec::len).sum::<usize>();
                    prop_assert_eq!(follower.values().map(Vec::len).sum::<usize>() + given, had, "each thing kept is given back once");
                    // What is left stands for chunks that hold the same messages; what is given, for the rest.
                    let mut all: Read = follower.values().flatten().cloned().collect();
                    all.extend(step.changed.iter().flat_map(|c| read(c.chunk)));
                    all.sort();
                    prop_assert_eq!(all, afresh(&messages));
                    for (n, changed) in step.changed.into_iter().enumerate() {
                        if unfinished & (1 << (n % 8)) == 0 {
                            follower.keep(changed.chunk, read(changed.chunk));
                        }
                    }
                    if unfinished == 0 {
                        let kept: Read = follower.values().flatten().cloned().collect();
                        prop_assert_eq!(kept, afresh(&messages));
                        let again = follower.step(&messages);
                        prop_assert!(again.gone.is_empty() && again.changed.is_empty(), "nothing changed, nothing given");
                    }
                }
            }
        }
    }
}
