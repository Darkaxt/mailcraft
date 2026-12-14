// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The desktop's JMAP host over real sockets: the crate's JMAP server in the process
//! (`mailcraft_jmap::standin`) behind a small HTTP server on this computer's loopback, reached
//! through [`Transport`] and `mailcraft_net::https` as a real server would be. Nothing here leaves
//! this computer; every name, address and message is invented.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use mailcraft_jmap::standin::{SESSION, StandIn, TOKEN};
use mailcraft_model::Id;
use mailcraft_model::sync::{JmapMailRequest, JmapMailResult, JmapScope};

use super::*;

const ACCOUNT: Id = 7;

/// A message as a mail program writes one.
fn mail(subject: &str, n: usize) -> Vec<u8> {
    format!(
        "From: Zoe Park <zoe@example.org>\r\nTo: Ada <ada@example.org>\r\nSubject: {subject}\r\nMessage-ID: <{n}@example.org>\r\nDate: Thu, 15 Oct 2026 09:{n:02}:00 +0200\r\n\r\nHello Ada, this is about {subject}.\r\n"
    )
    .into_bytes()
}

/// The stand-in served on a loopback port of its own, a connection at a time, until the test ends:
/// its session's address.
struct Served {
    session: String,
}

fn serve(server: &StandIn) -> Served {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let (server, counted) = (server.clone(), requests.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            counted.fetch_add(1, Ordering::Relaxed);
            let server = server.clone();
            std::thread::spawn(move || {
                let _ = answer(&server, stream);
            });
        }
    });
    Served { session: format!("http://127.0.0.1:{port}/jmap/session") }
}

/// One request on `stream`, answered by the stand-in, and the connection closed.
fn answer(server: &StandIn, stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or_default().to_string(), parts.next().unwrap_or("/").to_string());
    let mut fields: Vec<(String, String)> = Vec::new();
    loop {
        let mut field = String::new();
        if reader.read_line(&mut field)? == 0 || field.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = field.split_once(':') {
            fields.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    let length = fields.iter().find(|(name, _)| name.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse().ok()).unwrap_or(0usize);
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    // The stand-in knows itself by its own name; the path is what it reads.
    let origin = SESSION.trim_end_matches("/jmap/session");
    let named: Vec<(&str, &str)> = fields.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
    let mut stream = stream;
    let Ok(answer) = server.answer(&method, &format!("{origin}{target}"), &named, &body) else {
        return write!(stream, "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    };
    let out = answer.body();
    let mut head = format!("HTTP/1.1 {} Answer\r\nContent-Length: {}\r\nConnection: close\r\n", answer.status(), out.len());
    if let Some(kind) = answer.content_type() {
        head.push_str(&format!("Content-Type: {kind}\r\n"));
    }
    if let Some(after) = answer.retry_after() {
        head.push_str(&format!("Retry-After: {after}\r\n"));
    }
    if let Some(target) = answer.location() {
        head.push_str(&format!("Location: {target}\r\n"));
    }
    stream.write_all(head.as_bytes())?;
    stream.write_all(b"\r\n")?;
    stream.write_all(out)
}

/// A stand-in with an Inbox, a Sent folder and a folder inside another, and three messages: the
/// server, and the ids of the Inbox's two.
fn filled() -> (StandIn, Vec<String>) {
    let server = StandIn::new();
    let ids = server.with(|d| {
        let inbox = d.mailbox("Inbox", None, Some("inbox"));
        d.mailbox("Sent", None, Some("sent"));
        let projects = d.mailbox("Projects", None, None);
        let apollo = d.mailbox("Apollo", Some(&projects), None);
        d.deliver(&apollo, &mail("Launch plan", 9), &["$flagged"], "2026-10-15T07:09:00Z");
        vec![
            d.deliver(&inbox, &mail("Kickoff", 1), &["$seen"], "2026-10-15T07:01:00Z"),
            d.deliver(&inbox, &mail("Budget", 2), &[], "2026-10-15T07:02:00Z"),
        ]
    });
    (server, ids)
}

fn run_request(session: &str, email: &str, bearer: bool) -> JmapMailRequest {
    JmapMailRequest {
        account: ACCOUNT,
        email: email.into(),
        session: session.into(),
        bearer,
        window: 50,
        list_folders: true,
        scope: JmapScope::All,
        ..Default::default()
    }
}

/// Every piece of a run with `secret`, the last one last.
fn run(request: &JmapMailRequest, secret: &str, cancel: &Arc<AtomicBool>) -> Vec<JmapMailResult> {
    let mut pieces = Vec::new();
    run_mail_with(request, secret, &Stop::new(cancel.clone()), &mut |piece| pieces.push(piece));
    pieces
}

#[test]
fn a_run_reads_the_folders_and_the_newest_mail_over_http() {
    let (server, _) = filled();
    let served = serve(&server);
    let pieces = run(&run_request(&served.session, "ada@example.org", true), TOKEN, &Arc::new(AtomicBool::new(false)));
    let last = pieces.last().unwrap();
    assert!(!last.partial && last.whole && !last.stopped && !last.auth_refused, "a clean run: {:?}", last.errors);
    assert!(last.errors.is_empty(), "{:?}", last.errors);
    assert!(pieces[..pieces.len() - 1].iter().all(|piece| piece.partial), "only the last piece ends the run");
    let listing = pieces.iter().find_map(|piece| piece.listing.as_ref()).expect("the folders came");
    let names: Vec<&str> = listing.folders.iter().map(|folder| folder.name.as_str()).collect();
    for name in ["Inbox", "Sent", "Projects", "Apollo"] {
        assert!(names.contains(&name), "{name} is listed: {names:?}");
    }
    let subjects: Vec<&str> = pieces.iter().flat_map(|piece| &piece.pages).flat_map(|page| &page.messages).map(|m| m.subject.as_str()).collect();
    for subject in ["Kickoff", "Budget", "Launch plan"] {
        assert!(subjects.contains(&subject), "{subject} came down: {subjects:?}");
    }
    // Every piece carries whose run it is.
    assert!(pieces.iter().all(|piece| piece.account == ACCOUNT && piece.session == served.session));
}

#[test]
fn plain_http_goes_only_to_this_computer() {
    let pieces = run(&run_request("http://jmap.example/jmap/session", "ada@example.org", true), TOKEN, &Arc::new(AtomicBool::new(false)));
    assert_eq!(pieces.len(), 1);
    assert!(!pieces[0].whole && !pieces[0].errors.is_empty(), "refused before anything was sent");
}

/// A loopback server that answers every request with `answer` and closes: its port, and how many
/// connections it took.
fn fixed(answer: String) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let taken = Arc::new(AtomicUsize::new(0));
    let counted = taken.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            counted.fetch_add(1, Ordering::Relaxed);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) && line != "\r\n" {
                line.clear();
            }
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    (port, taken)
}

/// Another server on this computer (another port, so another origin) that nobody should reach.
fn elsewhere() -> (u16, Arc<AtomicUsize>) {
    fixed("HTTP/1.1 500 Nobody\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into())
}

#[test]
fn a_session_redirected_to_another_server_is_not_followed() {
    let (other, reached) = elsewhere();
    let (port, _) =
        fixed(format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{other}/jmap/session\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"));
    let session = format!("http://127.0.0.1:{port}/jmap/session");
    let pieces = run(&run_request(&session, "ada@example.org", true), TOKEN, &Arc::new(AtomicBool::new(false)));
    let last = pieces.last().unwrap();
    assert!(!last.partial && !last.whole && !last.errors.is_empty(), "{last:?}");
    assert!(!last.errors.iter().any(|line| line.contains(TOKEN)));
    assert_eq!(reached.load(Ordering::Relaxed), 0, "the other server is never reached, the credential with it");
}
