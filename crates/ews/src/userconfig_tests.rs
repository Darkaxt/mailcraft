// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The signature read from the options of Outlook on the web (#484): the request as the schema has
//! it, the reader over answers made by hand (the shape Exchange Server 2019 answered with, and
//! hostile ones), and the whole round trip against the strict stand-in.

use mailcraft_model::sync::{EwsSignature, MAX_SIGNATURE_HTML, MAX_SIGNATURE_TEXT};

use crate::standin::{AUTHORIZATION, StandIn, block_on, response};
use crate::standin_mail::ok_message;
use crate::*;

const URL: &str = "http://127.0.0.1:1/EWS/Exchange.asmx";

fn client() -> Client {
    Client::new(URL, Secret::new(AUTHORIZATION)).unwrap()
}

fn entry(key: &str, kind: &str, values: &[&str]) -> (String, String, Vec<String>) {
    (key.to_owned(), kind.to_owned(), values.iter().map(|v| (*v).to_owned()).collect())
}

/// What the stand-in answers to the request, read.
fn asked(standin: &StandIn) -> Result<Option<EwsSignature>, Error> {
    let op = GetUserOptions;
    let reply = block_on(client().call(standin, &op.element())).unwrap()?;
    op.answer(&reply)
}

/// A reply made by hand: the `dictionary` in the shape the server wrote it.
fn read(dictionary: &str) -> Result<Option<EwsSignature>, Error> {
    let inner = format!(
        "<m:UserConfiguration><t:UserConfigurationName Name=\"OWA.UserOptions\"/><t:Dictionary>{dictionary}</t:Dictionary></m:UserConfiguration>"
    );
    let body = response("GetUserConfiguration", &ok_message("GetUserConfiguration", &inner));
    GetUserOptions.answer(&Reply::parse(body.as_bytes()).unwrap())
}

fn dictionary_entry(key: &str, kind: &str, value: &str) -> String {
    format!(
        "<t:DictionaryEntry><t:DictionaryKey><t:Type>String</t:Type><t:Value>{key}</t:Value></t:DictionaryKey>\
         <t:DictionaryValue><t:Type>{kind}</t:Type><t:Value>{value}</t:Value></t:DictionaryValue></t:DictionaryEntry>"
    )
}

#[test]
fn a_signature_the_owner_saved_is_read_with_when_the_server_adds_it() {
    let standin = StandIn::new();
    standin.state().user_options = Some(vec![
        entry("timezone", "String", &["Central Standard Time"]),
        entry("FavoriteFolders", "StringArray", &["AAA=", "BBB="]),
        entry("signaturehtml", "String", &["<div>Ada Lovelace<br><b>Analytical Engines</b></div>"]),
        entry("signaturetext", "String", &["Ada Lovelace\nAnalytical Engines"]),
        entry("autoaddsignature", "Boolean", &["true"]),
        entry("autoaddsignatureonreply", "Boolean", &["false"]),
    ]);
    let found = asked(&standin).unwrap().unwrap();
    assert_eq!(found.html, "<div>Ada Lovelace<br><b>Analytical Engines</b></div>");
    assert_eq!(found.text, "Ada Lovelace\nAnalytical Engines");
    assert_eq!((found.on_new, found.on_reply), (true, false));
    assert!(standin.state().writes.is_empty(), "reading changes nothing");
}

#[test]
fn a_signature_past_the_sizes_is_none_never_a_cut_one() {
    let big_html = "x".repeat(MAX_SIGNATURE_HTML + 1);
    let standin = StandIn::new();
    standin.state().user_options = Some(vec![entry("signaturehtml", "String", &[&big_html])]);
    assert_eq!(asked(&standin), Ok(None));
    let big_text = "y".repeat(MAX_SIGNATURE_TEXT + 1);
    standin.state().user_options = Some(vec![entry("signaturetext", "String", &[&big_text])]);
    assert_eq!(asked(&standin), Ok(None));
    // At the limit it is taken: the reader's text cap for a dictionary value has room for it.
    let at_limit = "z".repeat(MAX_SIGNATURE_HTML);
    standin.state().user_options = Some(vec![entry("signaturehtml", "String", &[&at_limit])]);
    assert_eq!(asked(&standin).unwrap().map(|s| s.html.len()), Some(MAX_SIGNATURE_HTML));
}

#[test]
fn a_dictionary_of_thousands_of_entries_is_looked_at_up_to_a_bound() {
    let many: String = (0..5_000).map(|n| dictionary_entry(&format!("Option{n}"), "String", "v")).collect();
    let past = dictionary_entry("signaturetext", "String", "late");
    assert_eq!(read(&format!("{many}{past}")), Ok(None), "the signature is past the entries looked at");
    assert_eq!(read(&dictionary_entry("signaturetext", "String", "early")).unwrap().unwrap().text, "early");
}
