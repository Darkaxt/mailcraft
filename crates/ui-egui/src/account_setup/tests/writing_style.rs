// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Account Settings › Writing style: the style new mail starts in, the handwriting font and the
//! closing, saved through `account.writingStyle`; without a handwriting font it says so.

use super::*;
use crate::font_index::FontIndex;

const THEMES: [&str; 2] = ["light", "dark"];

fn settings(theme: &str) -> (Harness<'static, MailApp>, Id) {
    let mut a = app(true);
    a.execute("ui.theme", json!({"value": theme})).unwrap();
    let server = json!({"email": "noor@lumen.example", "displayName": "Noor Haddad", "incoming": {"host": "imap.lumen.example"}, "outgoing": {"host": "smtp.lumen.example"}});
    let id = a.execute("account.add", server).unwrap()["id"].as_u64().unwrap();
    let mut h = open(a, json!({"id": id}));
    // No handwriting font here, whatever this computer has.
    crate::fonts::Store::use_index(&h.ctx, FontIndex::default());
    h.run_steps(3);
    (h, id)
}

#[test]
fn account_settings_set_the_default_style_closing_and_font() {
    for theme in THEMES {
        let (mut h, id) = settings(theme);
        assert!(says(&h, "Writing style for new mail"), "{theme}");
        let writing = wizard_mut(&mut h).writing.as_mut().expect("the section is there");
        assert!(!writing.changed());
        writing.now = writing::Prefs { new_mail: "letter".into(), font: "Ink Free".into(), closing: "Yours sincerely,".into() };
        h.run_steps(3);
        click(&mut h, "Save");
        let w = &h.state().session.mailbox.account(id).unwrap().writing;
        assert_eq!((w.new_mail.as_str(), w.font.as_str(), w.closing()), ("letter", "Ink Free", "Yours sincerely,"), "{theme}");
    }
}

#[test]
fn no_handwriting_font_says_so() {
    for theme in THEMES {
        let (h, _) = settings(theme);
        assert!(says(&h, "No handwriting font is installed"), "{theme}");
    }
}
