// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use proptest::prelude::*;

use super::*;
use crate::script::Script;

const EHLO: &str =
    "250-mail.example.org greets you\r\n250-SIZE 35882577\r\n250-8BITMIME\r\n250-STARTTLS\r\n250-AUTH LOGIN PLAIN XOAUTH2\r\n250 HELP\r\n";

fn rejected(r: Result<(), ProtoError>) -> String {
    match r {
        Err(ProtoError::Rejected(text)) => text.to_string(),
        other => panic!("expected a rejection, got {other:?}"),
    }
}

#[test]
fn a_whole_session() {
    let mut s = Script::new(format!(
        "220-mail.example.org ESMTP\r\n220 ready\r\n{EHLO}235 2.7.0 Accepted\r\n250 OK\r\n250 OK\r\n251 will forward\r\n354 go ahead\r\n250 queued as 1\r\n221 bye\r\n"
    ));
    let mut smtp = Smtp::connect(&mut s).unwrap();
    let ext = smtp.hello("[127.0.0.1]").unwrap();
    assert_eq!(
        ext,
        Extensions {
            starttls: true,
            auth_plain: true,
            auth_login: true,
            auth_xoauth2: true,
            auth_oauthbearer: false,
            size: Some(35_882_577),
            eight_bit_mime: true,
            dsn: false
        }
    );
    assert_eq!(smtp.extensions(), &ext);
    smtp.auth("ada@example.org", "hunter2").unwrap();
    smtp.send("ada@example.org", &["bob@example.org", "carol@example.org"], b"Subject: Hi\r\n\r\nHello.\r\n").unwrap();
    smtp.quit().unwrap();
    assert!(s.finished());
    assert_eq!(
        s.sent(),
        "EHLO [127.0.0.1]\r\n\
         AUTH PLAIN AGFkYUBleGFtcGxlLm9yZwBodW50ZXIy\r\n\
         MAIL FROM:<ada@example.org> SIZE=23\r\n\
         RCPT TO:<bob@example.org>\r\n\
         RCPT TO:<carol@example.org>\r\n\
         DATA\r\n\
         Subject: Hi\r\n\r\nHello.\r\n.\r\n\
         QUIT\r\n"
    );
}

#[test]
fn the_plain_payload_is_nul_user_nul_password() {
    let mut s = Script::new("250-x\r\n250 AUTH PLAIN\r\n235 ok\r\n");
    let mut smtp = Smtp::resume(&mut s);
    smtp.hello("localhost").unwrap();
    smtp.auth("grace", "pässword \"1\"").unwrap();
    let sent = s.sent();
    let payload = sent.lines().nth(1).unwrap().strip_prefix("AUTH PLAIN ").unwrap();
    assert_eq!(STANDARD.decode(payload).unwrap(), "\0grace\0pässword \"1\"".as_bytes());
}

#[test]
fn a_wrong_password_is_an_auth_error_that_never_shows_it() {
    // A careless server repeats what it was sent.
    let echo = "535-5.7.8 no such password: hunter2\r\n535 5.7.8 (AGFkYQBodW50ZXIy)\r\n";
    let mut s = Script::new(format!("250-x\r\n250 AUTH PLAIN\r\n{echo}"));
    let mut smtp = Smtp::resume(&mut s);
    smtp.hello("localhost").unwrap();
    let err = smtp.auth("ada", "hunter2").unwrap_err();
    assert_eq!(err, ProtoError::Auth("535 5.7.8 no such password: *** 5.7.8 (***)".into()));
    assert!(!format!("{err} {err:?} {smtp:?}").contains("hunter2"));

    // The same over LOGIN, where the password travels alone.
    let mut s = Script::new("250-x\r\n250 AUTH LOGIN\r\n334 VXNlcm5hbWU6\r\n334 UGFzc3dvcmQ6\r\n535 bad aHVudGVyMg== / hunter2\r\n");
    let mut smtp = Smtp::resume(&mut s);
    smtp.hello("localhost").unwrap();
    assert_eq!(smtp.auth("ada", "hunter2"), Err(ProtoError::Auth("535 bad *** / ***".into())));
}

/// What an XOAUTH2 response says under its base64.
fn bearer(payload: &str) -> String {
    String::from_utf8(STANDARD.decode(payload).unwrap()).unwrap()
}

#[test]
fn a_token_signs_in_with_xoauth2() {
    let mut s = Script::new("250-x\r\n250 AUTH LOGIN XOAUTH2\r\n235 2.7.0 Authentication successful\r\n");
    let mut smtp = Smtp::resume(&mut s);
    assert!(smtp.hello("localhost").unwrap().auth_xoauth2);
    smtp.auth_xoauth2("ada@example.org", "tok.en-123").unwrap();
    assert!(s.finished());
    let sent = s.sent();
    let lines: Vec<&str> = sent.lines().collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(bearer(lines[1].strip_prefix("AUTH XOAUTH2 ").unwrap()), "user=ada@example.org\x01auth=Bearer tok.en-123\x01\x01");
}

#[test]
fn starttls_hands_the_stream_back() {
    let mut s = Script::new("220 hi\r\n250-x\r\n250 STARTTLS\r\n220 go ahead\r\n");
    let mut smtp = Smtp::connect(&mut s).unwrap();
    assert!(smtp.hello("localhost").unwrap().starttls);
    let stream = smtp.starttls().unwrap();
    assert_eq!(stream.sent(), "EHLO localhost\r\nSTARTTLS\r\n");

    let mut s = Script::new("454 TLS not available\r\n");
    assert_eq!(Smtp::resume(&mut s).starttls().unwrap_err(), ProtoError::Rejected("454 TLS not available".into()));
}

#[test]
fn text_slipped_in_before_tls_is_refused() {
    // Both lines arrive in one read, as an attacker in the middle would send them.
    let mut s = Script::whole("220 go ahead\r\n250 injected\r\n");
    assert!(matches!(Smtp::resume(&mut s).starttls(), Err(ProtoError::Protocol(_))));
}

#[test]
fn data_is_normalised_and_dot_stuffed() {
    let message = b"Subject: dots\n\n.leading\r\n..two\rbare CR\n.\nno dot. here\n\nlast line without an ending";
    let mut s = Script::new("250 ok\r\n250 ok\r\n354 go\r\n250 ok\r\n");
    let mut smtp = Smtp::resume(&mut s);
    smtp.send("ada@example.org", &["bob@example.org"], message).unwrap();
    let sent = s.sent();
    let data = sent.split_once("DATA\r\n").unwrap().1;
    assert_eq!(data, "Subject: dots\r\n\r\n..leading\r\n...two\r\nbare CR\r\n..\r\nno dot. here\r\n\r\nlast line without an ending\r\n.\r\n");
    // No SIZE or BODY parameter for a server that didn't offer them.
    assert!(sent.starts_with("MAIL FROM:<ada@example.org>\r\n"));
}

#[test]
fn a_refused_recipient_stops_the_message_and_resets() {
    let mut s = Script::new("250 ok\r\n250 ok\r\n550 5.1.1 no such user\r\n250 reset\r\n");
    let mut smtp = Smtp::resume(&mut s);
    let text = rejected(smtp.send("ada@example.org", &["bob@example.org", "nobody@example.org", "carol@example.org"], b"x"));
    assert_eq!(text, "nobody@example.org: 550 5.1.1 no such user");
    assert!(s.sent().ends_with("RCPT TO:<nobody@example.org>\r\nRSET\r\n"));
}

#[test]
fn unsafe_addresses_are_never_sent() {
    let cases: [(&str, &[&str]); 6] = [
        ("ada@example.org", &[]),
        ("ada@example.org", &["bob@example.org>\r\nRCPT TO:<eve@example.org"]),
        ("ada@example.org", &["bob smith@example.org"]),
        ("ada@example.org", &[""]),
        ("ada@example.org\r\nDATA", &["bob@example.org"]),
        ("ada@example.org", &["bøb@example.org"]),
    ];
    for (from, to) in cases {
        let mut s = Script::new("250 ok\r\n250 ok\r\n354 go\r\n250 ok\r\n");
        assert!(matches!(Smtp::resume(&mut s).send(from, to, b"x"), Err(ProtoError::Protocol(_))), "{from:?} {to:?}");
        assert_eq!(s.sent(), "", "{from:?} {to:?}");
    }
}

/// Everything a client does, against whatever the "server" says.
fn drive(server: &[u8]) {
    let mut s = Script::new(server);
    if let Ok(mut smtp) = Smtp::connect(&mut s) {
        let _ = smtp.hello("localhost");
        let _ = smtp.auth("ada@example.org", "hunter2");
        let _ = smtp.send("ada@example.org", &["bob@example.org"], b"Subject: x\r\n\r\n.\r\n");
        let _ = smtp.quit();
    }
    let mut s = Script::new(server);
    let mut smtp = Smtp::resume(&mut s);
    smtp.ext = Extensions { auth_login: true, ..Default::default() };
    let _ = smtp.auth("ada", "hunter2");
    let _ = smtp.starttls();
    // With a token, on one line and on its own.
    for token in ["tok.en-123".to_string(), "t".repeat(700)] {
        let mut s = Script::new(server);
        let mut smtp = Smtp::resume(&mut s);
        smtp.ext = Extensions { auth_xoauth2: true, ..Default::default() };
        let _ = smtp.auth_xoauth2("ada@example.org", &token);
        let _ = smtp.send("ada@example.org", &["bob@example.org"], b"x");
    }
}

proptest! {
    #[test]
    fn arbitrary_server_bytes_never_panic_or_hang(server in proptest::collection::vec(any::<u8>(), 0..600)) {
        drive(&server);
    }
}

/// A session that sends one message whose last reply is `reply`: the Message-ID it names.
fn queued_as_after(reply: &str) -> Option<String> {
    let mut s = Script::new(format!("220 ready\r\n{EHLO}250 OK\r\n250 OK\r\n354 go ahead\r\n{reply}\r\n"));
    let mut smtp = Smtp::connect(&mut s).unwrap();
    smtp.hello("[127.0.0.1]").unwrap();
    smtp.send("ada@example.org", &["bob@example.org"], b"Subject: Hi\r\n\r\nHello.\r\n").unwrap();
    smtp.queued_as().map(str::to_string)
}

proptest! {
    #[test]
    fn any_reply_to_the_message_never_panics(line in "[ -~\u{80}-\u{10ffff}]{0,300}") {
        let reply = format!("250 {}", line.replace(['\r', '\n'], " "));
        if let Some(id) = queued_as_after(&reply) {
            prop_assert!(id.len() <= 998 && id.contains('@') && id.bytes().all(|b| b.is_ascii_graphic()));
        }
    }
}
