// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The request writer, the reader, the judgement of answers, and the client against the strict
//! stand-in.

use crate::standin::{AUTHORIZATION, Hostile, StandIn, block_on};
use crate::*;

const URL: &str = "http://127.0.0.1:1/EWS/Exchange.asmx";

fn secret() -> Secret {
    Secret::new(AUTHORIZATION)
}

fn client() -> Client {
    Client::new(URL, secret()).unwrap()
}

fn check(standin: &StandIn) -> Result<FolderInfo, Error> {
    block_on(client().check(standin)).unwrap()
}

// ---- the client against the stand-in ----

#[test]
fn the_inbox_can_be_had() {
    let standin = StandIn::new();
    let inbox = check(&standin).unwrap();
    assert_eq!(inbox.display_name, "Inbox");
    assert_eq!((inbox.total_count, inbox.unread_count, inbox.child_folder_count), (Some(12), Some(3), Some(0)));
    assert_eq!(inbox.change_key.as_deref(), Some("AQAAAA=="));
    let state = standin.state();
    assert_eq!(state.requests.len(), 1);
    assert_eq!((state.requests[0].operation.as_str(), state.requests[0].status), ("GetFolder", 200));
    assert!(state.writes.is_empty());
}

#[test]
fn a_wrong_credential_is_unauthorized() {
    let standin = StandIn::new();
    let client = Client::new(URL, Secret::new("Basic bm9wZTpub3Bl")).unwrap();
    assert_eq!(block_on(client.check(&standin)).unwrap(), Err(Error::Unauthorized));
}

#[test]
fn a_busy_server_says_how_long_and_is_believed_only_so_far() {
    let standin = StandIn::new();
    standin.state().busy = (1, 2_500);
    assert_eq!(check(&standin), Err(Error::Busy { back_off_ms: 2_500 }));
    assert!(check(&standin).is_ok());
    standin.state().busy = (1, u64::MAX);
    assert_eq!(check(&standin), Err(Error::Busy { back_off_ms: error::MAX_BACK_OFF_MS }));
}

#[test]
fn hostile_answers_are_errors_never_panics() {
    for (how, expected) in [
        (Hostile::Dtd, Error::Malformed),
        (Hostile::CutShort, Error::Malformed),
        (Hostile::NotXml, Error::Malformed),
        (Hostile::Deep, Error::Malformed),
        (Hostile::Huge, Error::TooLarge),
        (Hostile::Fault, Error::Server(ResponseCode::Other(String::new()))),
        (Hostile::TooFew, Error::Unexpected),
    ] {
        let standin = StandIn::new();
        standin.state().hostile = Some(how);
        assert_eq!(check(&standin), Err(expected), "{how:?}");
    }
}

// ---- the request ----

#[test]
fn nothing_written_can_break_out_of_its_place() {
    let nasty = "a\r\nX-Injected: 1\0</t:BaseShape><m:Evil/>\"'&";
    let element = Element::new("m:Op\r\n<x").attr("Na\nme", nasty).text(nasty).child(Element::new("t:Child").text(nasty));
    let text = element.write();
    // (A line feed in a text stays; a carriage return is a reference; an attribute has neither.)
    assert!(!text.contains(['\r', '\0']), "{text:?}");
    let attribute = text.split_once("Name=\"").and_then(|(_, rest)| rest.split_once('"')).map(|(value, _)| value).unwrap_or_default();
    assert!(!attribute.is_empty() && !attribute.contains(['\r', '\n', '\0']), "{text:?}");
    assert!(!text.contains("<m:Evil/>") && !text.contains("<x"));
    // What is written reads back as the one element, holding the text as text.
    let tree = xml::parse(soap::envelope(Version::default(), &element).as_bytes()).unwrap();
    let op = &tree.child_in(soap::SOAP, "Body").unwrap().children[0];
    assert_eq!(op.name, "Opx");
    assert!(op.text.contains("</t:BaseShape><m:Evil/>"));
    assert_eq!(op.children.len(), 1);
    let secret = Secret::new("Basic abc\r\nX-Injected: 1");
    assert_eq!(secret.expose(), "Basic abcX-Injected: 1");
    assert_eq!(format!("{secret:?}"), "Secret(<redacted>)");
}

#[test]
fn credentials_and_ids_are_not_in_debug_output() {
    let request = client().request(&GetFolder::new(&[DistinguishedFolder::Inbox]).element()).unwrap();
    let shown = format!("{request:?} {:?} {:?}", client(), FolderId::new("AAMkSecretId").unwrap());
    assert!(!shown.contains("standin.ews") && !shown.contains("SecretId") && !shown.contains("127.0.0.1"), "{shown}");
}

// ---- the stand-in holds a request to the schema ----

// ---- the reader's cost ----

#[test]
fn a_flood_of_elements_with_a_wide_namespace_costs_a_small_multiple_of_the_body() {
    // 1.6 MB: a namespace of 2,000 characters and 399,000 empty elements. Held as the nodes
    // would be (a copy of the namespace on each), this took 870 MB.
    let flood = format!("<a xmlns=\"{}\">{}</a>", "n".repeat(2_000), "<b/>".repeat(399_000));
    assert!(flood.len() > 1_500_000);
    assert_eq!(xml::parse(flood.as_bytes()).unwrap_err(), xml::Malformed);
    // The budget is a small multiple of the body, and has an end.
    assert!(xml::budget(flood.len()) < 30 * 1024 * 1024);
    assert_eq!(xml::budget(usize::MAX), 64 * 1024 * 1024);
    // What fits holds the namespace once: the nodes point to the one copy.
    let fits = format!("<a xmlns=\"{}\">{}</a>", "n".repeat(2_000), "<b>x</b>".repeat(1_000));
    let tree = xml::parse(fits.as_bytes()).unwrap();
    assert_eq!(tree.children.len(), 1_000);
    assert!(tree.children.iter().all(|child| std::sync::Arc::ptr_eq(&child.namespace, &tree.namespace)));
}

#[test]
fn what_xml_forbids_never_reaches_the_tree() {
    let tree = xml::parse("<a b=\"1&#2;2&#x1B;3\u{1}4\">x&#1;y&#x1B;z\u{1}w\u{FFFE}\u{FFFF}&#xFFFE;v\tu\n</a>".as_bytes()).unwrap();
    assert_eq!(tree.text, "xyzwv\tu\n");
    assert_eq!(tree.attribute("b"), Some("1234"));
    // ... nor into what a caller reads from an answer.
    let body = "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><m:GetFolderResponse xmlns:m=\"http://schemas.microsoft.com/exchange/services/2006/messages\" xmlns:t=\"http://schemas.microsoft.com/exchange/services/2006/types\"><m:ResponseMessages>\
        <m:GetFolderResponseMessage ResponseClass=\"Success\"><m:ResponseCode>NoError</m:ResponseCode><m:Folders><t:Folder><t:FolderId Id=\"AbC\"/><t:DisplayName>In&#1;bo&#x1B;x\u{2}</t:DisplayName></t:Folder></m:Folders></m:GetFolderResponseMessage>\
        </m:ResponseMessages></m:GetFolderResponse></s:Body></s:Envelope>";
    let reply = Reply::parse(body.as_bytes()).unwrap();
    let got = GetFolder::new(&[DistinguishedFolder::Inbox]).answer(&reply).unwrap().remove(0).unwrap();
    assert_eq!(got.display_name, "Inbox");
}

// ---- busy servers ----

// ---- text and fields ----

// ---- the stand-in, further ----

// ---- the second review ----

/// Whether every vector in the tree holds exactly what it has in it.
fn tight(node: &xml::Node) -> bool {
    node.children.capacity() == node.children.len()
        && node.namespaces.capacity() == node.namespaces.len()
        && node.attributes.capacity() == node.attributes.len()
        && node.text.capacity() == node.text.len()
        && node.children.iter().all(tight)
}

// ---- real answers fit ----
