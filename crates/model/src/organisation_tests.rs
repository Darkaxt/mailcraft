// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The owner's organisation: every address the mailbox takes mail at, and the domains the owner
//! adds, count as the owner's for the External tag and the send warnings.
//!
//! The people, domains and addresses are invented.

use crate::organisation::{DomainProblem, clean_organisation_domains};
use crate::sender_warnings::{Facts, FactsBuilder, Warning, check};
use crate::{Account, AccountKind, Address, FolderKind, Mailbox, Message};

/// Avery's Exchange mailbox at Lumen, which also takes mail at Corvid and Brightfield.
fn exchange() -> Account {
    Account {
        id: 1,
        kind: AccountKind::Exchange,
        email: "avery@lumen.example".into(),
        display_name: "Avery Quinn".into(),
        server_addresses: Some(vec!["avery@corvid.example".into(), "aq@brightfield.example".into()]),
        ..Account::default()
    }
}

fn facts_of(accounts: &[&Account], domains: &[&str]) -> Facts {
    FactsBuilder::default().accounts(accounts.iter().copied()).organisation_domains(domains.iter().copied()).build()
}

fn from(name: &str, email: &str) -> Message {
    Message { from: Address::new(name, email), uid: 3, ..Message::default() }
}

fn external(facts: &Facts, account: &Account, sender: &str) -> bool {
    let m = from("Someone Else", sender);
    check(&m, Some(account), Some(FolderKind::Inbox), facts, None::<Vec<(&str, &str)>>).iter().any(|w| matches!(w, Warning::External { .. }))
}

// ---- what counts as the organisation ----

#[test]
fn a_colleague_at_a_domain_the_mailbox_takes_mail_at_is_inside() {
    let me = exchange();
    let f = facts_of(&[&me], &[]);
    assert!(!external(&f, &me, "jordan@corvid.example"));
    assert!(!external(&f, &me, "kim@sales.brightfield.example"), "under one of them");
    assert!(!external(&f, &me, "maya@lumen.example"));
    assert!(external(&f, &me, "lin@harborworks.example"));
}

#[test]
fn a_public_mail_providers_domain_among_them_is_never_the_organisations() {
    let me = Account { server_addresses: Some(vec!["avery.q@gmail.com".into()]), ..exchange() };
    let f = facts_of(&[&me], &[]);
    assert!(f.is_own("avery.q@gmail.com"));
    assert!(external(&f, &me, "stranger@gmail.com"));
}

// ---- send warnings ----

// ---- keeping the lists ----

#[test]
fn domains_that_would_take_in_everybody_are_refused() {
    assert_eq!(clean_organisation_domains(&["gmail.com".into()]), Err(DomainProblem::MailProvider("gmail.com".into())));
    assert_eq!(clean_organisation_domains(&["co.uk".into()]), Err(DomainProblem::MailProvider("co.uk".into())));
    assert_eq!(clean_organisation_domains(&["example".into()]), Err(DomainProblem::NotADomain("example".into())));
    assert_eq!(clean_organisation_domains(&["shop..example".into()]), Err(DomainProblem::NotADomain("shop..example".into())));
    assert!(matches!(clean_organisation_domains(&["a b.example".into()]), Err(DomainProblem::NotADomain(_))));
    // A state of the United States and its schools' level are suffixes too; a district's name
    // under them is somebody's.
    for suffix in ["k12.ca.us", "ca.us", "lib.ny.us"] {
        assert_eq!(clean_organisation_domains(&[suffix.into()]), Err(DomainProblem::MailProvider(suffix.into())), "{suffix}");
    }
    assert_eq!(clean_organisation_domains(&["District.K12.ca.us".into()]), Ok(vec!["district.k12.ca.us".to_string()]));
}

#[test]
fn a_hostile_value_in_the_file_reads_as_never_read() {
    let text = r#"{"accounts":[{"id":1,"email":"avery@lumen.example","kind":"exchange","serverAddresses":{"x":1}}],"organisationDomains":7}"#;
    // (Read, not refused: a mailbox refused would read as an empty one, and pass for nothing.)
    let mb: Mailbox = serde_json::from_str(text).unwrap();
    let account = mb.accounts.iter().find(|a| a.id == 1);
    assert!(account.is_some(), "the account is kept");
    assert_eq!(account.and_then(|a| a.server_addresses.clone()), None);
    assert!(mb.organisation_domains.is_empty());
}
