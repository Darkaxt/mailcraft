// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #454: what the engine writes for the owner to read names each person as names are shown: one
//! line, without what shows nothing, and by the address when the name shows nothing. The people
//! are made up.

use mailcraft_model::Contact;
use serde_json::json;

use crate::Session;

fn sample() -> Session {
    Session::new(crate::sample::mailbox(1_791_993_600, 0))
}

#[test]
fn a_contact_is_named_as_names_are_shown_in_a_line_of_a_run_and_in_an_agent_s_question() {
    let named = Contact { display_name: "Ada\n\u{200b}Example".into(), ..Default::default() };
    assert_eq!(crate::cmd::contacts_remote::called(Some(&named)), "\"Ada Example\"");
    let blank = Contact { display_name: "\u{200b}\u{202e}".into(), ..Default::default() };
    assert_eq!(crate::cmd::contacts_remote::called(Some(&blank)), "A contact");
    // A display name that shows nothing gives way to the first name.
    let first = Contact { display_name: "\u{200b}".into(), first: "Ada".into(), ..Default::default() };
    assert_eq!(crate::cmd::contacts_remote::called(Some(&first)), "\"Ada\"");

    let mut s = sample();
    let c = s.mailbox.add_contact(Contact { display_name: "Ada\u{202e}\nExample".into(), ..Default::default() });
    let d = crate::agent::describe(&s, "people.delete", &json!({"id": c}));
    assert!(d.contains("\u{201c}Ada Example\u{201d}"), "{d}");
}
