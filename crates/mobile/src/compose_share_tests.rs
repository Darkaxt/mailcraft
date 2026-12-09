// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A message started from outside: hostile `mailto:` links and text shared by another app. Invented
//! people and `example.org` addresses only; nothing leaves the process.

use std::sync::Arc;

use mailcraft_model::Mailbox;

use crate::fake_tests::{FakePlatform, block_on, now};
use crate::{ComposeStart, ComposeView, Core};

fn core() -> Arc<Core> {
    Core::start(FakePlatform::new(), || {
        let mb = Mailbox::with_local_account("Avery", "avery@example.org");
        mailcraft_engine::Session::at(mb, now(), 0)
    })
    .unwrap()
}

fn mailto(core: &Core, link: &str) -> Option<ComposeView> {
    block_on(core.compose_start(ComposeStart::New { account: 0, mailto: Some(link.to_string()) })).ok()
}

fn shared(core: &Core, subject: Option<&str>, text: &str) -> ComposeView {
    block_on(core.compose_start(ComposeStart::Shared { account: 0, subject: subject.map(str::to_string), text: text.to_string() })).unwrap()
}

#[test]
fn a_mailto_link_cannot_carry_a_line_break_into_a_header() {
    let core = core();
    let v = mailto(&core, "mailto:ada@example.org%0D%0ABcc:evil@example.org?subject=Hi%0D%0ABcc:evil@example.org&cc=bo@example.org%0AX:y").unwrap();
    assert!(v.subject.chars().all(|c| !c.is_control()), "{:?}", v.subject);
    for p in v.to.iter().chain(&v.cc).chain(&v.bcc) {
        assert!(p.address.chars().all(|c| !c.is_control()), "{:?}", p.address);
    }
    assert!(v.bcc.is_empty());
}

#[test]
fn a_mailto_link_names_no_files_and_no_other_headers() {
    let core = core();
    let v = mailto(&core, "mailto:ada@example.org?attach=/etc/passwd&from=evil@example.org&reply-to=evil@example.org&in-reply-to=%3Cx%3E&x-evil=1")
        .unwrap();
    assert!(v.files.is_empty());
    assert!(v.bcc.is_empty());
    assert_eq!(v.to.len(), 1);
}

#[test]
fn shared_text_and_subject_carry_no_direction_overrides() {
    let core = core();
    let v = shared(&core, Some("Re\u{202e}port\u{2066}1\u{2069}"), "a\u{202a}b\u{202d}c\u{2067}d\u{202c}e");
    assert_eq!(v.subject, "Report1");
    assert!(v.text.starts_with("abcde"), "{:?}", v.text);
    for c in v.subject.chars().chain(v.text.chars()) {
        assert!(!matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'), "{c:?}");
    }
}
