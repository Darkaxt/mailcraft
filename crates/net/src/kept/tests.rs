// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Connections kept open: reused when the answer leaves them fit, dropped otherwise, and a
//! request that would happen twice never asked on one that waited, nor asked again.

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::*;
use crate::fake::{FakeKeptHttp, Kept, kept_answer};
use crate::http::{MAX_BODY, read_reply_kept};

const SOON: Duration = Duration::from_secs(5);

fn url(server: &FakeKeptHttp, path: &str) -> Url {
    Url::parse(&server.url(path)).unwrap()
}

fn get(pool: &Pool, at: &Url) -> Result<Reply, NetError> {
    pool.request(at, &Request { method: "GET", headers: &[("Accept", "application/json")], body: None, patience: SOON, max_body: MAX_BODY }, true)
}

fn post(pool: &Pool, at: &Url, repeatable: bool) -> Result<Reply, NetError> {
    let headers = [("Content-Type", "application/json")];
    pool.request(at, &Request { method: "POST", headers: &headers, body: Some(b"{}"), patience: SOON, max_body: MAX_BODY }, repeatable)
}

fn pool() -> Pool {
    Pool::new(PER_HOST, MOST, IDLE_FOR)
}

/// Every answer `{"n":…}` with its length, the connection left open.
fn counting() -> FakeKeptHttp {
    FakeKeptHttp::start(|n, _, _| Kept::Answer(kept_answer("200 OK", &format!("{{\"n\":{n}}}"))))
}

#[test]
fn requests_one_after_another_go_on_one_connection() {
    let server = counting();
    let pool = pool();
    let at = url(&server, "/v1.0/me/mailFolders");
    for n in 0..5 {
        let reply = get(&pool, &at).unwrap();
        assert_eq!((reply.status, reply.body), (200, format!("{{\"n\":{n}}}").into_bytes()));
    }
    assert_eq!((server.connections(), server.asked(), pool.waiting()), (1, 5, 1));
    // It asks for the connection to stay open, and nothing a caller says changes that.
    assert!(server.request(0).contains("Connection: keep-alive\r\n"), "{}", server.request(0));
    let told =
        Request { method: "GET", headers: &[("Connection", "close"), ("connection", "upgrade")], body: None, patience: SOON, max_body: MAX_BODY };
    pool.request(&at, &told, true).unwrap();
    let sent = server.request(5).to_ascii_lowercase();
    assert_eq!(sent.matches("connection:").count(), 1, "{sent}");
    assert_eq!(server.connections(), 1);
}

#[test]
fn what_would_happen_twice_never_goes_on_a_connection_that_waited() {
    let server = counting();
    let pool = pool();
    let at = url(&server, "/v1.0/me/sendMail");
    get(&pool, &at).unwrap();
    assert_eq!(pool.waiting(), 1);
    // A POST that may not be asked again has a new connection, however many wait...
    post(&pool, &at, false).unwrap();
    post(&pool, &at, false).unwrap();
    assert_eq!(server.connections(), 3);
    // ...and its connection may serve a read after it.
    assert_eq!(pool.waiting(), 3);
    get(&pool, &at).unwrap();
    assert_eq!(server.connections(), 3);
    // A $batch of reads may go on one that waited.
    post(&pool, &at, true).unwrap();
    assert_eq!(server.connections(), 3);
}

#[test]
fn what_would_happen_twice_is_asked_once_even_when_its_answer_is_lost() {
    // The server takes the request and hangs up before a word of the answer.
    let server =
        FakeKeptHttp::start(|_, _, request| if request.starts_with("POST ") { Kept::Hang } else { Kept::Answer(kept_answer("200 OK", "{}")) });
    let pool = pool();
    let at = url(&server, "/v1.0/me/messages/AAMk/send");
    get(&pool, &at).unwrap();
    let lost = post(&pool, &at, false).unwrap_err();
    assert!(http::is_closed(&lost), "{lost:?}");
    assert_eq!(server.asked(), 2, "the POST was asked once");
    assert!(server.request(1).starts_with("POST "));
}

#[test]
fn an_answer_that_is_still_to_come_is_never_read_as_the_next_ones() {
    // Five "go on"s, then the answer proper late: it must not be taken for the next request's.
    let continues = "HTTP/1.1 100 Continue\r\n\r\n".repeat(5);
    let server = FakeKeptHttp::start(move |n, _, _| {
        if n == 0 {
            let mut answer = continues.as_bytes().to_vec();
            answer.extend(kept_answer("200 OK", "{\"late\":1}"));
            Kept::Answer(answer)
        } else {
            Kept::Answer(kept_answer("200 OK", &format!("{{\"n\":{n}}}")))
        }
    });
    let pool = pool();
    let at = url(&server, "/v1.0/me");
    get(&pool, &at).unwrap_err();
    assert_eq!(pool.waiting(), 0, "the connection with an answer still on it was dropped");
    let reply = get(&pool, &at).unwrap();
    assert_eq!(reply.body, b"{\"n\":1}".to_vec());
    assert_eq!(server.connections(), 2);
    assert!(kept_after(b"HTTP/1.1 100 Continue\r\n\r\n".repeat(5).as_slice()).is_none());
}

/// Bytes to read and a place to write, as a connection.
struct Wire {
    input: Vec<u8>,
    at: usize,
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let rest = &self.input[self.at..];
        let n = rest.len().min(buf.len()).min(7);
        buf[..n].copy_from_slice(&rest[..n]);
        self.at += n;
        Ok(n)
    }
}

impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A connection is kept after an answer only when the reader knows where it ended.
fn kept_after(bytes: &[u8]) -> Option<(Reply, bool)> {
    read_reply_kept(&mut &bytes[..], Instant::now(), SOON, MAX_BODY).ok()
}
