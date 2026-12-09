// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use std::sync::atomic::Ordering;

use mailcraft_engine::{Clock, Session, sample};
use mailcraft_time::{Date, DateTime, Zone};

use crate::Core;
use crate::fake_tests::{FakePlatform, block_on};

/// 23:30 UTC on 2026-10-14.
fn late() -> i64 {
    DateTime::new(Date::new(2026, 10, 14).unwrap(), 23, 30, 0).unwrap().to_timestamp(0)
}

fn today_on(platform: std::sync::Arc<FakePlatform>, zone: Option<Zone>, chosen: &'static str) -> Date {
    let core = Core::start(platform, move || {
        let clock = Clock { now: Some(late()), offset: None, zone };
        let mut session = Session::with_clock(sample::mailbox(late(), 0), clock);
        session.prefs.time_zone = chosen.to_string();
        session
    })
    .unwrap();
    block_on(core.call(|s| Ok(s.today()))).unwrap()
}

#[test]
fn a_zone_the_owner_chose_goes_before_the_phones_offset() {
    let platform = FakePlatform::new();
    platform.offset.store(120, Ordering::Relaxed);
    assert_eq!(today_on(platform, Some(Zone::LOCAL), "UTC"), Date::new(2026, 10, 14).unwrap());
}

#[test]
fn a_mailbox_stamped_with_another_zone_is_rebased_to_the_phones_named_zone() {
    let platform = FakePlatform::new();
    *platform.zone.lock().unwrap() = Some("America/New_York".to_string());
    let core = Core::start(platform, || {
        let mut mailbox = sample::mailbox(late(), 0);
        mailbox.zone = "Europe/Berlin".to_string();
        let clock = Clock { now: Some(late()), offset: None, zone: Some(Zone::LOCAL) };
        Session::with_clock(mailbox, clock)
    })
    .unwrap();
    let stamped = block_on(core.call(|s| Ok(s.mailbox.zone.clone()))).unwrap();
    assert_eq!(stamped, "America/New_York");
}
