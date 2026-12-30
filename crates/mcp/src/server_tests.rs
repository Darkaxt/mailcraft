// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The stdio stream is read within bounds (AU3-R4): a line over 1 MiB is answered with an error
//! that carries the request's own `id` (#1436), its rest is read past, and the next line is
//! served; what an error gives back of the client's own words is short.

use std::io::{BufRead, BufReader, Cursor};

use proptest::prelude::*;
use serde_json::{Value, json};

use crate::{Headless, Server};

fn replies_from(input: impl BufRead) -> Vec<Value> {
    let mut s = Server::new(Box::new(Headless::default()));
    let mut out = Vec::new();
    s.serve(input, &mut out).unwrap();
    String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn replies(input: Vec<u8>) -> Vec<Value> {
    replies_from(Cursor::new(input))
}

/// A request whose params take it past the bound: `{"jsonrpc":"2.0","method":"ping",<before>"params":{"pad":"x…"}<after>}`.
fn padded(before: &str, after: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","method":"ping",{before}"params":{{"pad":"{}"}}{after}}}"#, "x".repeat(MAX_LINE + 1000))
}

/// The `id` the refusal of `line` (over the bound) carries; the line after it is served as ever.
/// Read whole and three bytes at a time, so that what is looked for falls across reads.
fn id_of_refusal(line: &str) -> Value {
    let mut input = line.as_bytes().to_vec();
    input.extend_from_slice(b"\n{\"jsonrpc\":\"2.0\",\"id\":\"next\",\"method\":\"ping\"}\n");
    let whole = replies(input.clone());
    assert_eq!(whole.len(), 2, "{whole:?}");
    assert_eq!(whole[0]["error"]["code"], -32600);
    assert!(whole[0].to_string().len() < 400, "{}", whole[0]);
    assert_eq!(whole[1], json!({"jsonrpc": "2.0", "id": "next", "result": {}}));
    assert_eq!(replies_from(BufReader::with_capacity(3, Cursor::new(input))), whole);
    whole[0]["id"].clone()
}

#[test]
fn an_overlong_line_is_answered_and_the_next_one_served() {
    let big = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"ping","params":{{"pad":"{}"}}}}"#, "x".repeat(2 << 20));
    let mut input = big.into_bytes();
    input.push(b'\n');
    input.extend_from_slice(br#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#);
    input.push(b'\n');
    let r = replies(input);
    assert_eq!(r.len(), 2, "{r:?}");
    assert_eq!(r[0]["error"]["code"], -32600);
    // Its own id, so that the client can tell which request was refused (#1436).
    assert_eq!(r[0]["id"], 1);
    assert!(r[0]["error"]["message"].as_str().unwrap().contains("line too long"));
    assert!(r[0].to_string().len() < 300);
    assert_eq!(r[1], json!({"jsonrpc": "2.0", "id": 2, "result": {}}));
}

#[test]
fn a_line_that_is_not_utf8_is_answered_and_serving_goes_on() {
    let mut input = b"\xff\xfe\n".to_vec();
    input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n");
    let r = replies(input);
    assert_eq!(r.len(), 2);
    assert_eq!(r[0]["error"]["code"], -32700);
    assert_eq!(r[1]["id"], 2);
}

#[test]
fn errors_give_back_little_of_the_clients_words() {
    let mut s = Server::new(Box::new(Headless::default()));
    let long = "m".repeat(100_000);
    for (method, params) in [(long.as_str(), json!({})), ("resources/read", json!({"uri": long}))] {
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        let r: Value = serde_json::from_str(&s.handle_line(&line).unwrap()).unwrap();
        let message = r["error"]["message"].as_str().unwrap();
        assert!(message.chars().count() < 260, "{} characters", message.len());
    }
    // A tool's name and a command's id, too.
    for (name, args) in [(long.as_str(), json!({})), ("execute", json!({"command": long}))] {
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}}).to_string();
        let r: Value = serde_json::from_str(&s.handle_line(&line).unwrap()).unwrap();
        // (Framed, as every error an agent is given is.)
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        let frame = crate::tools::UNTRUSTED_OPEN.len() + crate::tools::UNTRUSTED_CLOSE.len();
        assert!(text.chars().count() < 260 + frame, "{} characters", text.len());
    }
    assert_eq!(crate::server::clip("short"), "short");
    assert_eq!(crate::server::clip(&"é".repeat(300)).chars().count(), 201);
}

#[test]
fn a_leading_utf8_bom_is_ignored() {
    // Windows PowerShell 5.1 writes a BOM at the start of redirected stdin.
    let mut s = Server::new(Box::new(Headless::default()));
    let line = format!("\u{feff}{}", json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}));
    let r: Value = serde_json::from_str(&s.handle_line(&line).unwrap()).unwrap();
    assert_eq!(r["result"]["serverInfo"]["name"], "mailcraft");
    assert!(s.handle_line("\u{feff}\r\n").is_none());
}
