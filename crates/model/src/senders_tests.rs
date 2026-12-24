// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An account's other sender addresses (#797): kept in its file, checked, and which of them a
//! reply is from.

use crate::{Account, AccountKind, Address, Mailbox, Message, SenderAddress};

fn sender(email: &str, name: &str) -> SenderAddress {
    SenderAddress { email: email.into(), display_name: name.into(), ..Default::default() }
}

/// An IMAP account (`ada@example.org`, "Ada Lovelace") with two other sender addresses.
fn ada() -> Account {
    Account {
        id: 1,
        email: "ada@example.org".into(),
        display_name: "Ada Lovelace".into(),
        kind: AccountKind::Imap,
        sender_addresses: vec![sender("Support@Product.example", "Product Support"), sender("ada@company.example", "")],
        ..Default::default()
    }
}

fn to(list: &[&str]) -> Vec<Address> {
    list.iter().map(|a| Address::new("", *a)).collect()
}

#[test]
fn the_list_round_trips_and_junk_in_a_file_is_dropped() {
    let mut mb = Mailbox::with_local_account("Ada", "ada@example.org");
    let id = mb.add_account(ada());
    let json = serde_json::to_string(&mb).unwrap();
    assert!(
        json.contains(r#""senderAddresses":[{"email":"Support@Product.example","displayName":"Product Support","kind":"alias"},{"email":"ada@company.example","kind":"alias"}]"#),
        "{json}"
    );
    let again: Mailbox = serde_json::from_str(&json).unwrap();
    assert_eq!(again.account(id).unwrap().sender_addresses, ada().sender_addresses);
    // An entry that isn't one is left out; the rest of the account reads as it was.
    let junk = json.replace(r#"{"email":"ada@company.example","kind":"alias"}"#, r#"42,{"email":["x"]},{"email":"ada@company.example"}"#);
    let again: Mailbox = serde_json::from_str(&junk).unwrap();
    assert_eq!(again.account(id).unwrap().sender_addresses, ada().sender_addresses);
    // Something that isn't a list at all is none.
    let junk = json.replace(r#""senderAddresses":["#, r#""senderAddresses":"no","x":["#);
    let again: Mailbox = serde_json::from_str(&junk).unwrap();
    assert!(again.account(id).unwrap().sender_addresses.is_empty());
}

#[test]
fn a_reply_is_from_the_address_the_original_was_sent_to() {
    let a = ada();
    let from = |m: &Message| a.reply_from(m);
    let customer = Address::new("Customer", "customer@example.net");
    // To, in any letter case.
    let m = Message { from: customer.clone(), to: to(&["SUPPORT@product.example"]), ..Default::default() };
    assert_eq!(from(&m), "Support@Product.example");
    // Cc.
    let m = Message { from: customer.clone(), to: to(&["someone@example.net"]), cc: to(&["ada@company.example"]), ..Default::default() };
    assert_eq!(from(&m), "ada@company.example");
    // The first of the account's addresses found: To before Cc, the account's own included.
    let m = Message { from: customer.clone(), to: to(&["ada@example.org", "support@product.example"]), ..Default::default() };
    assert_eq!(from(&m), "");
    let m = Message { from: customer.clone(), to: to(&["support@product.example"]), cc: to(&["ada@example.org"]), ..Default::default() };
    assert_eq!(from(&m), "Support@Product.example");
    // A message the owner sent from one is answered from it.
    let m = Message { from: Address::new("", "ada@company.example"), to: to(&["customer@example.net"]), ..Default::default() };
    assert_eq!(from(&m), "ada@company.example");
    // Plus-addressing matches only as it is kept.
    let m = Message { from: customer.clone(), to: to(&["support+urgent@product.example"]), ..Default::default() };
    assert_eq!(from(&m), "");
    // Nothing of the account's: its own address.
    let m = Message { from: customer.clone(), to: to(&["list@example.net"]), ..Default::default() };
    assert_eq!(from(&m), "");
}

#[test]
fn a_planted_delivery_header_lower_down_never_picks_the_reply_address() {
    let a = ada();
    let headers = |list: &[(&str, &str)]| list.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect::<Vec<_>>();
    let customer = Address::new("Customer", "customer@example.net");
    // The server wrote the main address on top; a value the sender planted below must not win.
    let m = Message {
        from: customer.clone(),
        headers: headers(&[
            ("X-Original-To", "ada@example.org"),
            ("X-Original-To", "ada@company.example"),
            ("Delivered-To", "support@product.example"),
        ]),
        ..Default::default()
    };
    assert_eq!(a.reply_from(&m), "");
    // The same for Delivered-To alone.
    let m = Message {
        from: customer.clone(),
        headers: headers(&[("Delivered-To", "ada@example.org"), ("delivered-to", "ada@company.example")]),
        ..Default::default()
    };
    assert_eq!(a.reply_from(&m), "");
    // A topmost value that is no sender address of the account is not looked past either.
    let m = Message {
        from: customer.clone(),
        headers: headers(&[("X-Original-To", "list@example.net"), ("X-Original-To", "ada@company.example")]),
        ..Default::default()
    };
    assert_eq!(a.reply_from(&m), "");
    // A server that writes only Delivered-To (the main address, on top): an X-Original-To below it
    // came with the message.
    let m = Message {
        from: customer.clone(),
        headers: headers(&[("Delivered-To", "ada@example.org"), ("X-Original-To", "ada@company.example")]),
        ..Default::default()
    };
    assert_eq!(a.reply_from(&m), "");
    // The topmost alias still wins.
    let m = Message {
        from: customer,
        headers: headers(&[("X-Original-To", "support@product.example"), ("X-Original-To", "ada@company.example")]),
        ..Default::default()
    };
    assert_eq!(a.reply_from(&m), "Support@Product.example");
}

#[test]
fn delivery_headers_below_a_received_header_are_never_read() {
    let a = ada();
    let headers = |list: &[(&str, &str)]| list.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect::<Vec<_>>();
    let customer = Address::new("Customer", "customer@example.net");
    // A server that writes no delivery header: the one below the Received lines came with the message.
    let m = Message {
        from: customer.clone(),
        headers: headers(&[("Received", "from a"), ("Received", "from b"), ("X-Original-To", "ada@company.example")]),
        ..Default::default()
    };
    assert_eq!(a.reply_from(&m), "");
    // A server that writes only Delivered-To, with an internal address that is neither the main
    // nor a sender address: the X-Original-To below its Received line is not looked at.
    let m = Message {
        from: customer.clone(),
        headers: headers(&[("Delivered-To", "ada@mail.internal.example"), ("Received", "from a"), ("X-Original-To", "ada@company.example")]),
        ..Default::default()
    };
    assert_eq!(a.reply_from(&m), "");
    // Above the first Received, an alias is still found.
    let m = Message {
        from: customer,
        headers: headers(&[("X-Original-To", "support@product.example"), ("Received", "from a"), ("X-Original-To", "ada@company.example")]),
        ..Default::default()
    };
    assert_eq!(a.reply_from(&m), "Support@Product.example");
}
