// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The way to gpg-agent, against a stand-in agent of the test's own on a socket in a temporary
//! folder or on the loopback address: never a real agent or a real key.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

use mailcraft_assuan::{Keygrip, PinentryHints};

use super::gpg_agent::{Gpgconf, Unavailable, open, socket_from_output};

const GRIP: &str = "0123456789ABCDEF0123456789ABCDEF01234567";

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mailcraft-gpg-agent-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A stand-in agent on one connection: greets, says OK to everything and has the key, and hands
/// back the lines it was sent.
fn serve(stream: impl Read + Write) -> Vec<String> {
    let mut reader = BufReader::new(stream);
    reader.get_mut().write_all(b"OK Pleased to meet you\n").unwrap();
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let line = line.trim_end().to_string();
        reader.get_mut().write_all(b"OK\n").unwrap();
        let bye = line == "BYE";
        lines.push(line);
        if bye {
            break;
        }
    }
    lines
}

fn hints() -> PinentryHints {
    PinentryHints { display: Some(":0".into()), ..PinentryHints::default() }
}

#[test]
fn the_socket_gpgconf_names() {
    assert_eq!(
        socket_from_output(b"/run/user/1000/gnupg/S.gpg-agent\n"),
        Some(PathBuf::from("/run/user/1000/gnupg/S.gpg-agent")).filter(|p| p.is_absolute())
    );
    assert_eq!(
        socket_from_output(b"/home/ann/.gnupg/S.gpg%25agent\r\nmore\n"),
        Some(PathBuf::from("/home/ann/.gnupg/S.gpg%agent")).filter(|p| p.is_absolute())
    );
    #[cfg(windows)]
    assert_eq!(
        socket_from_output(b"C%3a\\Users\\ann\\AppData\\Local\\gnupg\\S.gpg-agent\r\n"),
        Some(PathBuf::from("C:\\Users\\ann\\AppData\\Local\\gnupg\\S.gpg-agent"))
    );
    for junk in [&b""[..], b"\n", b"relative/S.gpg-agent\n", b"/a\x07b\n", b"/a%07b\n", b"\xff\xfe\n"] {
        assert_eq!(socket_from_output(junk), None, "{junk:?}");
    }
}

#[test]
fn a_missing_or_junk_socket_is_no_agent() {
    let dir = temp("junk");
    assert!(matches!(open(&dir.join("S.gpg-agent"), &hints()), Err(Unavailable::NoAgent(_))));
    std::fs::write(dir.join("S.junk"), b"not a socket file").unwrap();
    assert!(matches!(open(&dir.join("S.junk"), &hints()), Err(Unavailable::NoAgent(_))));
    std::fs::write(dir.join("S.big"), vec![b'1'; 10_000]).unwrap();
    assert!(matches!(open(&dir.join("S.big"), &hints()), Err(Unavailable::NoAgent(_))));
    // A redirect to a redirect is not followed.
    std::fs::write(dir.join("S.two"), format!("%Assuan%\nsocket={}\n", dir.join("S.one").display())).unwrap();
    std::fs::write(dir.join("S.one"), format!("%Assuan%\nsocket={}\n", dir.join("S.two").display())).unwrap();
    assert!(matches!(open(&dir.join("S.one"), &hints()), Err(Unavailable::NoAgent(_))));
}

#[test]
fn the_loopback_socket_file_sends_its_nonce_first() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let nonce = *b"0123456789abcdef";
    let dir = temp("loopback");
    let mut file = format!("{port}\n").into_bytes();
    file.extend_from_slice(&nonce);
    std::fs::write(dir.join("S.gpg-agent"), &file).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut got = [0u8; 16];
        stream.read_exact(&mut got).unwrap();
        (got, serve(stream))
    });
    let mut agent = open(&dir.join("S.gpg-agent"), &hints()).unwrap();
    assert!(agent.have_key(&Keygrip::parse(GRIP).unwrap()).unwrap());
    drop(agent.close());
    let (got, lines) = server.join().unwrap();
    assert_eq!(got, nonce);
    assert_eq!(lines, ["OPTION display=:0".to_string(), format!("HAVEKEY {GRIP}"), "BYE".into()]);
}

/// A stand-in `gpgconf`: a shell script run by `/bin/sh` (so no new program is executed, which
/// can race with another test's fork).
#[cfg(unix)]
fn script(dir: &std::path::Path, body: &str, timeout: std::time::Duration) -> Gpgconf {
    let path = dir.join("gpgconf.sh");
    std::fs::write(&path, body).unwrap();
    Gpgconf::script(PathBuf::from("/bin/sh"), path, timeout)
}

#[cfg(unix)]
#[test]
fn a_gpgconf_that_fails_hangs_or_names_nothing_is_gnupg_not_working() {
    use std::time::{Duration, Instant};
    let dir = temp("failing");
    let not_working = |g: &Gpgconf| match g.agent_socket() {
        Err(Unavailable::NotWorking(why)) => why,
        other => panic!("{other:?}"),
    };
    assert_eq!(not_working(&script(&dir, "exit 3\n", Duration::from_secs(5))), "gpgconf ended with error 3");
    assert_eq!(not_working(&script(&dir, "exit 0\n", Duration::from_secs(5))), "gpgconf names no agent socket");
    assert_eq!(not_working(&script(&dir, "echo relative/S.gpg-agent\n", Duration::from_secs(5))), "gpgconf names no agent socket");
    let started = Instant::now();
    assert_eq!(not_working(&script(&dir, "exec sleep 30\n", Duration::from_secs(1))), "gpgconf didn't finish in time");
    assert!(started.elapsed() < Duration::from_secs(10));
    let gpgconf = script(&dir, "exit 3\n", Duration::from_secs(5));
    assert!(matches!(super::gpg_agent::connect_with(&gpgconf, &hints()), Err(Unavailable::NotWorking(_))));
}
