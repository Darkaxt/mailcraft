// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Signing at Send (#30 part 5): what can't be signed is taken out of the run and said, never
//! sent; what is signed goes as its signed bytes. Every name and message is invented.

use mailcraft_model::digital_signature::SignatureFormat;
use mailcraft_model::signing::SigningKey;
use mailcraft_model::sync::{SendUp, SyncRequest, SyncResult};
use mailcraft_model::{Address, Body, Message};
use mailcraft_ui_egui::digital_signatures::SigningHost;

use crate::key_holders::TokenRef;
use crate::signing::*;

fn message(id: u64, sign: bool) -> Message {
    Message {
        id,
        from: Address::new("Owner", "owner@example.org"),
        to: vec![Address::new("Kit", "kit@example.net")],
        subject: "Rota".into(),
        date: 1_790_000_000,
        message_id: format!("rota.{id}@example.org"),
        body: Body { text: "Hello Kit,\n".into(), html: None },
        sign_with: sign.then(|| SigningKey::new(SignatureFormat::Smime, &"AB".repeat(32), "Owner").unwrap()),
        ..Message::default()
    }
}

/// A stand-in signer: signs message 1, can't sign the rest.
fn stand_in(m: &mut Message) -> Result<(), Refused> {
    if m.sign_with.is_none() {
        return Ok(());
    }
    if m.id != 1 {
        return Err("the smartcard Kit needs its PIN".into());
    }
    let entity = mailcraft_mime_model::signable(m);
    finish(m, &entity, mailcraft_mime::SignatureKind::Smime, "sha-256", &[0x30, 0x03, 0x02, 0x01, 0x01]).map_err(Refused::from)
}

#[test]
fn what_cant_be_signed_is_taken_out_and_said() {
    let mut outbox = vec![message(1, true), message(2, true), message(3, false)];
    let unsigned = sign_outbox_with(&mut outbox, &stand_in, &|| false);
    assert_eq!(outbox.iter().map(|m| m.id).collect::<Vec<_>>(), [1, 3]);
    assert_eq!(unsigned.len(), 1);
    assert_eq!(unsigned[0].message, 2);
    assert!(unsigned[0].why.contains("PIN"));
    assert!(!mailcraft_mime_model::signature_missing(&outbox[0]), "signed");
    let wire = mailcraft_mime_model::write(&outbox[0], &Default::default());
    let parts = mailcraft_mime::signed_parts(&wire).unwrap();
    assert_eq!(parts.content, mailcraft_mime_model::signable(&message(1, true)));
}

#[test]
fn a_send_that_cant_be_signed_is_held() {
    let up = |id| SendUp { message: id, draft: None, mime: Some(Box::new(message(id, true))), discard: String::new(), ..Default::default() };
    let mut sends = vec![up(1), up(2)];
    let held = sign_sends_with(&mut sends, &stand_in, &|| false);
    assert_eq!(sends.len(), 1);
    assert!(matches!(&held[..], [u] if u.message == 2 && !u.encrypting && u.why.contains("PIN")), "{held:?}");
}

#[test]
fn a_pin_goes_to_the_token_it_was_asked_for() {
    let host = Host::default();
    assert_eq!(host.pin_wanted(), None);
    host.give_pin("1234".into());
    let token = TokenRef { slot: 1, serial: "0001".into(), label: "Owner's card".into() };
    assert!(host.pin_for(&token).is_none(), "a PIN nobody asked for is let go of");
    host.want_pin(token.clone());
    assert_eq!(host.pin_wanted().as_deref(), Some("Owner's card"));
    assert_eq!(host.pin_wanted(), None, "asked once");
    host.give_pin("1234".into());
    assert_eq!(host.pin_for(&token).map(|p| p.expose().to_string()).as_deref(), Some("1234"));
    host.forget_pin(&token);
    assert!(host.pin_for(&token).is_none());
}

/// Security review of #1036: a message that can't be signed is said in a piece that isn't the
/// run's last, so the window keeps listening while the rest of the Outbox goes, and the run's own
/// last piece still comes and is the only last one (else what was sent after it is sent again).
#[test]
fn a_message_that_cant_be_signed_doesnt_end_the_run_for_the_rest_of_the_outbox() {
    let mut request = SyncRequest { outbox: vec![message(2, true), message(3, false)], ..Default::default() };
    request.account.id = 7;
    let mut pieces: Vec<SyncResult> = Vec::new();
    let mut ran_with = Vec::new();
    signed_run(
        request,
        &stand_in,
        &|| false,
        |request, deliver| {
            ran_with = request.outbox.iter().map(|m| m.id).collect();
            deliver(SyncResult { account: 7, sent: vec![3], partial: true, ..Default::default() });
            deliver(SyncResult { account: 7, ..Default::default() });
        },
        &mut |piece| {
            pieces.push(piece);
            true
        },
    );
    assert_eq!(ran_with, [3], "the message that couldn't be signed is out of the run, the other goes");
    assert_eq!(pieces.len(), 3);
    assert_eq!(pieces[0].unsigned.iter().map(|u| u.message).collect::<Vec<_>>(), [2]);
    assert!(pieces[0].partial, "the held message's piece isn't the last");
    assert_eq!(pieces[1].sent, [3], "what went after it is said");
    assert_eq!(pieces.iter().filter(|p| !p.partial).count(), 1, "one last piece");
    assert!(pieces.last().is_some_and(|p| !p.partial), "and it is the run's own, at the end");

    // Nobody listening: nothing more is done.
    let mut ran = false;
    let request = SyncRequest { outbox: vec![message(2, true)], ..Default::default() };
    signed_run(request, &stand_in, &|| false, |_, _| ran = true, &mut |_| false);
    assert!(!ran);

    // An Exchange run's piece for what it couldn't sign isn't its last either.
    // (Said as unsigned, held by the engine as an IMAP run's are, never as a send's outcome, #2424.)
    let held = vec![mailcraft_model::signing::Unsigned { message: 2, why: "no PIN".into(), encrypting: false }];
    let piece = held_piece(7, "owner@example.org".into(), held).unwrap();
    assert!(piece.partial && piece.unsigned.len() == 1 && piece.sent.is_empty());
    assert!(held_piece(7, String::new(), Vec::new()).is_none(), "nothing held, no piece");
}

/// Review of #1036: a certificate of an authority, though for mail and in its dates, is no
/// choice to sign with (the signer refuses it, and the message would only be held); the same
/// certificate without the authority's marks is.
#[test]
fn an_authoritys_certificate_is_no_signing_choice() {
    use crate::key_holders::certificate::HeldCertificate;
    let made = |ca: bool| {
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let mut p = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        p.subject_alt_names = vec![rcgen::SanType::Rfc822Name("ada@example.org".try_into().unwrap())];
        if ca {
            p.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        }
        let der = p.self_signed(&key).unwrap().der().to_vec();
        HeldCertificate::read(der, Some(1_800_000_000)).unwrap()
    };
    let authority = made(true);
    assert!(authority.authority);
    assert!(!signs_mail(&authority));
    let own = made(false);
    assert!(!own.authority);
    assert!(signs_mail(&own));
}

/// Review of #1036: once the owner stops the run, nothing more is signed (no PIN or passphrase
/// asked for): what was held stays held, a message still to be signed waits in the Outbox
/// unsaid, and one that needs no signature is left to the run, which stops by itself.
#[test]
fn a_stopped_run_signs_nothing_more() {
    let stop = std::cell::Cell::new(false);
    let asked = std::cell::Cell::new(0);
    let sign = |m: &mut Message| {
        if m.sign_with.is_some() {
            asked.set(asked.get() + 1);
            // The owner stops while the first is at the key holder.
            stop.set(true);
        }
        stand_in(m)
    };
    let mut outbox = vec![message(2, true), message(1, true), message(3, false)];
    let unsigned = sign_outbox_with(&mut outbox, &sign, &|| stop.get());
    assert_eq!(asked.get(), 1, "nothing signed after the stop");
    assert_eq!(unsigned.iter().map(|u| u.message).collect::<Vec<_>>(), [2], "the one tried is held");
    assert_eq!(outbox.iter().map(|m| m.id).collect::<Vec<_>>(), [3], "the one not tried waits, unsaid");

    let up =
        |id, signed| SendUp { message: id, draft: None, mime: Some(Box::new(message(id, signed))), discard: String::new(), ..Default::default() };
    let mut sends = vec![up(1, true), up(2, true)];
    let held = sign_sends_with(&mut sends, &stand_in, &|| true);
    assert!(held.is_empty() && sends.is_empty(), "stopped before it began: nothing asked, nothing held");
}
