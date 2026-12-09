// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pages opened in the system's browser: what is allowed out, what it is written as, and the
//! commands that launch it (never through a shell, never with an address an option could be).

use super::*;

/// Records what it was asked to open, and with which token.
#[derive(Default)]
struct Fake(Mutex<Vec<(String, Option<String>)>>);

impl Launch for Fake {
    fn launch(&self, url: &str, token: Option<&str>) -> bool {
        self.0.lock().unwrap().push((url.to_string(), token.map(str::to_string)));
        true
    }
}

fn browser() -> (Arc<Fake>, Browser<u32>) {
    let fake = Arc::new(Fake::default());
    (fake.clone(), Browser::new(fake))
}

#[test]
fn a_page_opens_with_the_token_the_window_was_given() {
    let (fake, browser) = browser();
    let (_, rx) = browser.open("https://login.example/authorize");
    let now = Instant::now();
    let next = browser.pump(&mut || Some(7), now);
    assert_eq!(next, Some(TOKEN_WAIT));
    assert!(fake.0.lock().unwrap().is_empty(), "waits for its token");
    browser.token_arrived(&8, "other".into());
    browser.token_arrived(&7, "tok-7".into());
    assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap());
    assert_eq!(*fake.0.lock().unwrap(), vec![("https://login.example/authorize".to_string(), Some("tok-7".to_string()))]);
    // Nothing left waiting, and a late answer for it opens nothing more.
    browser.token_arrived(&7, "tok-7".into());
    assert_eq!(browser.pump(&mut || None, now), None);
}

#[test]
fn web_addresses_the_parser_rejects_are_refused() {
    // `webbrowser` would take these for relative file paths and open a `file:` address.
    for url in ["http://a b/../../../etc/hosts", "https://x:99999/", "http://[bad/x", "http://", "https://"] {
        assert!(!openable(url), "{url:?}");
        assert!(!system_open(url), "{url:?}");
    }
    assert!(openable("https://a.example:8443/x?y#z"));
}

#[test]
fn only_web_mail_and_phone_addresses_reach_the_system() {
    for url in ["https://a.example/", "HTTP://a.example", "mailto:ada@example.org", "tel:+441234"] {
        assert!(openable(url), "{url:?}");
    }
    for url in
        ["file:///etc/passwd", "smb://host/share", "ms-msdt:/id", "search-ms:query=x", "javascript:x", "data:,x", "cid:x", "", "https://a.example/\n"]
    {
        assert!(!openable(url), "{url:?}");
        assert!(!system_open(url), "{url:?}");
    }
}

#[test]
fn nothing_but_a_plain_checked_address_is_given_to_a_launcher() {
    for url in [
        "-x",
        "--help",
        "file:///etc/passwd",
        "https://a.example/ b",
        "https://a.example/\"q\"",
        "https://a.example/\n",
        "https://a.example/\\",
        "",
        "ht",
        "https:",
        "xhttps://a.example/",
        "https://caf\u{e9}.example/",
    ] {
        assert!(windows_command(url, None).is_none(), "{url:?}");
        assert!(macos_command(url).is_none(), "{url:?}");
        assert!(unix_commands(url, Some("firefox")).is_empty(), "{url:?}");
    }
    let long = format!("https://a.example/{}", "x".repeat(70_000));
    assert!(windows_command(&long, None).is_none());
}
