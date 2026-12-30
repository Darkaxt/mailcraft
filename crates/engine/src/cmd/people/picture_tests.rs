// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A contact's picture through the commands: imported from a card, said to exist (never handed
//! over) to an agent, kept by an edit, a merge and a server's download, written back on export.

use mailcraft_model::{Contact, ContactPicture, Labeled};
use serde_json::{Value, json};

use crate::Session;
use crate::cmd::base64_encode;

const NOW: i64 = 1_790_000_000;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0";

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn session() -> Session {
    Session::at(crate::sample::mailbox(NOW, 0), NOW, 0)
}

fn pictured(first: &str) -> Contact {
    Contact {
        first: first.into(),
        last: "Quill".into(),
        emails: vec![Labeled::new("work", format!("{}@example.org", first.to_lowercase()))],
        picture: ContactPicture::new(PNG.to_vec()),
        ..Default::default()
    }
}

#[test]
fn a_cards_photo_comes_in_and_an_agent_is_told_of_it_not_given_it() {
    let mut s = session();
    let card = format!(
        "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ines Quill\r\nEMAIL:ines@example.org\r\nPHOTO;ENCODING=b;TYPE=PNG:{}\r\nEND:VCARD\r\n",
        base64_encode(PNG)
    );
    let answer = run(&mut s, "file.import", json!({"name": "ines.vcf", "data": base64_encode(card.as_bytes())}));
    assert_eq!(answer["format"], "vcf");
    let id = s.sel.contact.unwrap();
    assert_eq!(s.mailbox.contact(id).and_then(|c| c.picture.as_ref()).map(|p| p.data.as_slice()), Some(PNG));
    let got = run(&mut s, "people.get", json!({"id": id}));
    assert_eq!(got["picture"], json!({"type": "image/png", "bytes": PNG.len()}));
    let listed = run(&mut s, "people.list", json!({"query": "ines"}));
    assert_eq!(listed["contacts"][0]["hasPicture"], true);
    // The bytes are in neither answer.
    let png64 = base64_encode(PNG);
    assert!(!got.to_string().contains(&png64) && !listed.to_string().contains(&png64));
    // A contact without one says so.
    let other = s.mailbox.add_contact(Contact { first: "Plain".into(), ..Default::default() });
    assert_eq!(run(&mut s, "people.get", json!({"id": other}))["picture"], Value::Null);
}

/// The owner's cards carry the picture; an agent's never do, whichever way it has one written: it
/// could read the bytes out of the file or the attachment.
#[test]
fn an_agents_cards_are_without_the_picture() {
    let mut s = session();
    let id = s.mailbox.add_contact(pictured("Ines"));
    let png64 = base64_encode(PNG);
    for agent in [false, true] {
        let mut cards = Vec::new();
        for (command, params) in [("file.exportContacts", json!({"ids": [id]})), ("file.exportContacts", json!({}))] {
            s.agent = agent.then(Vec::new);
            let answer = run(&mut s, command, params);
            s.agent = None;
            cards.push(crate::cmd::base64_decode(answer["data"].as_str().unwrap()).unwrap());
        }
        for command in ["people.forward", "insert.businessCard"] {
            if command == "insert.businessCard" {
                run(&mut s, "mail.new", json!({}));
            }
            s.agent = agent.then(Vec::new);
            run(&mut s, command, json!({"id": id}));
            s.agent = None;
            cards.push(s.compose.as_ref().unwrap().attachments[0].data.to_vec());
            run(&mut s, "compose.discard", json!({}));
        }
        for card in cards {
            let card = String::from_utf8(card).unwrap().replace("\r\n ", "");
            assert!(card.contains("ines@example.org"), "{card}");
            assert_eq!((card.contains("PHOTO"), card.contains(&png64)), (!agent, !agent), "{card}");
        }
    }
    assert!(s.mailbox.contact(id).unwrap().picture.is_some(), "the contact keeps it");
}
