// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use crate::pop::looks_like_pop;

#[test]
fn pop_servers_are_recognised() {
    assert!(looks_like_pop("pop.example.org", 995));
    assert!(looks_like_pop("POP3.example.org", 0));
    assert!(looks_like_pop("pop3s.example.org", 993));
    assert!(looks_like_pop("mail.example.org", 110));
    assert!(looks_like_pop("mail.example.org", 995));
    assert!(looks_like_pop(" Pop.example.org ", 0));
}
