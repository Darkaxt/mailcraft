// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the client calls itself in EHLO (#1885): the domain of the account's address, and only
//! inside TLS; `[127.0.0.1]` on a connection that isn't encrypted yet, and when that address gives
//! no host name to use. Never anything about this machine.

use std::sync::Arc;

use rustls::ServerConfig;

use super::*;
use crate::fake::MailIo;
use crate::tls_test_support::with_tls;

/// The account of the other tests on `smtp`, encrypted as `security` says.
fn over(security: Security, smtp: &FakeSmtp) -> Account {
    let mut account = account(None, Some(smtp));
    account.outgoing.as_mut().unwrap().security = security;
    account
}

/// A TLS server's side of the fake's connection, with `config`.
fn handshake(config: Arc<ServerConfig>) -> Option<Arc<dyn Fn(Box<dyn MailIo>) -> Box<dyn MailIo> + Send + Sync>> {
    Some(Arc::new(move |stream| -> Box<dyn MailIo> {
        let connection = rustls::ServerConnection::new(config.clone()).unwrap();
        Box::new(rustls::StreamOwned::new(connection, stream))
    }))
}

#[test]
fn over_tls_the_client_greets_the_server_with_the_account_domain() {
    with_tls(|config| {
        let smtp = Fake::smtp(SmtpWorld { tls: handshake(config), ..smtp_world() });
        assert_eq!(send(&over(Security::Tls, &smtp), PASSWORD, &hello()), Ok(()));
        {
            let world = smtp.world();
            assert_eq!(world.log.first().map(String::as_str), Some("EHLO example.org"));
            assert_eq!(world.delivered.len(), 1);
        }
        // Testing the account greets the same way.
        smtp.world().log.clear();
        assert_eq!(test_account(&over(Security::Tls, &smtp), PASSWORD), Ok(()));
        assert_eq!(smtp.world().log.first().map(String::as_str), Some("EHLO example.org"));
    });
}

#[test]
fn with_starttls_the_domain_goes_only_after_the_upgrade() {
    // Before STARTTLS anyone on the way reads the greeting: it says nothing of the owner's.
    with_tls(|config| {
        let smtp = Fake::smtp(SmtpWorld { offer_starttls: true, starttls_upgrade: handshake(config), ..smtp_world() });
        assert_eq!(send(&over(Security::StartTls, &smtp), PASSWORD, &hello()), Ok(()));
        {
            let world = smtp.world();
            assert_eq!(world.log[..3], ["EHLO [127.0.0.1]", "STARTTLS", "EHLO example.org"]);
            assert_eq!(world.delivered.len(), 1);
        }
        smtp.world().log.clear();
        assert_eq!(test_account(&over(Security::StartTls, &smtp), PASSWORD), Ok(()));
        assert_eq!(smtp.world().log[..3], ["EHLO [127.0.0.1]", "STARTTLS", "EHLO example.org"]);
    });
}

#[test]
fn on_a_plain_connection_the_client_greets_with_the_address_literal() {
    // Only to a server on this machine, but the greeting still names nothing of the owner's.
    let smtp = Fake::smtp(smtp_world());
    assert_eq!(send(&over(Security::None, &smtp), PASSWORD, &hello()), Ok(()));
    let world = smtp.world();
    assert_eq!(world.log.first().map(String::as_str), Some("EHLO [127.0.0.1]"));
    assert!(!world.log.iter().any(|line| line.starts_with("EHLO") && line.contains("example.org")), "{:?}", world.log);
}
