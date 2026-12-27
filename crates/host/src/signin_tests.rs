// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use mailcraft_model::sync::Tokens;

use crate::signin::{
    Ending, Endpoints, FavoritesRefusal, NetError, Page, SignIns, Why, forget, hint_of, keep_refresh, page, renewed, sensible_email,
    signed_in_address,
};
use crate::{Platform, PlatformError, Redirect, SecretError, SecretStore};

#[derive(Default)]
struct Kept(Mutex<HashMap<String, String>>);

impl SecretStore for Kept {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).get(key).cloned()
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(key.to_string(), secret.to_string());
        Ok(())
    }

    fn delete(&self, key: &str) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(key);
    }
}

struct Phone(Option<Arc<Kept>>);

impl Platform for Phone {
    fn secrets(&self) -> Option<Arc<dyn SecretStore>> {
        self.0.clone().map(|k| k as Arc<dyn SecretStore>)
    }
}

#[test]
fn only_a_shape_of_address_is_one() {
    assert!(sensible_email("ada@lumen.example"));
    for bad in ["", "ada", "@lumen.example", "ada@", "a@b@c", "ada @lumen.example", "ada@lumen.example\u{7}"] {
        assert!(!sensible_email(bad), "{bad:?}");
    }
    assert!(!sensible_email(&format!("{}@lumen.example", "a".repeat(300))));
    assert_eq!(hint_of("  ada@lumen.example "), "ada@lumen.example");
    assert_eq!(hint_of("not an address"), "");
}

#[test]
fn who_signed_in_is_what_microsoft_names_and_nothing_else() {
    let tokens = |email: &str| Tokens { email: email.to_string(), ..Default::default() };
    assert_eq!(signed_in_address(&tokens(" ada@lumen.example ")).as_deref(), Some("ada@lumen.example"));
    assert_eq!(signed_in_address(&tokens("")), None);
    assert_eq!(signed_in_address(&tokens("not an address")), None);
}

#[test]
fn one_sign_in_at_a_time_and_the_first_address_only() {
    let signins = SignIns::default();
    // Nobody waits: the address finds nothing to go to.
    assert!(!signins.deliver("x:/y".to_string()));
    let place = signins.begin().unwrap();
    assert!(signins.begin().is_none());
    let rx = signins.arm();
    assert!(!signins.deliver("x".repeat(9 * 1024)), "too long");
    assert!(signins.deliver("x:/first".to_string()));
    assert!(!signins.deliver("x:/second".to_string()));
    assert_eq!(rx.try_recv().unwrap(), "x:/first");
    signins.cancel();
    assert!(place.cancel_flag().load(std::sync::atomic::Ordering::Acquire));
    drop(place);
    assert!(signins.begin().is_some());
}

#[test]
fn a_refresh_token_is_kept_under_the_graph_name_and_forgotten_with_it() {
    let kept = Arc::new(Kept::default());
    let phone = Phone(Some(kept.clone()));
    keep_refresh(&phone, "Ada@Lumen.Example", "r1").unwrap();
    assert_eq!(kept.get("refresh:ada@lumen.example|graph").as_deref(), Some("r1"));
    kept.set("password:ada@lumen.example|graph", "p").unwrap();
    forget(&phone, "ada@lumen.example").unwrap();
    assert!(kept.0.lock().unwrap().is_empty());
}

/// A store that refuses to remove the refresh token, and removes everything else.
struct Clings(Kept);

impl SecretStore for Clings {
    fn get(&self, key: &str) -> Option<String> {
        self.0.get(key)
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        self.0.set(key, secret)
    }

    fn delete(&self, key: &str) {
        let _ = self.remove(key);
    }

    fn remove(&self, key: &str) -> Result<(), SecretError> {
        if key.starts_with("refresh:") {
            return Err(SecretError::Refused);
        }
        self.0.delete(key);
        Ok(())
    }
}

struct ClingyPhone(Arc<Clings>);

impl Platform for ClingyPhone {
    fn secrets(&self) -> Option<Arc<dyn SecretStore>> {
        Some(self.0.clone())
    }
}

#[test]
fn a_store_that_refuses_to_forget_is_said_and_the_other_kinds_still_go() {
    let store = Arc::new(Clings(Kept::default()));
    store.set("refresh:ada@lumen.example|graph", "r1").unwrap();
    store.set("password:ada@lumen.example|graph", "p").unwrap();
    assert!(forget(&ClingyPhone(store.clone()), "ada@lumen.example").is_err());
    assert_eq!(store.get("refresh:ada@lumen.example|graph").as_deref(), Some("r1"));
    assert_eq!(store.get("password:ada@lumen.example|graph"), None);
}

/// A token endpoint on this machine that answers one request with tokens, after `meanwhile`;
/// gives its port and, joined, the request it was sent.
// (A helper, not a test: clippy counts only test functions as tests.)
#[allow(clippy::unwrap_used)]
fn token_endpoint_once(meanwhile: impl FnOnce() + Send + 'static) -> (u16, std::thread::JoinHandle<String>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        // (The whole request: its head, then as many body bytes as it says, within a few seconds.)
        conn.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
        let mut seen: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 2048];
        loop {
            let text = String::from_utf8_lossy(&seen).into_owned();
            if let Some(end) = text.find("\r\n\r\n") {
                let length = text[..end]
                    .lines()
                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()))
                    .unwrap_or(0);
                if seen.len() >= end + 4 + length {
                    break;
                }
            }
            match conn.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => seen.extend_from_slice(&chunk[..n]),
            }
        }
        meanwhile();
        let body = r#"{"token_type":"Bearer","expires_in":3600,"access_token":"acc-ess.tok_en","refresh_token":"re-fresh.tok_en"}"#;
        let reply = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        conn.write_all(reply.as_bytes()).unwrap();
        String::from_utf8_lossy(&seen).into_owned()
    });
    (port, server)
}

/// A phone whose browser sends the owner straight back with a code.
struct Straight {
    signins: Arc<SignIns>,
}

impl Platform for Straight {
    fn redirect(&self) -> Redirect {
        Redirect::CustomScheme("work.mailcraft.android".to_string())
    }

    fn open_sign_in_page(&self, url: &str) -> Result<(), PlatformError> {
        let state = url.split(['?', '&']).find_map(|f| f.strip_prefix("state=")).unwrap_or_default().to_string();
        self.signins.deliver(format!("work.mailcraft.android://oauth2redirect?code=the-code&state={state}"));
        Ok(())
    }
}

#[test]
fn a_sign_in_called_off_while_its_tokens_are_traded_gives_no_tokens() {
    use std::sync::atomic::{AtomicBool, Ordering};

    for why in [Why::Account, Why::Permission] {
        let cancel = Arc::new(AtomicBool::new(false));
        // (The owner presses Cancel while the token endpoint is answering.)
        let (port, server) = {
            let cancel = cancel.clone();
            token_endpoint_once(move || cancel.store(true, Ordering::Release))
        };
        let signins = Arc::new(SignIns::default());
        let phone = Straight { signins: signins.clone() };
        let endpoints = Endpoints {
            authorize: "http://127.0.0.1:9/authorize".into(),
            token: format!("http://127.0.0.1:{port}/token"),
            scope: "mail.read offline_access".into(),
            consent: "graph.send".into(),
            fewer: String::new(),
            lesser: String::new(),
        };
        let place = signins.begin().unwrap();
        let landed = signins.arm();
        let result = page(&phone, landed, &signins.armer(), &endpoints, "", why, &cancel);
        drop(place);
        assert!(server.join().unwrap().contains("the-code"));
        match (why, result) {
            (Why::Account, Page::Ended(Ending::Cancelled)) => {}
            (Why::Permission, Page::Refused(FavoritesRefusal::Other(NetError::SignInCancelled))) => {}
            (_, Page::Tokens(_)) => panic!("{why:?}: tokens were taken after Cancel"),
            _ => panic!("{why:?}: not ended as called off"),
        }
    }
}

/// A device whose browser comes back to the port the page was told, as the fork's phone does. Holds
/// whether it was told so.
struct ByPort(Arc<std::sync::atomic::AtomicBool>);

impl Platform for ByPort {
    fn open_sign_in_page(&self, url: &str) -> Result<(), PlatformError> {
        use std::io::{Read, Write};
        let field = |name: &str| url.split(['?', '&']).find_map(|f| f.strip_prefix(name)).unwrap_or_default().to_string();
        let state = field("state=");
        let port = field("redirect_uri=http%3A%2F%2Flocalhost%3A").parse::<u16>().map_err(|_| PlatformError::Unsupported)?;
        // (The wait begins once the page is open: the browser comes from another thread.)
        std::thread::spawn(move || {
            let Ok(mut conn) = std::net::TcpStream::connect(("127.0.0.1", port)) else { return };
            let _ = write!(conn, "GET /?code=the-code&state={state} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n");
            let _ = conn.read(&mut [0u8; 512]);
        });
        Ok(())
    }

    fn sign_in_returned(&self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

#[test]
fn a_platform_without_a_scheme_signs_in_through_its_own_port() {
    use std::sync::atomic::{AtomicBool, Ordering};
    // (A phone keeps an app that has long been behind the browser off the network: it has to be told,
    // so that it comes to the front, before the tokens are asked for and not after.)
    let (told, told_before) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (port, server) = {
        let (told, told_before) = (told.clone(), told_before.clone());
        token_endpoint_once(move || told_before.store(told.load(Ordering::Acquire), Ordering::Release))
    };
    let signins = Arc::new(SignIns::default());
    let endpoints = Endpoints {
        authorize: "http://127.0.0.1:9/authorize".into(),
        token: format!("http://127.0.0.1:{port}/token"),
        scope: "mail.read offline_access".into(),
        consent: "graph.send".into(),
        fewer: String::new(),
        lesser: String::new(),
    };
    let cancel = AtomicBool::new(false);
    let landed = signins.arm();
    let result = page(&ByPort(told), landed, &signins.armer(), &endpoints, "", Why::Account, &cancel);
    assert!(matches!(result, Page::Tokens(_)), "the sign-in didn't come back through the port");
    let asked = server.join().unwrap();
    assert!(asked.contains("the-code") && asked.contains("localhost"), "the trade names the same address");
    assert!(told_before.load(Ordering::Acquire), "the platform is told before the tokens are asked for");
}

#[test]
fn a_check_writes_nothing_and_a_renewed_sign_in_replaces_only_the_one_it_began_with() {
    let kept = Arc::new(Kept::default());
    let phone = Phone(Some(kept.clone()));
    let key = "refresh:ada@lumen.example|graph";
    let tokens = |email: &str, refresh: &str| Tokens { email: email.to_string(), refresh: refresh.into(), ..Default::default() };
    // Somebody else's, or none: nothing to keep.
    assert!(renewed("ada@lumen.example", &tokens("bob@lumen.example", "theirs"), "old").is_none());
    assert!(renewed("ada@lumen.example", &tokens("ada@lumen.example", ""), "old").is_none());
    // The account's own is given back, not written: the caller keeps it once it knows the account is there.
    let fresh = renewed("ada@lumen.example", &tokens("ada@lumen.example", "rotated-secret"), "old-secret").unwrap();
    assert!(kept.0.lock().unwrap().is_empty());
    assert!(!format!("{fresh:?}").contains("secret"));
    // Forgotten meanwhile: nothing is put back.
    fresh.keep(&phone, "ada@lumen.example");
    assert_eq!(kept.get(key), None);
    // Replaced by a newer sign-in meanwhile: the newer one stays.
    kept.set(key, "newer-secret").unwrap();
    fresh.keep(&phone, "ada@lumen.example");
    assert_eq!(kept.get(key).as_deref(), Some("newer-secret"));
    // Still the one it began with: replaced.
    kept.set(key, "old-secret").unwrap();
    fresh.keep(&phone, "Ada@Lumen.Example");
    assert_eq!(kept.get(key).as_deref(), Some("rotated-secret"));
    // No store: nothing, and no panic.
    fresh.keep(&Phone(None), "ada@lumen.example");
}
