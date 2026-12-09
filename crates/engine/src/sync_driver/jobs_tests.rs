// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use mailcraft_model::Id;

use super::jobs::*;

const ALL: [Start; 9] = [
    Start::Calendar,
    Start::CalendarAround,
    Start::CalendarCheck,
    Start::Tasks,
    Start::Rules,
    Start::Categories,
    Start::AutoReplies,
    Start::InboxCheck,
    Start::FreeBusy,
];

/// The account a job is for, and another.
const A: Id = 7;
const B: Id = 8;

#[test]
fn nothing_at_work_blocks_nothing() {
    for job in ALL {
        assert!(!Busy::default().blocks(job, A) && !Busy::default().blocks_every(job), "{job:?}");
    }
}

#[test]
fn every_kind_is_listed_once() {
    let mut seen = std::collections::HashSet::new();
    assert!(JobKind::ALL.iter().all(|k| seen.insert(*k)));
    assert_eq!(JobKind::ALL.len(), 16);
}

#[test]
fn a_sign_in_goes_first_for_every_job_of_its_own_account_and_holds_no_other_accounts() {
    let signing = Busy { signing_in: Some(A), ..Default::default() };
    for job in ALL {
        assert!(signing.blocks(job, A), "{job:?}");
        assert!(!signing.blocks(job, B) && !signing.blocks_every(job), "{job:?}");
    }
}
