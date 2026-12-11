// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Signing in with an own identity provider, against a fake token service and an in-process
//! loopback browser. Invented example.org identities; no real provider is contacted.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::*;
use crate::fake::{FakeHttp, json_answer};

const PATIENCE: Duration = Duration::from_secs(10);
const SECRET: &str = "not-a-real-client-secret";

fn own(server: &FakeHttp) -> OAuth {
    OAuth {
        provider: OAuthProvider::Custom,
        client_id: "mailcraft-desktop".into(),
        issuer: server.url("/realms/mail"),
        authorize: server.url("/auth"),
        token: server.url("/token"),
        revoke: server.url("/revoke"),
        scopes: "mail".into(),
        ..OAuth::default()
    }
}

/// An identity token from the provider `own` names on the fake at `host`, for its client.
fn jwt(host: &str, address: &str) -> String {
    let now = mailcraft_time::now();
    let claims = serde_json::json!({
        "iss": format!("http://{host}/realms/mail"),
        "aud": "mailcraft-desktop",
        "iat": now - 60,
        "exp": now + 3_540,
        "email": address,
        "name": "Alice Example",
    });
    format!("header.{}.signature", URL_SAFE_NO_PAD.encode(claims.to_string().as_bytes()))
}

/// The token address's good answer to `request` (whose `Host` names the fake it came to).
fn good(request: &str, refresh: &str) -> Vec<u8> {
    let host = request.lines().find_map(|line| line.strip_prefix("Host: ").or_else(|| line.strip_prefix("host: "))).unwrap_or("").trim();
    let mut body = serde_json::json!({
        "token_type": "Bearer",
        "expires_in": 300,
        "access_token": "fake-access",
        "id_token": jwt(host, "alice@example.org"),
    });
    if !refresh.is_empty() {
        body["refresh_token"] = serde_json::json!(refresh);
    }
    json_answer("200 OK", &body.to_string())
}

fn form(server: &FakeHttp, n: usize) -> HashMap<String, String> {
    http::pairs(server.request(n).split_once("\r\n\r\n").unwrap().1).into_iter().collect()
}

type Seen = Arc<Mutex<String>>;

/// A browser on another thread that comes back to the loopback port with a code, and the state
/// the page was given (or another).
fn browser(right_state: bool) -> (impl Fn(&str) + use<>, Seen) {
    browser_adding(right_state, "")
}

/// [`browser`], coming back with `extra` (`&iss=…`, say) after the code and state.
fn browser_adding(right_state: bool, extra: &str) -> (impl Fn(&str) + use<>, Seen) {
    let extra = extra.to_string();
    let seen = Seen::default();
    let kept = seen.clone();
    let opener = move |url: &str| {
        *kept.lock().unwrap() = url.into();
        let args: HashMap<String, String> = http::pairs(url.split_once('?').unwrap().1).into_iter().collect();
        let port: u16 = args["redirect_uri"].strip_prefix("http://127.0.0.1:").unwrap().trim_end_matches('/').parse().unwrap();
        let state = if right_state { args["state"].clone() } else { "somebody-elses".into() };
        let extra = extra.clone();
        std::thread::spawn(move || {
            let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            socket.set_read_timeout(Some(PATIENCE)).unwrap();
            let request = format!("GET /?code=synthetic-code&state={state}{extra} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
            socket.write_all(request.as_bytes()).unwrap();
            let mut answer = Vec::new();
            let _ = socket.read_to_end(&mut answer);
        });
    };
    (opener, seen)
}

fn page_args(seen: &Seen) -> HashMap<String, String> {
    let page = seen.lock().unwrap().clone();
    http::pairs(page.split_once('?').unwrap().1).into_iter().collect()
}

#[test]
fn a_whole_sign_in_against_the_providers_own_addresses() {
    let server = FakeHttp::start(|_, request| good(request, "fake-refresh"));
    let (open, seen) = browser(true);
    let cancel = AtomicBool::new(false);
    let tokens = sign_in_custom(&own(&server), "", "alice@example.org", &open, &cancel).unwrap();
    assert_eq!((tokens.access.as_str(), tokens.refresh.as_str(), tokens.email.as_str()), ("fake-access", "fake-refresh", "alice@example.org"));
    // The page: the client, PKCE S256, the IP-literal redirect, what it is asked for.
    let args = page_args(&seen);
    assert!(seen.lock().unwrap().starts_with(&server.url("/auth?")));
    assert_eq!((args["client_id"].as_str(), args["code_challenge_method"].as_str()), ("mailcraft-desktop", "S256"));
    assert_eq!(args["scope"], "openid email offline_access mail");
    assert!(args["redirect_uri"].starts_with("http://127.0.0.1:") && args["redirect_uri"].ends_with('/'));
    assert_eq!(args["login_hint"], "alice@example.org");
    // The trade: the code, the verifier whose hash the page got, the same redirect, no secret.
    let trade = form(&server, 0);
    assert!(server.request(0).starts_with("POST /token "));
    assert_eq!((trade["grant_type"].as_str(), trade["code"].as_str()), ("authorization_code", "synthetic-code"));
    assert_eq!(challenge(&trade["code_verifier"]), args["code_challenge"]);
    assert_eq!(trade["redirect_uri"], args["redirect_uri"]);
    assert!(!trade.contains_key("client_secret"));
}

#[test]
fn a_client_secret_goes_to_the_token_address_alone_and_never_into_an_error() {
    let server =
        FakeHttp::answering(json_answer("401 Unauthorized", &format!(r#"{{"error":"invalid_client","error_description":"bad secret {SECRET}"}}"#)));
    let (open, seen) = browser(true);
    let cancel = AtomicBool::new(false);
    let error = sign_in_custom(&own(&server), SECRET, "alice@example.org", &open, &cancel).unwrap_err();
    assert_eq!(authorization(&server, 0).as_deref(), Some(basic("mailcraft-desktop", SECRET).as_str()));
    assert!(!seen.lock().unwrap().contains(SECRET), "the secret went through the browser");
    // In fixed words: the provider's own text is never shown.
    let shown = format!("{error} {error:?}");
    assert!(!shown.contains(SECRET) && !shown.contains("bad secret"), "{shown}");
    assert!(shown.contains("client id"), "{shown}");
}

#[test]
fn a_code_with_the_wrong_state_is_never_traded() {
    let server = FakeHttp::start(|_, request| good(request, "r"));
    let (open, _) = browser(false);
    let cancel = AtomicBool::new(false);
    let outcome = custom::sign_in_custom_refused(&own(&server), "", "", &open, &cancel, Some(Duration::from_millis(1_500)));
    assert!(matches!(outcome.map_err(|r| r.error), Err(NetError::SignInTimedOut)));
    assert_eq!(server.asked(), 0);
}

/// The `Authorization` header of request `n`, when it has one.
fn authorization(server: &FakeHttp, n: usize) -> Option<String> {
    let request = server.request(n);
    let head = request.split_once("\r\n\r\n").map_or(request.as_str(), |(head, _)| head).to_string();
    head.lines()
        .find_map(|line| line.split_once(':').filter(|(name, _)| name.eq_ignore_ascii_case("authorization")).map(|(_, v)| v.trim().to_string()))
}

/// RFC 6749 §2.3.1 by hand: each form-encoded, joined by a colon, in base64.
fn basic(id: &str, secret: &str) -> String {
    format!("Basic {}", mailcraft_charset::base64::STANDARD.encode(format!("{}:{}", http::encode(id), http::encode(secret)).as_bytes()))
}

#[test]
fn the_header_never_comes_back_in_an_error() {
    let header = basic("mailcraft-desktop", SECRET);
    let echo = format!(r#"{{"error":"invalid_client","error_description":"got {}"}}"#, header);
    let server = FakeHttp::answering(json_answer("401 Unauthorized", &echo));
    let error = refresh_custom(&own(&server), SECRET, "old").unwrap_err();
    let shown = format!("{error} {error:?}");
    assert!(!shown.contains(header.trim_start_matches("Basic ")) && !shown.contains(SECRET), "{shown}");
    assert!(error.is_refused_sign_in());
}

#[test]
fn an_answer_naming_the_issuer_is_taken_and_one_naming_another_never_traded() {
    // RFC 9207 §2.4.
    let server = FakeHttp::start(|_, request| good(request, "r"));
    let issuer = own(&server).issuer;
    let (open, _) = browser_adding(true, &format!("&iss={}", http::encode(&issuer)));
    assert!(sign_in_custom(&own(&server), "", "", &open, &AtomicBool::new(false)).is_ok());
    let other = FakeHttp::start(|_, request| good(request, "r"));
    let (open, _) = browser_adding(true, "&iss=https%3A%2F%2Fevil.example%2Frealms%2Fmail");
    let error = sign_in_custom(&own(&other), "", "", &open, &AtomicBool::new(false)).unwrap_err();
    assert!(format!("{error}").contains("another identity provider"), "{error}");
    assert_eq!(other.asked(), 0, "a code from another provider was traded");
}
