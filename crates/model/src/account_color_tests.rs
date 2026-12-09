// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An account's colour (#893): kept in the mailbox file, read from a file from before there was
//! one, and given to a new account from the palette.

use crate::*;

/// A colour is written with its account and read back as it was; none is not written at all.
#[test]
fn an_accounts_colour_is_kept_in_the_file() {
    let mut mb = Mailbox::with_local_account("Ada Lovelace", "ada@example.org");
    let work = mb.add_account(Account { email: "ada@work.example".into(), color: Some(Rgb(0x2E, 0x8B, 0x57)), ..Default::default() });
    let text = serde_json::to_string(&mb).unwrap();
    let back: Mailbox = serde_json::from_str(&text).unwrap();
    assert_eq!(back.account(work).unwrap().color, Some(Rgb(0x2E, 0x8B, 0x57)));
    assert_eq!(back.accounts[0].color, None);
    let first = serde_json::to_value(&mb.accounts[0]).unwrap();
    assert!(first.get("color").is_none(), "{first}");
}

/// A row's origin colour is the account's own (unlightened) unless one of its own was chosen; an
/// alias's own colour wins over both, and an account with neither keeps the palette colour of its
/// stable id.
#[test]
fn rows_follow_the_accounts_colour_until_one_is_chosen() {
    let green = Rgb(0x2E, 0x8B, 0x57);
    let mut account = Account { id: 3, color: Some(green), ..Default::default() };
    assert_eq!(account.effective_row_color(), green);
    let chosen = Rgb(232, 212, 250);
    account.row_color = Some(chosen);
    assert_eq!(account.effective_row_color(), chosen);
    account.alias_row_colors.insert("shop@example.org".into(), Rgb(213, 238, 220));
    assert_eq!(account.origin_row_color(Some("Shop@Example.org")), Rgb(213, 238, 220));
    assert_eq!(account.origin_row_color(Some("other@example.org")), chosen);
    let plain = Account { id: 3, ..Default::default() };
    assert_eq!(plain.effective_row_color(), ACCOUNT_ROW_COLORS[3]);
}

/// The default origin palette is saturated and distinct: no near-white pastel, no two alike.
#[test]
fn default_origin_palette_is_saturated_and_distinct() {
    for (i, c) in ACCOUNT_ROW_COLORS.iter().enumerate() {
        let (max, min) = (c.0.max(c.1).max(c.2), c.0.min(c.1).min(c.2));
        assert!(max - min >= 80, "{} is not saturated", c.hex());
        assert!(min < 0xB0, "{} is too pale", c.hex());
        for other in &ACCOUNT_ROW_COLORS[i + 1..] {
            let d = (i32::from(c.0) - i32::from(other.0)).abs()
                + (i32::from(c.1) - i32::from(other.1)).abs()
                + (i32::from(c.2) - i32::from(other.2)).abs();
            assert!(d >= 90, "{} and {} are too alike", c.hex(), other.hex());
        }
    }
}
