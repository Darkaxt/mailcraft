// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use std::sync::Arc;

use crate::writing_style::*;
use crate::{Account, Address};

fn none(_: &str) -> Option<String> {
    None
}

#[test]
fn letter_is_built_in() {
    let l = letter();
    assert_eq!(
        (l.key.as_str(), l.body_font.as_str(), l.greeting.as_str(), l.body_size),
        ("letter", "Georgia, \"Times New Roman\", serif", "Dear {first_name},", 12)
    );
    // (The fork, owner 2026-12-15: a letter sheet, signed by hand once, no typed name under it.)
    assert!(l.closing.is_none() && l.handwritten && !l.typed_name && l.sheet);
}

#[test]
fn his_own_greeting_and_sign_off_are_known() {
    for yes in ["Hi Laurent,", "Hello all!", "Dear Maria,", "Good morning,", "hey,", "Hi,"] {
        assert!(typed_greeting(yes), "{yes}");
    }
    for no in ["Hi there, I wanted to ask you about the invoice we sent last week,", "Hiking was fun,", "Dear", "Thanks,"] {
        assert!(!typed_greeting(no), "{no}");
    }
    for yes in ["Best,", "Kind regards,", "Thanks!", "Cheers", "Many thanks,", "Yours sincerely,"] {
        assert!(typed_sign_off(yes), "{yes}");
    }
    for no in ["Thanks for the files, they arrived.", "Best of luck with the move", "Regarding the invoice,"] {
        assert!(!typed_sign_off(no), "{no}");
    }
    let me = "Jose Miguel Lopez";
    assert!(name_line("Jose Miguel", me) && name_line("jose", me) && name_line("Jose Miguel Lopez", me));
    assert!(!name_line("Call me tomorrow", me) && !name_line("Miguel", me) && !name_line("Jose Miguel Lopez.", me) && !name_line("Jose", ""));
}

#[test]
fn fields_fill_and_unknown_stays() {
    let f = Fields { first_name: "Ana".into(), name: "Ana Lopez".into(), my_name: "Me".into(), date: "8 December 2026".into() };
    assert_eq!(fill("Dear {first_name}, {x} {my_name} {date}", &f), "Dear Ana, {x} Me 8 December 2026");
    assert_eq!(fill("Dear {first_name},", &Fields::default()), "Dear,");
    assert_eq!(fill("Hello {name", &f), "Hello {name");
}

#[test]
fn greeting_counts_recipients() {
    let maria = Address::new("Maria Lopez", "m@x.test");
    let john = Address::new("John Smith", "j@x.test");
    let ann = Address::new("Ann", "a@x.test");
    assert_eq!(greeting_name(&[], none), "");
    assert_eq!(greeting_name(std::slice::from_ref(&maria), none), "Maria");
    assert_eq!(greeting_name(&[maria.clone(), john.clone()], none), "Maria and John");
    assert_eq!(greeting_name(&[maria, john, ann], none), "all");
}

#[test]
fn first_name_reads_naturally_for_odd_names() {
    assert_eq!(greeting_name(&[Address::new("Doe, Jane", "j@x.test")], none), "Jane");
    // (The fork, owner 2026-12-15: a name, never the whole address before @.)
    assert_eq!(greeting_name(&[Address::new("", "ana.lopez@x.test")], none), "Ana");
    assert_eq!(greeting_name(&[Address::new("", "laurent.gude@x.test")], none), "Laurent");
    assert_eq!(greeting_name(&[Address::new("", "info123@x.test")], none), "Info123");
    assert_eq!(greeting_name(&[Address::new("\"Bob Ray\"", "b@x.test")], none), "Bob");
    let contact = |email: &str| (email == "a@x.test").then(|| "Ana".to_string());
    assert_eq!(greeting_name(&[Address::new("A. Lopez", "a@x.test")], contact), "Ana");
}

#[test]
fn a_broken_style_file_is_skipped() {
    let all = load_all(&[
        ("bad".into(), "name = ".into()),
        ("letter".into(), "name = \"Hijack\"".into()),
        ("odd".into(), "name = \"Odd\"\nscript = \"x\"".into()),
        ("memo".into(), "name = \"Memo\"\nbodyFont = \"Arial\"\nbodySize = 11\ngreeting = \"Hi {first_name},\"".into()),
        ("memo".into(), "name = \"Memo again\"".into()),
    ]);
    assert_eq!(all.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["letter", "memo"]);
    assert_eq!(all[0].name, "Letter");
    assert_eq!((all[1].body_size, all[1].greeting.as_str()), (11, "Hi {first_name},"));
}

#[test]
fn account_writing_round_trips_and_old_files_read() {
    let old: Account = serde_json::from_str(r#"{"id":1,"name":"a","email":"a@x.test","displayName":"A"}"#).unwrap();
    assert!(old.writing.is_default());
    assert_eq!(old.writing.closing(), DEFAULT_CLOSING);
    assert!(!serde_json::to_string(&old).unwrap().contains("writing"));

    let mut set = old.clone();
    set.writing = AccountWriting {
        new_mail: "letter".into(),
        font: "Ink Free".into(),
        closing: "Yours sincerely,".into(),
        picture: Some(HandPicture { data: Arc::new(vec![0x89, b'P', b'N', b'G']), drawn: drawn_key("Ink Free", "A") }),
    };
    let back: Account = serde_json::from_str(&serde_json::to_string(&set).unwrap()).unwrap();
    assert_eq!(back.writing, set.writing);
    assert_eq!(back.writing.closing(), "Yours sincerely,");
}
