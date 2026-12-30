// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The account check names the command a server refused (#1289), and nothing that went with it.
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};

use crate::{NetError, test_account};
use mailcraft_model::{Account, Security, Server};

const PASSWORD: &str = "invented-horse";

/// What a scripted server offers, and the one command it refuses, with `answer`.
#[derive(Clone)]
struct Script {
    /// The commands refused (`CAPABILITY`, `AUTH`…), a space between them.
    refuse: &'static str,
    /// What follows the tag (IMAP: `BAD invalid command`), or the whole reply (SMTP).
    answer: String,
    /// IMAP capabilities, or the lines of the EHLO reply.
    offers: &'static str,
}

/// Serve every connection by `script`.
fn server(script: Script, smtp: bool) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let script = script.clone();
            std::thread::spawn(move || if smtp { serve_smtp(stream, &script) } else { serve_imap(stream, &script) });
        }
    });
    port
}

fn read(reader: &mut BufReader<TcpStream>) -> Option<String> {
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return None;
    }
    Some(line.trim_end().to_string())
}

fn write(reader: &mut BufReader<TcpStream>, text: &str) {
    let _ = reader.get_mut().write_all(format!("{text}\r\n").as_bytes());
}

fn serve_imap(stream: TcpStream, script: &Script) {
    let mut reader = BufReader::new(stream);
    write(&mut reader, "* OK ready");
    while let Some(line) = read(&mut reader) {
        let mut words = line.split(' ');
        let (tag, verb) = (words.next().unwrap_or_default().to_string(), words.next().unwrap_or_default().to_string());
        if script.refuse.split(' ').any(|refused| refused == verb) {
            write(&mut reader, &format!("{tag} {}", script.answer));
            continue;
        }
        if verb == "CAPABILITY" {
            write(&mut reader, &format!("* CAPABILITY IMAP4rev1 {}", script.offers));
        }
        // PLAIN without SASL-IR: the response comes after a go-ahead.
        if verb == "AUTHENTICATE" && line.split(' ').count() == 3 {
            write(&mut reader, "+ ");
            if read(&mut reader).is_none() {
                return;
            }
        }
        write(&mut reader, &format!("{tag} OK done"));
    }
}

fn serve_smtp(stream: TcpStream, script: &Script) {
    let mut reader = BufReader::new(stream);
    write(&mut reader, "220 ready");
    while let Some(line) = read(&mut reader) {
        let verb = line.split(' ').next().unwrap_or_default();
        // `HELO` is only asked after `EHLO` is refused.
        if verb == script.refuse || (script.refuse == "HELO" && verb == "EHLO") {
            write(&mut reader, &script.answer);
        } else if verb == "EHLO" {
            write(&mut reader, &format!("250-mx.example.org\r\n250 {}", script.offers));
        } else if line == "AUTH LOGIN" {
            // The user name is asked for, and `answer` is what follows it.
            write(&mut reader, "334 VXNlcm5hbWU6");
            if read(&mut reader).is_none() {
                return;
            }
            write(&mut reader, &script.answer);
        } else if verb == "AUTH" {
            write(&mut reader, "235 welcome");
        } else {
            write(&mut reader, "250 done");
        }
    }
}

fn account(imap: Option<u16>, smtp: Option<u16>, security: Security) -> Account {
    let server = |port: u16| Server { host: "127.0.0.1".into(), port, security };
    Account { email: "ada@example.org".into(), username: "ada".into(), incoming: imap.map(server), outgoing: smtp.map(server), ..Default::default() }
}

fn check(smtp: bool, refuse: &'static str, offers: &'static str, answer: &str, security: Security) -> NetError {
    let port = server(Script { refuse, offers, answer: answer.to_string() }, smtp);
    let account = if smtp { account(None, Some(port), security) } else { account(Some(port), None, security) };
    test_account(&account, PASSWORD).unwrap_err()
}

#[test]
fn a_refused_sign_in_never_shows_the_password() {
    let base64 = mailcraft_charset::base64::STANDARD.encode(format!("\0ada\0{PASSWORD}"));
    // (A server that writes back the secrets it was sent: LOGIN sends the password, PLAIN both.)
    let (login, plain) = (PASSWORD.to_string(), format!("{PASSWORD} {base64}"));
    // (The last column: the sign-in command named in the message, or `None` when none is. A `BAD`
    // and a coded refusal (`[UNAVAILABLE]`, SMTP 454) name the command; a plain `NO` and a wrong
    // password (`535`) do not, since many servers answer a wrong password with a bare `NO` (#1289).)
    for (smtp, refuse, offers, status, command) in [
        (false, "LOGIN", "", "NO", None),
        (false, "LOGIN", "", "BAD", Some("LOGIN")),
        (false, "AUTHENTICATE", "AUTH=PLAIN SASL-IR", "NO", None),
        (false, "AUTHENTICATE", "AUTH=PLAIN SASL-IR", "BAD", Some("AUTHENTICATE")),
        (true, "AUTH", "AUTH PLAIN", "454", Some("AUTH")),
        (true, "AUTH", "AUTH PLAIN", "535", None),
    ] {
        let echo = if refuse == "LOGIN" { &login } else { &plain };
        let error = check(smtp, refuse, offers, &format!("{status} {echo}"), Security::None);
        let said = format!("{error} {error:?}");
        for private in [PASSWORD, base64.as_str(), "ada"] {
            assert!(!said.contains(private), "{refuse} {status}: {said}");
        }
        let protocol = if smtp { "SMTP" } else { "IMAP" };
        match command {
            // A named sign-in refusal (a BAD, or a coded/4xx answer): its kind is kept, and the
            // command is named with the password behind it blanked, so secret hiding reaches the
            // wrapped text.
            Some(command) => {
                assert!(error.unclear_sign_in().is_some() && !error.is_refused_sign_in(), "{status}: {error:?}");
                assert!(error.to_string().starts_with(&format!("sign-in failed: the server refused the {protocol} command {command}:")), "{error}");
            }
            // A plain NO (which may be a wrong password, #2804) and a permanent 535 name no command:
            // the server's reason is said plainly. Naming one would make this row read a command.
            None => {
                assert!(!error.to_string().contains("the server refused the"), "not named: {status}: {error}");
                // 535 is still a refused password, so the window keeps its app-password advice. A
                // plain NO is the one that no longer is, since #2804 keeps the password over it.
                if status == "535" {
                    assert!(error.is_refused_sign_in(), "{status}: {error:?}");
                }
            }
        }
    }
}

#[test]
fn a_hostile_refusal_stays_on_one_line_and_capped() {
    let long = format!("BAD invalid\tcommand \u{7} {}", "é".repeat(5_000));
    let text = check(false, "CAPABILITY", "", &long, Security::None).to_string();
    assert!(text.starts_with("the server refused the IMAP command CAPABILITY: invalid command é"), "{text}");
    assert!(text.ends_with('…') && text.chars().count() < 400, "{}", text.chars().count());
    assert!(!text.contains(char::is_control), "{text:?}");

    // A reply of many lines is told as one.
    let many = "500-one\r\n500-two\r\n500 three";
    let text = check(true, "HELO", "", many, Security::None).to_string();
    assert_eq!(text, "the server refused the SMTP command HELO: 500 one two three");
}
