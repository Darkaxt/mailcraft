// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit test for the `--e2e` send gate in the Graph stand-in.

use std::time::Duration;

use super::*;

fn http_call(port: u16, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    stream.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    let req = match body {
        Some(b) => format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {TOKEN}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
            b.len()
        ),
        None => format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {TOKEN}\r\nConnection: close\r\n\r\n"),
    };
    stream.write_all(req.as_bytes()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let status: u16 = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, body.to_string())
}

#[test]
fn e2e_send_gate_holds_and_releases_sends() {
    let server = StandIn::start().unwrap();
    server.enable_e2e_controls();
    let port = server.port;

    // Turn holding on.
    assert_eq!(http_call(port, "POST", "/_e2e/hold-sends", None).0, 204);

    // Start a send on a background thread: it parks before being answered.
    let send_body = json!({
        "message": {
            "subject": "Gated send",
            "body": { "contentType": "Text", "content": "Hello" },
            "toRecipients": [{ "emailAddress": { "address": "ada@example.org" } }]
        }
    })
    .to_string();
    let sender = std::thread::spawn(move || http_call(port, "POST", "/v1.0/me/sendMail", Some(&send_body)));

    // Wait until the gate counts 1 held send.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let (status, body) = http_call(port, "GET", "/_e2e/held-sends", None);
        assert_eq!(status, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        if v["held"].as_u64() == Some(1) {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "send was never held");
        std::thread::sleep(Duration::from_millis(10));
    }

    // Another request is still answered while the send is parked.
    let (status, _) = http_call(port, "GET", "/v1.0/me/mailFolders", None);
    assert_eq!(status, 200);

    // Release: the parked send completes and files one message in Sent Items.
    assert_eq!(http_call(port, "POST", "/_e2e/release-sends", None).0, 204);
    assert_eq!(sender.join().unwrap().0, 202);

    let sent_items = server.state().well_known("sentitems");
    let sent_count = server.state().mailbox.messages.values().filter(|m| m.folder == sent_items && m.subject == "Gated send").count();
    assert_eq!(sent_count, 1);
}
