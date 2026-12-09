// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The bridge to a running window: what it sends, to whom, and what it refuses.

use super::*;
use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

#[test]
fn key_only_for_loopback_addresses() {
    let peer = |s: &str| s.parse::<SocketAddr>().ok();
    for (addr, at) in [
        ("127.0.0.1:7981", "127.0.0.1:7981"),
        ("127.0.0.2:7981", "127.0.0.2:7981"),
        ("[::1]:7981", "[::1]:7981"),
        ("[::ffff:127.0.0.1]:7981", "[::ffff:127.0.0.1]:7981"),
        ("localhost:7981", "127.0.0.1:7981"),
        ("localhost:7981", "[::1]:7981"),
        ("LocalHost:7981", "127.0.0.1:7981"),
    ] {
        assert!(may_send_key(addr, peer(at)), "{addr} at {at}");
    }
    for (addr, at) in [
        ("192.0.2.20:7981", "192.0.2.20:7981"),
        ("10.0.0.7:7981", "10.0.0.7:7981"),
        ("[fe80::1]:7981", "[fe80::1]:7981"),
        ("0.0.0.0:7981", "127.0.0.1:7981"),
        // Host names other than localhost: even when they lead to this machine.
        ("workstation:7981", "127.0.1.1:7981"),
        ("example.org:7981", "93.184.215.14:7981"),
        ("localhost.example.org:7981", "127.0.0.1:7981"),
        // `localhost` that does not lead to a loopback address.
        ("localhost:7981", "192.0.2.20:7981"),
    ] {
        assert!(!may_send_key(addr, peer(at)), "{addr} at {at}");
    }
    // No peer address: no key.
    assert!(!may_send_key("127.0.0.1:7981", None));
}

/// A stand-in for the app on 127.0.0.1: every request line goes to the returned channel and
/// gets `answer(request)`: a reply and whether to close the connection after it, or `None`
/// to close it without a reply (the app quit).
fn fake_app(answer: impl Fn(&Value) -> Option<(Value, bool)> + Send + Sync + 'static) -> (u16, Receiver<Value>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = channel();
    let answer = Arc::new(answer);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (tx, answer) = (tx.clone(), answer.clone());
            std::thread::spawn(move || {
                let mut out = stream.try_clone().unwrap();
                for line in BufReader::new(stream).lines() {
                    let Ok(req) = serde_json::from_str::<Value>(&line.unwrap_or_default()) else { return };
                    // The challenge is the bridge's own; the tests look at the requests.
                    if req["method"] != "auth.challenge" {
                        let _ = tx.send(req.clone());
                    }
                    let Some((mut reply, close)) = answer(&req) else { return };
                    reply["id"] = req["id"].clone();
                    if writeln!(out, "{reply}").is_err() || close {
                        return;
                    }
                }
            });
        }
    });
    (port, rx)
}

/// What the real app answers to a challenge, holding `key`.
fn prove(req: &Value, key: &str) -> Value {
    json!({"ok": true, "result": {"proof": mailcraft_control_key::proof::proof(key, req["params"]["nonce"].as_str().unwrap_or(""))}})
}

fn fixed_key(key: &'static str) -> KeyFinder {
    Box::new(move |_| Ok(key.to_string()))
}

const WAIT: Duration = Duration::from_secs(5);

#[test]
fn sends_the_key_to_loopback() {
    let (port, seen) =
        fake_app(|req| Some(if req["method"] == "auth.challenge" { (prove(req, "k1"), false) } else { (json!({"ok": true, "result": 7}), false) }));
    for host in ["127.0.0.1", "localhost"] {
        let mut r = Remote::connect_with(&format!("{host}:{port}"), fixed_key("k1")).unwrap();
        assert!(r.key_warning().is_none(), "{host}");
        assert_eq!(r.call("mailbox.inspect", json!({})).unwrap(), json!(7));
        assert_eq!(seen.recv_timeout(WAIT).unwrap()["key"], "k1", "{host}");
    }
}

#[test]
fn every_request_is_marked_as_an_agents() {
    let (port, seen) =
        fake_app(|req| Some(if req["method"] == "auth.challenge" { (prove(req, "k1"), false) } else { (json!({"ok": true, "result": 1}), false) }));
    let mut r = Remote::connect_with(&format!("127.0.0.1:{port}"), fixed_key("k1")).unwrap().with_allow(vec![mailcraft_engine::agent::Class::Input]);
    // Whatever the params say.
    r.call("engine.execute", json!({"command": "mail.flag", "agent": null, "params": {"agent": false}})).unwrap();
    let req = seen.recv_timeout(WAIT).unwrap();
    assert_eq!(req["agent"], json!({"allow": ["input"]}));
}

#[test]
fn coordinated_request_with_lost_reply_is_not_replayed() {
    let (port, seen) = fake_app(|req| {
        if req["method"] == "auth.challenge" {
            Some((prove(req, "k1"), false))
        } else {
            None // The command was received; its reply was lost.
        }
    });
    let mut remote = Remote::connect_with(&format!("127.0.0.1:{port}"), fixed_key("k1")).unwrap().without_replay();
    let error = remote.call("engine.execute", json!({"command": "mail.flag", "params": {"id": 1}})).unwrap_err();
    assert!(error.contains("may have run the request") && error.contains("not sent again"), "{error}");
    let requests: Vec<Value> = seen.try_iter().collect();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0]["method"], "engine.execute");
}

#[test]
fn coordinated_unauthorized_request_is_not_resent() {
    let (port, seen) = fake_app(|req| {
        Some(if req["method"] == "auth.challenge" { (prove(req, "k1"), false) } else { (json!({"ok": false, "error": "unauthorized"}), true) })
    });
    let mut remote = Remote::connect_with(&format!("127.0.0.1:{port}"), fixed_key("k1")).unwrap().without_replay();
    assert!(remote.call("mailbox.inspect", json!({})).unwrap_err().contains("unauthorized"));
    assert_eq!(seen.try_iter().count(), 1);
}

/// A request the app read and then went away from (no answer, the connection closed) may have
/// run: it is not sent again, and the error says so (AU3-R2).
#[test]
fn a_request_without_an_answer_is_never_sent_twice() {
    let (port, seen) = fake_app(|req| if req["method"] == "auth.challenge" { Some((prove(req, "k1"), false)) } else { None });
    let mut r = Remote::connect_with(&format!("127.0.0.1:{port}"), fixed_key("k1")).unwrap();
    let e = r.call("engine.execute", json!({"command": "mail.delete", "params": {"id": 7}})).unwrap_err();
    assert!(e.contains("may have run") && e.contains("not sent again"), "{e}");
    std::thread::sleep(Duration::from_millis(200));
    let sent: Vec<Value> = seen.try_iter().collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["method"], "engine.execute");
    // The next request goes on a new connection, as ever.
    r.call("mailbox.inspect", json!({})).unwrap_err();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(seen.try_iter().count(), 1);
}

#[test]
fn no_key_for_other_hosts_and_a_clear_error() {
    // There is no LAN address to test with here: same stand-in, with the decision a LAN
    // address gets.
    let (port, seen) = fake_app(|req| {
        Some(if req.get("key").is_some() { (json!({"ok": true, "result": 1}), false) } else { (json!({"ok": false, "error": "unauthorized"}), true) })
    });
    let finder: KeyFinder = Box::new(|_| Err("the key must not be read for another host".to_string()));
    let mut r = Remote::connect_with(&format!("127.0.0.1:{port}"), finder).unwrap();
    r.send_key = false;
    assert!(r.key_warning().is_some_and(|w| w.contains("not a loopback address")));
    let e = r.call("mailbox.inspect", json!({})).unwrap_err();
    assert!(e.contains("not a loopback address") && e.contains("not sent"), "{e}");
    assert!(seen.recv_timeout(WAIT).unwrap().get("key").is_none());
}

/// An answer is read within a bound (AU3-R3): from a program that has not proved it holds the
/// key, 1 MiB. Over it the connection is dropped, the error says why, and the request is not sent
/// again.
#[test]
fn an_overlong_answer_drops_the_connection() {
    let (port, seen) = fake_app(|_| Some((json!({"ok": true, "result": "x".repeat(2 << 20)}), false)));
    let mut r = Remote::connect_with(&format!("127.0.0.1:{port}"), fixed_key("k1")).unwrap();
    r.send_key = false;
    let e = r.call("mailbox.inspect", json!({})).unwrap_err();
    assert!(e.contains("too long"), "{e}");
    assert!(r.conn.is_none());
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(seen.try_iter().count(), 1);
    // Within the bound, as ever.
    assert_eq!(read_line_within(&"x".repeat(1000)), Some(1001));
}

/// The length of what `read_reply` takes from a peer that sends `line`, when it takes it.
fn read_line_within(line: &str) -> Option<usize> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let line = format!("{line}\n");
    std::thread::spawn(move || {
        if let Some(Ok(mut s)) = listener.incoming().next() {
            let _ = s.write_all(line.as_bytes());
        }
    });
    let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    read_reply(&mut BufReader::new(stream), MAX_LINE).ok().map(|r| r.len())
}
