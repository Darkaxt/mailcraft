// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::time::Duration;

use crate::{Platform, PlatformError, memory_budget};

struct Fake(Option<u64>);

impl Platform for Fake {
    fn memory_budget(&self) -> Option<u64> {
        self.0
    }
}

#[test]
fn the_budget_is_the_lower_of_the_device_and_the_engine() {
    let engine = memory_budget(None);
    assert!(engine > 1 << 20);
    assert_eq!(engine, mailcraft_engine::store::engine_content_budget());
    assert_eq!(memory_budget(Some(1 << 20)), 1 << 20);
    assert_eq!(memory_budget(Some(u64::MAX)), engine);
}

#[test]
fn connect_defaults_to_plain_sockets_and_fails_typed() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(Fake(None).connect("127.0.0.1", port, Duration::from_secs(2)).is_ok());
    // A dropped listener's port is no proof of a refusal: a test running alongside may be
    // handed it (FreeBSD gives ports out in order under a burst of binds). An address that
    // can't resolve, or port 0 (never connectable), fails the same typed way, every time.
    assert!(matches!(Fake(None).connect("127.0.0.1", 0, Duration::from_secs(2)), Err(PlatformError::Io(_))));
    assert!(matches!(Fake(None).connect("", 0, Duration::from_millis(10)), Err(PlatformError::Io(_))));
}

#[test]
fn a_silent_peer_times_a_read_out_instead_of_hanging() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut stream = Fake(None).connect("127.0.0.1", port, Duration::from_millis(200)).unwrap();
    let _held = listener.accept().unwrap(); // accepted, never writes
    let started = std::time::Instant::now();
    let mut byte = [0u8; 1];
    assert!(std::io::Read::read(&mut stream, &mut byte).is_err());
    assert!(started.elapsed() < Duration::from_secs(5));
}
