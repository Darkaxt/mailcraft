// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #30 part 7: Encrypt in a message being written, an account's Encrypt when every recipient has a
//! key, the stop when one has none, the sign-then-encrypt choice of form, drafts that stay on this
//! computer, and what an agent may do. Invented people; the keys are made in the S/MIME and
//! OpenPGP crates' tests (`testdata/`) and imported as the owner would.

use mailcraft_model::digital_signature::SignatureFormat;
use mailcraft_model::public_keys::{KeySource, PublicKey};
use mailcraft_model::sync::SyncResult;
use mailcraft_model::{FolderKind, Id, Message, Original};
use serde_json::{Value, json};

use crate::Session;
use crate::agent::{self, Access};
use crate::cmd::account::sync_request;
use crate::cmd::encrypting::{Will, will_encrypt};

/// After the keys were made, before they expire (2030).
const NOW: i64 = 1_900_000_000;
const SMIME_MAYA: &[u8] = include_bytes!("../../../smime/testdata/maya.enc.der");
const SMIME_OWNER: &[u8] = include_bytes!("../../../smime/testdata/owner.enc.der");
const SMIME_KIT: &[u8] = include_bytes!("../../../smime/testdata/kit.enc.der");
const PGP_MAYA: &str = include_str!("../../../openpgp/testdata/maya.enc.asc");
const SIGN_FP: &str = "abababababababababababababababababababababababababababababababab";

fn b64(bytes: &[u8]) -> String {
    mailcraft_charset::base64::STANDARD.encode(bytes)
}

fn imap() -> (Session, Id) {
    let mut s = Session::empty();
    s.clock.now = Some(NOW);
    let a = s.run("account.add", &json!({"email": "ada@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    (s, a)
}

fn import(s: &mut Session, data: &[u8]) {
    s.run("keys.import", &json!({"data": b64(data)})).unwrap();
}

fn write(s: &mut Session, a: Id, to: &str) {
    s.run("mail.new", &json!({"to": to, "subject": "Rota", "account": a})).unwrap();
}

fn sign_key(s: &mut Session, a: Id, format: &str) {
    s.run("account.setSigning", &json!({"account": a, "key": {"format": format, "fingerprint": SIGN_FP, "label": "Ada"}})).unwrap();
}

fn outbox_message(s: &Session, a: Id, id: Id) -> Message {
    sync_request(s, a).unwrap().outbox.into_iter().find(|m| m.id == id).unwrap()
}

#[test]
fn a_message_sent_with_encrypt_on_carries_every_recipients_key_and_the_owners() {
    let (mut s, a) = imap();
    import(&mut s, SMIME_MAYA);
    import(&mut s, SMIME_OWNER);
    write(&mut s, a, "maya@lumen.example");
    let on = s.run("compose.encrypt", &json!({})).unwrap();
    assert_eq!(on["encrypt"], json!(true), "toggled on from the account's default, off");
    assert_eq!(on["form"], json!("smime"));
    let id = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
    let m = outbox_message(&s, a, id);
    let to = m.encrypt_with.expect("encrypted at Send");
    assert_eq!(to.format, SignatureFormat::Smime);
    let named: Vec<(&str, bool)> = to.recipients.iter().map(|r| (r.address.as_str(), r.own)).collect();
    assert_eq!(named, [("maya@lumen.example", false), ("ada@mail.example", true)]);
    assert_eq!(to.recipients[0].key.as_slice(), SMIME_MAYA);
    assert!(!to.own_wanted(), "the store had the owner's own key");
    assert!(m.sign_with.is_none());
}

#[test]
fn a_recipient_without_a_key_stops_the_send_and_is_named() {
    let (mut s, a) = imap();
    import(&mut s, SMIME_MAYA);
    write(&mut s, a, "maya@lumen.example; kit@lumen.example");
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    let e = s.run("compose.send", &json!({})).unwrap_err().to_string();
    assert!(e.contains("kit@lumen.example") && !e.contains("maya@lumen.example"), "{e}");
    assert!(e.contains("send it unencrypted"), "{e}");
    assert!(s.compose.is_some(), "the message is still being written");
    assert!(sync_request(&s, a).unwrap().outbox.is_empty(), "nothing was queued");
    // The answer of Encrypt itself names them too, for whoever is asking.
    let on = s.run("compose.encrypt", &json!({"value": true})).unwrap();
    assert_eq!(on["missing"], json!(["kit@lumen.example"]));
    // Remove takes them off, and the message then goes.
    assert_eq!(s.run("compose.removeRecipients", &json!({"addresses": ["KIT@lumen.example"]})).unwrap()["removed"], json!(1));
    assert_eq!(s.compose.as_ref().unwrap().to, "maya@lumen.example");
    let id = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
    assert!(outbox_message(&s, a, id).encrypt_with.is_some());
}

/// CodeRabbit on #1116: under an account's Encrypt when every recipient has a key, a message past
/// a limit of what is Encrypted, every recipient keyed, is refused (never sent in the clear for
/// the limit alone), and its draft stays on this computer; one with a recipient without a key
/// goes as before.
#[test]
fn a_message_past_an_encryption_limit_is_refused_not_sent_clear() {
    let (mut s, a) = imap();
    s.run("account.setEncryption", &json!({"account": a, "whenPossible": true})).unwrap();
    import(&mut s, SMIME_MAYA);
    let maya = s.mailbox.public_keys.of("maya@lumen.example").first().cloned().unwrap();
    let blind: Vec<String> = (0..=mailcraft_model::encrypting::MAX_BLIND).map(|n| format!("r{n}@lumen.example")).collect();
    for b in &blind {
        s.mailbox.public_keys.add(b, maya.clone());
    }
    write(&mut s, a, "maya@lumen.example");
    s.compose.as_mut().unwrap().bcc = blind.join("; ");
    assert!(matches!(will_encrypt(&s, s.compose.as_ref().unwrap()), Will::Refused(_)));
    assert!(crate::cmd::encrypting::keeps_draft_here(&s, s.compose.as_ref().unwrap()));
    assert!(s.run("compose.send", &json!({})).is_err(), "refused, not sent in the clear");
    // The same draft past the limit, one Bcc recipient's key taken away: it goes unencrypted under
    // the setting, as any message with a recipient without a key, and isn't kept here (CodeRabbit
    // on #1116: the keys are read, not the draft refused for its size alone).
    s.mailbox.public_keys.remove("r0@lumen.example", &maya.fingerprint);
    let will = will_encrypt(&s, s.compose.as_ref().unwrap());
    assert!(matches!(&will, Will::ClearBecause { addresses } if addresses == &["r0@lumen.example"]), "{will:?}");
    assert!(!crate::cmd::encrypting::keeps_draft_here(&s, s.compose.as_ref().unwrap()));
}

#[test]
fn the_form_follows_the_key_it_is_signed_with_and_the_keys_the_recipients_have() {
    let (mut s, a) = imap();
    // Maya has an OpenPGP key only; Kit an S/MIME certificate only.
    import(&mut s, PGP_MAYA.as_bytes());
    import(&mut s, SMIME_KIT);
    write(&mut s, a, "maya@lumen.example");
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    let Will::Encrypted { to, .. } = will_encrypt(&s, s.compose.as_ref().unwrap()) else { panic!("encrypted") };
    assert_eq!(to.format, SignatureFormat::OpenPgp, "the form every recipient has a key for");
    // Signed with an S/MIME key, the signed part goes inside: it is encrypted as S/MIME, and
    // Maya's OpenPGP key isn't one it can use.
    sign_key(&mut s, a, "smime");
    s.run("compose.sign", &json!({"value": true})).unwrap();
    assert_eq!(
        will_encrypt(&s, s.compose.as_ref().unwrap()),
        Will::Missing { format: SignatureFormat::Smime, addresses: vec!["maya@lumen.example".to_string()] }
    );
    // Both recipients: whichever form the signature is in is the form it is encrypted in.
    s.run("compose.set", &json!({"to": "kit@lumen.example"})).unwrap();
    let Will::Encrypted { to, .. } = will_encrypt(&s, s.compose.as_ref().unwrap()) else { panic!("encrypted") };
    assert_eq!(to.format, SignatureFormat::Smime);
    let id = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
    let m = outbox_message(&s, a, id);
    assert!(m.sign_with.is_some() && m.encrypt_with.is_some(), "sign, then encrypt");
}

/// CodeRabbit on #1116: a key that expires within the hour is no key from its last second on,
/// asked earlier in the same hour or not.
#[test]
fn a_key_is_no_key_from_the_second_it_expires() {
    let (mut s, a) = imap();
    import(&mut s, SMIME_MAYA);
    let ends = mailcraft_smime::import::certificate_info(SMIME_MAYA).unwrap().not_after;
    // Its last second (valid through it, RFC 5280 §4.1.2.5), and the next, in one hour.
    let before = ends;
    let after = ends + 1;
    assert_eq!(before.div_euclid(3_600), after.div_euclid(3_600), "within one hour");
    write(&mut s, a, "maya@lumen.example");
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    s.clock.now = Some(before);
    assert!(matches!(will_encrypt(&s, s.compose.as_ref().unwrap()), Will::Encrypted { .. }));
    s.clock.now = Some(after);
    assert!(matches!(will_encrypt(&s, s.compose.as_ref().unwrap()), Will::Missing { .. }));
    // Asked for each second as it is, whichever order the clock goes in (CodeRabbit on #1116).
    for (at, ok) in [(before - 1800, true), (after, false), (before, true), (after + 60, false), (before - 1, true)] {
        s.clock.now = Some(at);
        assert_eq!(matches!(will_encrypt(&s, s.compose.as_ref().unwrap()), Will::Encrypted { .. }), ok, "at {at}");
    }
}

#[test]
fn hostile_params_are_refused() {
    let (mut s, a) = imap();
    write(&mut s, a, "kit@lumen.example");
    for junk in [json!({"value": "yes"}), json!({"value": 1}), json!({"extra": true}), json!([1]), json!("x")] {
        assert!(s.run("compose.encrypt", &junk).is_err(), "{junk}");
    }
    for junk in [
        json!({}),
        json!({"addresses": 3}),
        json!({"addresses": [1]}),
        json!({"addresses": "kit@lumen.example"}),
        json!({"addresses": vec!["a"; 1001]}),
    ] {
        assert!(s.run("compose.removeRecipients", &junk).is_err(), "{junk}");
    }
    assert_eq!(s.compose.as_ref().unwrap().to, "kit@lumen.example");
    // Without a message being written, nothing.
    s.run("compose.discard", &json!({})).ok();
    s.compose = None;
    assert!(s.run("compose.encrypt", &json!({})).is_err());
}

#[test]
fn a_draft_with_encrypt_on_stays_on_this_computer() {
    let mut s = Session::empty();
    s.clock.now = Some(NOW);
    let a = s.run("account.add", &json!({"email": "ada@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    // A draft as it always was: put on the server by the next run.
    s.run("mail.new", &json!({"to": "kit@lumen.example", "subject": "Plain", "account": a})).unwrap();
    let plain = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().unwrap();
    assert!(!s.mailbox.message(plain).unwrap().local_only);
    assert!(s.mailbox.message(plain).unwrap().server_draft.as_ref().is_some_and(|d| d.pending));
    assert_eq!(crate::cmd::graph_drafts::pending(&s.mailbox, a), 1);
    s.run("compose.close", &json!({})).unwrap();
    // One with Encrypt on never is.
    s.run("mail.new", &json!({"to": "kit@lumen.example", "subject": "Secret", "account": a})).unwrap();
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    let secret = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().unwrap();
    let m = s.mailbox.message(secret).unwrap();
    assert!(m.local_only && m.server_draft.is_none() && m.encrypt == Some(true));
    assert_eq!(crate::cmd::graph_drafts::pending(&s.mailbox, a), 1, "only the other one waits");
    let (ups, count) = crate::cmd::graph_drafts::draft_changes(&s, a, 10);
    assert_eq!((ups.iter().map(|u| u.message).collect::<Vec<_>>(), count), (vec![plain], 1));
    // Saved again after turning Encrypt off: it may go up.
    s.run("compose.encrypt", &json!({"value": false})).unwrap();
    let again = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().unwrap();
    assert_eq!(again, secret);
    assert!(!s.mailbox.message(again).unwrap().local_only);
    assert!(s.mailbox.message(again).unwrap().server_draft.as_ref().is_some_and(|d| d.pending));
    // Reopened, a draft is still to be Encrypted.
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    s.run("compose.saveDraft", &json!({})).unwrap();
    s.run("compose.close", &json!({})).unwrap();
    s.run("mail.editDraft", &json!({"id": secret})).unwrap();
    assert_eq!(s.compose.as_ref().unwrap().encrypt, Some(true));
}

#[test]
fn a_message_that_arrives_in_the_outbox_otherwise_is_still_encrypted_or_held_back() {
    let (mut s, a) = imap();
    s.run("account.setEncryption", &json!({"account": a, "whenPossible": true})).unwrap();
    import(&mut s, SMIME_MAYA);
    let outbox = s.mailbox.folder_of_kind(a, FolderKind::Outbox).unwrap();
    let queued = |s: &mut Session, to: &str, encrypt: Option<bool>| {
        let m = Message {
            account: a,
            folder: outbox,
            subject: "Again".into(),
            to: vec![mailcraft_model::Address::new("", to)],
            message_id: format!("{to}@mail.example"),
            encrypt,
            ..Default::default()
        };
        s.mailbox.add_message(m).unwrap()
    };
    // Account default, all keys: encrypted (recorded so at the run's start, #2425).
    let one = queued(&mut s, "maya@lumen.example", None);
    crate::cmd::graph_send::hold_kept_encrypted(&mut s, a);
    assert!(outbox_message(&s, a, one).encrypt_with.is_some());
    // Account default, a key missing: as it is.
    let two = queued(&mut s, "kit@lumen.example", None);
    let m = outbox_message(&s, a, two);
    assert!(m.encrypt_with.is_none() && !mailcraft_mime_model::encryption_missing(&m));
    // Asked for, a key missing: nothing decides what it is encrypted to, and no path sends it.
    let three = queued(&mut s, "kit@lumen.example", Some(true));
    let m = outbox_message(&s, a, three);
    assert!(m.encrypt_with.is_none() && mailcraft_mime_model::encryption_missing(&m));
    // Account default, every recipient keyed, past the Bcc limit: refused, so no path sends it
    // in the clear (CodeRabbit on #1116).
    let maya = s.mailbox.public_keys.of("maya@lumen.example").first().cloned().unwrap();
    let four = queued(&mut s, "maya@lumen.example", None);
    let blind: Vec<_> = (0..=mailcraft_model::encrypting::MAX_BLIND).map(|n| format!("r{n}@lumen.example")).collect();
    for b in &blind {
        s.mailbox.public_keys.add(b, maya.clone());
    }
    s.mailbox.message_mut(four).unwrap().bcc = blind.iter().map(|b| mailcraft_model::Address::new("", b)).collect();
    let m = outbox_message(&s, a, four);
    assert!(m.encrypt_with.is_none() && mailcraft_mime_model::encryption_missing(&m));
}

#[test]
fn an_agent_may_turn_encrypt_on_and_never_off() {
    let (mut s, a) = imap();
    write(&mut s, a, "kit@lumen.example");
    let class = |s: &Session, id: &str, params: Value| agent::classify(s, id, &params);
    assert_eq!(class(&s, "compose.encrypt", json!({"value": true})), Access::Safe);
    // Off, and the toggle (which may turn it off): the owner's choice alone.
    assert_eq!(class(&s, "compose.encrypt", json!({"value": false})), Access::Never);
    assert_eq!(class(&s, "compose.encrypt", json!({})), Access::Never);
    assert_eq!(class(&s, "compose.encrypt", json!({"value": "true"})), Access::Never);
    // Taking recipients off is as writing the To line; an account's setting is the owner's.
    assert_eq!(class(&s, "compose.removeRecipients", json!({"addresses": ["kit@lumen.example"]})), Access::Safe);
    assert_eq!(class(&s, "account.setEncryption", json!({"account": a, "whenPossible": true})), Access::Never);
}

/// A key as a message that arrived brought it, for `address`: collected, never vouched for.
fn collected(s: &mut Session, address: &str, der: &[u8], fingerprint: &str, seen: i64) {
    let key = PublicKey {
        format: SignatureFormat::Smime,
        data: std::sync::Arc::new(der.to_vec()),
        fingerprint: fingerprint.to_string(),
        not_after: 0,
        seen,
        verified: false,
        source: KeySource::Collected,
    };
    assert!(s.mailbox.public_keys.add(address, key));
}

#[test]
fn a_key_that_only_arrived_with_mail_is_never_the_owners_own() {
    // A forged message for the owner's own address brought a key; it is never encrypted to as the
    // owner's, and the host is told to find the real one.
    let (mut s, a) = imap();
    import(&mut s, SMIME_MAYA);
    collected(&mut s, "ada@mail.example", SMIME_KIT, &"AB".repeat(32), NOW);
    write(&mut s, a, "maya@lumen.example");
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    let Will::Encrypted { to, .. } = will_encrypt(&s, s.compose.as_ref().unwrap()) else { panic!("encrypted") };
    assert!(to.own_wanted(), "the host finds the owner's own key: {to:?}");
    assert!(to.recipients.iter().all(|r| r.key.as_slice() != SMIME_KIT));
    // Writing to oneself is no different: the collected key isn't the recipient's either.
    s.run("compose.discard", &json!({})).ok();
    s.compose = None;
    write(&mut s, a, "ada@mail.example; maya@lumen.example");
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    let Will::Encrypted { to, .. } = will_encrypt(&s, s.compose.as_ref().unwrap()) else { panic!("encrypted") };
    assert!(to.own_wanted());
    // One the owner imported for it is theirs.
    import(&mut s, SMIME_OWNER);
    let Will::Encrypted { to, .. } = will_encrypt(&s, s.compose.as_ref().unwrap()) else { panic!("encrypted") };
    assert!(!to.own_wanted());
    assert!(to.recipients.iter().any(|r| r.own && r.key.as_slice() == SMIME_OWNER));
}

#[test]
fn bcc_recipients_are_encrypted_for_apart_and_are_not_in_the_others_keys() {
    let (mut s, a) = imap();
    import(&mut s, SMIME_MAYA);
    import(&mut s, SMIME_KIT);
    import(&mut s, SMIME_OWNER);
    s.run("mail.new", &json!({"to": "maya@lumen.example", "bcc": "kit@lumen.example", "subject": "Rota", "account": a})).unwrap();
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    let Will::Encrypted { to, blind, .. } = will_encrypt(&s, s.compose.as_ref().unwrap()) else { panic!("encrypted") };
    assert_eq!(blind, ["kit@lumen.example"]);
    assert!(to.recipients.iter().any(|r| r.address == "kit@lumen.example"), "their key is kept for their own message");
    let id = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
    let m = outbox_message(&s, a, id);
    assert_eq!(m.blind_addresses(), ["kit@lumen.example"]);
    // Until the host has made their message, it isn't Encrypted: it is held, never sent as one.
    assert!(mailcraft_mime_model::encryption_missing(&m));
    // Someone on To and Bcc is known to the others and gets no message of their own.
    s.run("mail.new", &json!({"to": "maya@lumen.example", "bcc": "maya@lumen.example", "subject": "Rota", "account": a})).unwrap();
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    let Will::Encrypted { blind, .. } = will_encrypt(&s, s.compose.as_ref().unwrap()) else { panic!("encrypted") };
    assert!(blind.is_empty());
}

/// What the desktop program does for a draft: Encrypts it to the owner's own key (here the
/// certificate of the tests' owner, and a fixed fill for the random numbers).
struct TestSealer;

impl crate::cmd::encrypting::Sealer for TestSealer {
    fn seal(&self, format: SignatureFormat, _: &str, entity: &[u8], now: i64) -> Result<Vec<u8>, String> {
        if format != SignatureFormat::Smime {
            return Err("no key of yours for that".into());
        }
        let request = mailcraft_smime::EncryptRequest { content: entity, recipients: &[SMIME_OWNER.to_vec()], now };
        let der = mailcraft_smime::encrypt(&request, &mut |b: &mut [u8]| {
            b.fill(7);
            true
        })
        .map_err(|e| e.to_string())?;
        mailcraft_mime::smime_enveloped(&der).map_err(|e| e.to_string())
    }
}

#[test]
fn a_sent_encrypted_message_keeps_the_encrypted_message_and_never_the_clear_text() {
    let (mut s, a) = imap();
    import(&mut s, SMIME_MAYA);
    import(&mut s, SMIME_OWNER);
    s.run("mail.new", &json!({"to": "maya@lumen.example", "subject": "Rota", "body": "The vault code is 4417.", "account": a})).unwrap();
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    let id = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
    // What the host does on its way out: encrypts the copy the run is handed and hands back what it went as.
    let run_copy = outbox_message(&s, a, id);
    let body = mailcraft_mime::smime_enveloped(b"0\x03\x02\x01\x01").unwrap();
    run_copy.sealed.put(Original::new(body.clone()).unwrap());
    let email = s.mailbox.account(a).unwrap().email.clone();
    s.run("sync.apply", &json!({"result": SyncResult { account: a, email, sent: vec![id], ..Default::default() }})).unwrap();
    // Sent Items holds the Encrypted message; its text is a note.
    let sent = s.mailbox.message(id).unwrap();
    let kept = String::from_utf8(sent.original_bytes().unwrap().to_vec()).unwrap();
    // (Under the header it went with, #3106.)
    assert!(kept.ends_with("\r\n\r\nMAMCAQE=\r\n") && kept.contains("To: maya@lumen.example\r\n"), "{kept}");
    assert!(kept.contains("Subject: Rota\r\n") && !kept.contains("4417"), "{kept}");
    for field in [
        "MIME-Version: 1.0",
        "Content-Type: application/pkcs7-mime; smime-type=enveloped-data; name=\"smime.p7m\"",
        "Content-Transfer-Encoding: base64",
        "Content-Disposition: attachment; filename=\"smime.p7m\"",
    ] {
        let name = field.split(':').next().unwrap();
        assert_eq!(kept.lines().filter(|l| l.starts_with(name)).collect::<Vec<_>>(), [field]);
    }
    assert!(!sent.body.text.contains("4417") && sent.attachments.is_empty());
    assert!(sent.sealed.take().is_none(), "handed back once");
    // It can't be sent again as a new message: there is no text to send.
    let e = s.run("mail.resend", &json!({"id": id})).unwrap_err().to_string();
    assert!(e.contains("Encrypted"), "{e}");
}

/// CodeRabbit on #3208: under a header with more fields than are read, the kept message would no
/// longer be told for an Encrypted one: its body alone is kept.
#[test]
fn a_header_too_large_to_read_past_is_not_put_over_a_sent_body() {
    let body = Original::new(mailcraft_mime::smime_enveloped(b"0\x03\x02\x01\x01").unwrap()).unwrap();
    let with = |fields: usize| Message { headers: vec![("X-Note".into(), "a".into()); fields], ..Default::default() };
    let kept = |fields| super::account::under_its_header(&with(fields), body.clone());
    assert!(kept(5) != body && mailcraft_mime::is_encrypted(&kept(5).data));
    assert!(kept(5_000) == body);
}

/// Review of #1116: sent Encrypted, and what it went as isn't handed back here (the slot was lost,
/// as when the message is read again from the file): the clear text is never kept as the sent
/// message: it keeps who it went to and when, with the note (the server's copy is the Encrypted one).
#[test]
fn a_sent_encrypted_message_whose_encrypted_bytes_are_lost_is_never_kept_in_the_clear() {
    let (mut s, a) = imap();
    import(&mut s, SMIME_MAYA);
    import(&mut s, SMIME_OWNER);
    s.run("mail.new", &json!({"to": "maya@lumen.example", "subject": "Rota", "body": "The vault code is 4417.", "account": a})).unwrap();
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    let id = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
    let email = s.mailbox.account(a).unwrap().email.clone();
    s.run("sync.apply", &json!({"result": SyncResult { account: a, email, sent: vec![id], ..Default::default() }})).unwrap();
    let sent = s.mailbox.message(id).unwrap();
    assert_eq!(Some(sent.folder), s.mailbox.folder_of_kind(a, FolderKind::Sent));
    assert!(sent.body.text.contains("Encrypted when it was sent") && sent.original.is_none());
    // Still known for one that went Encrypted, the note never taken for its text (CodeRabbit on #1116).
    assert!(crate::cmd::encrypting::was_encrypted(sent));
    assert!(
        crate::cmd::encrypting::was_encrypted(&serde_json::from_value::<Message>(serde_json::to_value(sent).unwrap()).unwrap()),
        "after a restart"
    );
    assert!(s.mailbox.messages.values().all(|m| !m.body.text.contains("4417")), "no clear copy kept");
    // Nor is its note forwarded as if it were the message (CodeRabbit on #1116).
    let e = s.run("mail.forwardAsAttachment", &json!({"id": id})).unwrap_err().to_string();
    assert!(e.contains("kept Encrypted"), "{e}");
}

fn microsoft_draft(s: &mut Session, subject: &str) -> Id {
    let a = s.run("account.add", &json!({"email": "ada@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    s.run("mail.new", &json!({"to": "kit@lumen.example", "subject": subject, "body": "The vault code is 4417.", "account": a})).unwrap();
    a
}

#[test]
fn an_encrypted_draft_with_no_key_of_the_owners_is_never_uploaded() {
    let mut s = Session::empty();
    s.clock.now = Some(NOW);
    let a = microsoft_draft(&mut s, "Plan");
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    let id = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().unwrap();
    let m = s.mailbox.message(id).unwrap();
    assert!(m.local_only && !m.sealed_draft);
    assert_eq!(s.compose.as_ref().unwrap().draft_sealed, Some(false));
    assert_eq!(crate::cmd::graph_drafts::pending(&s.mailbox, a), 0);
}

/// A draft written in an account of `kind`, with a host that keeps drafts Encrypted.
fn draft_in(kind: mailcraft_model::AccountKind) -> (Session, Id) {
    let mut s = Session::empty();
    s.clock.now = Some(NOW);
    s.sealer = Some(std::sync::Arc::new(TestSealer));
    let a = microsoft_draft(&mut s, "Plan");
    s.mailbox.account_mut(a).unwrap().kind = kind;
    (s, a)
}

#[test]
fn a_draft_with_encrypt_on_never_goes_up_on_any_kind_of_account() {
    use mailcraft_model::AccountKind;
    // (Nothing a JMAP account sends is Encrypted yet, a draft included.)
    let (mut s, _) = draft_in(AccountKind::Jmap);
    assert!(s.run("compose.encrypt", &json!({"value": true})).is_err());
    for kind in [AccountKind::Microsoft, AccountKind::Exchange, AccountKind::Imap] {
        let (mut s, a) = draft_in(kind);
        s.run("compose.encrypt", &json!({"value": true})).unwrap();
        // Saved again and again (the timer saves every few minutes): still nothing goes up.
        for _ in 0..3 {
            let id = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().unwrap();
            let m = s.mailbox.message(id).unwrap();
            // (A Microsoft draft saved before keeps only the marker that finds a copy a save whose
            // answer never came may have left: nothing of it goes up.)
            assert!(m.local_only && m.sealed_draft && m.server_draft.as_ref().is_none_or(|sd| !sd.pending), "{kind:?}");
            assert!(m.original_bytes().is_some_and(mailcraft_mime::is_encrypted), "{kind:?}");
        }
        // Not to Graph or an Exchange server (the drafts that go up, both from here), and IMAP and JMAP
        // drafts don't go up at all.
        assert_eq!(crate::cmd::graph_drafts::pending(&s.mailbox, a), 0, "{kind:?}");
        assert!(crate::cmd::graph_drafts::draft_changes(&s, a, 10).0.is_empty(), "{kind:?}");
        assert!(s.mailbox.queued.is_empty(), "{kind:?}: nothing to delete, nothing went");
    }
}

#[test]
fn a_clear_copy_on_an_imap_server_is_deleted_there() {
    let (mut s, _) = draft_in(mailcraft_model::AccountKind::Imap);
    let plain = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().unwrap();
    let folder = s.mailbox.message(plain).unwrap().folder;
    s.mailbox.folder_mut(folder).unwrap().remote = "Drafts".into();
    s.mailbox.message_mut(plain).unwrap().uid = 7;
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    s.run("compose.saveDraft", &json!({})).unwrap();
    assert!(s.mailbox.message(plain).is_none());
    assert!(s.mailbox.pending.iter().any(|p| matches!(p, mailcraft_model::Pending::Delete { uid: 7, .. })), "{:?}", s.mailbox.pending);
    assert_eq!(s.compose.as_ref().unwrap().clear_copy_deleted, Some(true));
}

/// CodeRabbit on #1116: the account of a message being written that goes Encrypted under its
/// setting is removed: the message, moved to another account, still goes Encrypted.
#[test]
fn a_message_whose_account_is_removed_stays_encrypted() {
    let (mut s, a) = imap();
    import(&mut s, SMIME_MAYA);
    import(&mut s, SMIME_OWNER);
    let b = s.run("account.add", &json!({"email": "ada@other.example", "incoming": {"host": "imap.other.example"}})).unwrap()["id"].as_u64().unwrap();
    s.mailbox.account_mut(a).unwrap().encryption.when_possible = true;
    write(&mut s, a, "maya@lumen.example");
    s.run("account.remove", &json!({"id": a})).unwrap();
    let c = s.compose.as_ref().unwrap();
    assert_eq!((c.account, c.encrypt), (b, Some(true)));
    assert!(matches!(will_encrypt(&s, c), Will::Encrypted { .. }));
}

/// CodeRabbit on #1116: the owner's yes to a send is for the message Encrypted as the question
/// said: a recipient's key removed since (which leaves the message itself as it was) refuses it.
#[test]
fn a_yes_to_a_send_is_refused_when_its_encryption_changed_since() {
    let (mut s, a) = imap();
    import(&mut s, SMIME_MAYA);
    s.mailbox.account_mut(a).unwrap().encryption.when_possible = true;
    write(&mut s, a, "maya@lumen.example");
    let params = json!({});
    let what = crate::agent::describe(&s, "compose.send", &params);
    assert!(what.contains("(Encrypted)"), "{what}");
    let shown = crate::agent::bind::Shown::new(&s, "compose.send", &params, &what).unwrap();
    assert!(shown.check(&s, "compose.send", &params).is_ok(), "unchanged");
    let fingerprint = s.mailbox.public_keys.of("maya@lumen.example").first().unwrap().fingerprint.clone();
    s.run("keys.remove", &json!({"address": "maya@lumen.example", "fingerprint": fingerprint})).unwrap();
    let refused = shown.check(&s, "compose.send", &params).err().unwrap();
    assert!(refused.contains("Encrypted has changed"), "{refused}");
}

/// Review of #1116: an Encrypted message taken back to Drafts (Undo Send, Cancel Send, Edit on a
/// delayed one) with a save still waiting to go up never goes up as a clear draft, on Graph or EWS.
#[test]
fn an_encrypted_message_taken_back_to_drafts_never_goes_up_clear() {
    for kind in ["microsoft", "exchange"] {
        let mut s = Session::empty();
        s.clock.now = Some(NOW);
        let mut add = json!({"email": "ada@mail.example", "kind": kind});
        if kind == "exchange" {
            add["ews"] = json!({"url": "https://mail.example/EWS/Exchange.asmx"});
        }
        let a = s.run("account.add", &add).unwrap()["id"].as_u64().unwrap();
        let outbox = s.mailbox.folder_of_kind(a, FolderKind::Outbox).unwrap();
        let sd = mailcraft_model::sync::ServerDraft { marker: "mailcraft-draft-ab12cd34-7-9".into(), pending: true, ..Default::default() };
        let m = Message {
            folder: outbox,
            account: a,
            subject: "Rota".into(),
            body: mailcraft_model::Body { text: "The vault code is 4417.".into(), html: None },
            to: vec![mailcraft_model::Address::new("", "maya@lumen.example")],
            encrypt: Some(true),
            server_draft: Some(sd),
            send_at: Some(NOW + 3600),
            ..Default::default()
        };
        let id = s.mailbox.add_message(m).unwrap();
        crate::cmd::send_later::cancel_send(&mut s, id).unwrap();
        assert!(s.mailbox.message(id).unwrap().local_only, "{kind}");
        // (And by the filter alone, whatever left it marked otherwise.)
        s.mailbox.message_mut(id).unwrap().local_only = false;
        assert_eq!(crate::cmd::graph_drafts::draft_changes(&s, a, 10).1, 0, "{kind}");
        assert_eq!(crate::cmd::graph_drafts::pending(&s.mailbox, a), 0, "{kind}");
    }
}

/// #2222: a draft kept here whose marker still finds a clear copy an earlier save may have left,
/// sent in the clear: the send goes with a marker of its own (a look for the old one would take its
/// draft on the server away), and the old one is still looked for by the mailbox's list.
#[test]
fn a_send_never_carries_a_marker_still_looked_for() {
    let (mut s, a) = draft_in(mailcraft_model::AccountKind::Microsoft);
    s.run("compose.saveDraft", &json!({})).unwrap();
    s.run("compose.encrypt", &json!({"value": true})).unwrap();
    let id = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().unwrap();
    let kept = s.mailbox.message(id).unwrap().server_draft.clone().unwrap().marker;
    assert!(!kept.is_empty() && s.mailbox.message(id).unwrap().local_only);
    s.run("compose.encrypt", &json!({"value": false})).unwrap();
    let sent = s.run("compose.send", &json!({})).unwrap()["id"].as_u64().unwrap();
    let marker = s.mailbox.message(sent).and_then(|m| m.server_draft.clone()).map(|sd| sd.marker).unwrap_or_default();
    assert_ne!(marker, kept, "a marker of its own");
    assert!(s.mailbox.clear_markers.iter().any(|c| c.account == a && c.marker == kept), "{:?}", s.mailbox.clear_markers);
}
