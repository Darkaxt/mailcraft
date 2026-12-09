// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An address is suggested under one name, the one it is used with most often (#2352), and an
//! address nobody writes to by hand is not suggested.

use mailcraft_model::{Address, FolderKind, Message};
use mailcraft_time::{Date, DateTime};

use crate::Session;

fn now() -> i64 {
    DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0)
}

fn session() -> Session {
    Session::at(mailcraft_model::Mailbox::with_local_account("Avery Quinn", "avery@lumen.example"), now(), 0)
}

/// Mail that arrived in the Inbox from `name <email>`.
fn from(s: &mut Session, name: &str, email: &str, date: i64) {
    let account = s.mailbox.accounts[0].id;
    let folder = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let m = Message {
        account,
        folder,
        from: Address::new(name, email),
        to: vec![Address::new("Avery Quinn", "avery@lumen.example")],
        date,
        subject: "x".into(),
        ..Default::default()
    };
    s.mailbox.add_message(m).unwrap();
}

fn found(s: &Session, q: &str) -> Vec<(String, String)> {
    super::compose::suggest(s, q, 20).into_iter().map(|x| (x.name, x.email)).collect()
}

/// A shared mailbox that technicians write from, each under their own name.
fn shared() -> Session {
    let mut s = session();
    for d in 1..=3 {
        from(&mut s, "Assistenza Controllo", "assistenza@lumen.example", now() - 1_000 * d);
    }
    from(&mut s, "VASILE VASILE", "assistenza@lumen.example", now() - 10);
    from(&mut s, "Andrea Obinu", "assistenza@lumen.example", now() - 20);
    s
}

#[test]
fn a_shared_address_is_not_found_under_the_names_it_is_used_with_less() {
    let s = shared();
    assert_eq!(found(&s, "vasile"), []);
    assert_eq!(found(&s, "andrea"), []);
}

#[test]
fn a_shared_address_is_shown_with_its_most_used_name() {
    let s = shared();
    let want = vec![("Assistenza Controllo".to_string(), "assistenza@lumen.example".to_string())];
    assert_eq!(found(&s, "assistenza"), want);
    assert_eq!(found(&s, "controllo"), want);
}
