// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The sign-in end to end, on loopback: a fake token endpoint, and an `open` that plays the
//! owner's browser. Nothing here leaves this machine.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use proptest::prelude::*;

use super::*;
use crate::fake::{FakeHttp, json_answer};

/// How long the tests wait for their own "browser": long enough for a slow machine, short
/// enough that a broken test ends.
const PATIENCE: Duration = Duration::from_secs(30);

const TOKENS: &str = r#"{"token_type":"Bearer","scope":"mail.read mail.send","expires_in":3599,"ext_expires_in":3599,"access_token":"acc-ess.tok_en","refresh_token":"re-fresh.tok_en"}"#;

/// Who the tests' identity tokens are checked against: Microsoft, for [`oauth`]'s client.
const MS: Expected<'static> = Expected { provider: OAuthProvider::Microsoft, client_id: "client-1", issuer: "" };

fn oauth() -> OAuth {
    OAuth { provider: OAuthProvider::Microsoft, client_id: "client-1".into(), tenant: String::new(), ..Default::default() }
}

fn response(status: &str, body: &str) -> Vec<u8> {
    json_answer(status, body)
}

fn ok(body: &str) -> Vec<u8> {
    json_answer("200 OK", body)
}

/// The names and values of a query or a form.
fn fields(query: &str) -> HashMap<String, String> {
    http::pairs(query).into_iter().collect()
}

/// Endpoints on a fake server: its `/token` is spoken to; its `/authorize` is only ever shown to the "browser".
fn endpoints_of(server: &FakeHttp) -> Endpoints {
    Endpoints {
        authorize: server.url("/authorize"),
        token: server.url("/token"),
        scope: "mail.read mail.send offline_access".into(),
        consent: String::new(),
        fewer: String::new(),
        lesser: String::new(),
    }
}

/// The same, for Graph's tokens.
fn graph_endpoints_of(server: &FakeHttp) -> Endpoints {
    Endpoints { scope: "graph.send graph.calendars offline_access".into(), ..endpoints_of(server) }
}

const GRAPH_SCOPES: &str = "https://graph.microsoft.com/Mail.Send https://graph.microsoft.com/Calendars.ReadWrite https://graph.microsoft.com/Contacts.Read https://graph.microsoft.com/MailboxSettings.Read";
/// What Graph was asked for before the mailbox's settings were: what an older sign-in agreed to.
const GRAPH_SCOPES_BEFORE: &str =
    "https://graph.microsoft.com/Mail.Send https://graph.microsoft.com/Calendars.ReadWrite https://graph.microsoft.com/Contacts.Read";

#[test]
fn a_sign_in_that_lacks_the_newest_permission_keeps_everything_it_had() {
    let granted = r#"{"token_type":"Bearer","expires_in":3600,"access_token":"graph-access","refresh_token":"re-fresh-2"}"#;
    let unasked = r#"{"error":"invalid_grant","error_description":"AADSTS65001: The user or administrator has not consented to use the application with ID 'client-1' named 'MailCraft'.","error_codes":[65001],"suberror":"consent_required"}"#;
    let over = r#"{"error":"invalid_grant","error_description":"AADSTS70000: The user could not be authenticated as the grant is expired. The user must sign in again."}"#;
    let all = |server: &FakeHttp| Endpoints { scope: format!("{GRAPH_SCOPES} offline_access"), ..endpoints_of(server) };
    let plain = |server: &FakeHttp| Endpoints { scope: format!("{GRAPH_SCOPES_BEFORE} offline_access"), ..endpoints_of(server) };
    let ask = |server: &FakeHttp| refresh_graph_at(&all(server), &plain(server), &endpoints_of(server), &oauth(), "re-fresh");
    // What the provider's own endpoints ask for: tokens for what was always asked for, and the
    // settings of the mailbox as one thing more for the owner to agree to on the page.
    let wanted = Endpoints::for_resource(&oauth(), Resource::Graph);
    assert!(
        wanted.scope.starts_with(&format!("{GRAPH_SCOPES_BEFORE} offline_access")) && GRAPH_SCOPES.starts_with(GRAPH_SCOPES_BEFORE),
        "{wanted:?}"
    );
    assert_eq!(format!("{GRAPH_SCOPES_BEFORE} {}", wanted.lesser), GRAPH_SCOPES);
    assert_eq!(wanted.fewer, format!("{} {TASKS_SCOPE} {SETTINGS_WRITE}", wanted.lesser));
    assert_eq!(wanted.consent, format!("{} {SHARED_ALL}", wanted.fewer));

    // The owner agreed to all of it: one question.
    let server = FakeHttp::answering(ok(granted));
    let got = ask(&server).unwrap();
    assert_eq!(
        (got.tokens.access.as_str(), got.tokens.refresh.as_str(), got.extras_missing, server.asked()),
        ("graph-access", "re-fresh-2", false, 1)
    );
    assert!(form_of(&server, 0)["scope"].contains("MailboxSettings.Read"));

    // The owner agreed before the mailbox's settings were asked for: asked for what was agreed
    // to, the tokens come, and all that is missing is the extra. Nothing that worked stops.
    let server = FakeHttp::start(move |n, _| if n == 0 { response("400 Bad Request", unasked) } else { ok(granted) });
    let got = ask(&server).unwrap();
    assert_eq!((got.tokens.access.as_str(), got.extras_missing, server.asked()), ("graph-access", true, 2));
    let (first, second) = (form_of(&server, 0), form_of(&server, 1));
    assert!(first["scope"].contains("MailboxSettings.Read") && !second["scope"].contains("MailboxSettings.Read"), "{second:?}");
    assert!(second["scope"].contains("Calendars.ReadWrite") && second["refresh_token"] == "re-fresh");
    // The same when the no comes in the words for a sign-in that is over, as it may for a
    // personal account.
    let server = FakeHttp::start(move |n, _| if n == 0 { response("400 Bad Request", over) } else { ok(granted) });
    assert_eq!(ask(&server).map(|got| got.extras_missing), Ok(true));

    // Nobody agreed to Graph at all: the owner is to be asked, whichever words the no comes in.
    // (Said plainly, it is believed; said as "the sign-in is over", mail is asked whether it is.)
    let server = FakeHttp::answering(response("400 Bad Request", unasked));
    let refused = ask(&server).unwrap_err();
    assert!(refused.is_consent_needed() && !refused.is_refused_sign_in(), "{refused:?}");
    assert_eq!(server.asked(), 2);
    let server = FakeHttp::start(move |n, _| if n < 2 { response("400 Bad Request", over) } else { ok(granted) });
    let refused = ask(&server).unwrap_err();
    assert!(refused.is_consent_needed() && !refused.is_refused_sign_in(), "{refused:?}");
    assert_eq!(server.asked(), 3);
    assert!(form_of(&server, 2)["scope"].starts_with("mail.read"), "the third question is for mail");
    assert!(!format!("{refused} {refused:?}").contains("re-fresh"));

    // The sign-in really is over: for mail too. That is what is said, once.
    let server = FakeHttp::answering(response("400 Bad Request", over));
    let refused = ask(&server).unwrap_err();
    assert!(refused.is_refused_sign_in() && !refused.is_consent_needed(), "{refused:?}");
    assert_eq!(server.asked(), 3);
    // The provider can't say just now: nothing is concluded, and nothing more is asked.
    let busy = r#"{"error":"temporarily_unavailable","error_description":"Try again."}"#;
    let server = FakeHttp::answering(response("503 Service Unavailable", busy));
    let refused = ask(&server).unwrap_err();
    assert!(!refused.is_refused_sign_in() && !refused.is_consent_needed(), "{refused:?}");
    assert_eq!(server.asked(), 1);
    let server = FakeHttp::start(move |n, _| if n == 0 { response("400 Bad Request", unasked) } else { response("503 Service Unavailable", busy) });
    let refused = ask(&server).unwrap_err();
    assert!(!refused.is_refused_sign_in() && !refused.is_consent_needed(), "{refused:?}");
}

/// The form the server was sent in request `n`.
fn form_of(server: &FakeHttp, n: usize) -> HashMap<String, String> {
    fields(server.request(n).split_once("\r\n\r\n").unwrap().1)
}

/// What the "browser" was sent to and what it was shown.
#[derive(Default)]
struct Visit {
    url: String,
    pages: Vec<String>,
}

type Browser = Arc<Mutex<Visit>>;

/// Send one request to the port the sign-in waits on, by the name a browser would use, and read
/// the answer. `request` is the method and what is asked for, or, when it has lines, everything.
fn visit(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("localhost", port)).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    let whole = if request.contains('\n') {
        request.to_string()
    } else {
        format!("{request} HTTP/1.1\r\nHost: localhost:{port}\r\nAccept: text/html\r\n\r\n")
    };
    // The other side may hang up on a request it has seen enough of.
    let _ = stream.write_all(whole.as_bytes());
    let mut page = Vec::new();
    let _ = stream.read_to_end(&mut page);
    String::from_utf8_lossy(&page).into_owned()
}

/// The port in `http://localhost:{port}`.
fn port_of(redirect_uri: &str) -> u16 {
    redirect_uri.strip_prefix("http://localhost:").unwrap().parse().unwrap()
}

/// An `open` that plays the owner's browser. As a browser is a program of its own, it works on
/// a thread of its own: it takes the address of the sign-in page apart and makes each of
/// `requests` (`GET /?code=…&state={state}`, with the real state filled in) of the address the
/// page would send it back to.
fn browser_asking(requests: &[&str]) -> (impl Fn(&str) + use<>, Browser) {
    let seen = Browser::default();
    let (shared, requests) = (seen.clone(), requests.iter().map(|r| r.to_string()).collect::<Vec<_>>());
    let open = move |url: &str| {
        shared.lock().unwrap().url = url.to_string();
        let asked = fields(url.split_once('?').unwrap().1);
        let (port, state) = (port_of(&asked["redirect_uri"]), asked["state"].clone());
        let (shared, requests) = (shared.clone(), requests.clone());
        std::thread::spawn(move || {
            for request in requests {
                let page = visit(port, &request.replace("{state}", &state));
                shared.lock().unwrap().pages.push(page);
            }
        });
    };
    (open, seen)
}

/// What the page the browser was sent to was asked.
fn asked_of(browser: &Browser) -> HashMap<String, String> {
    let url = browser.lock().unwrap().url.clone();
    fields(url.split_once('?').unwrap().1)
}

/// Every address a browser was sent to, in order.
type Visits = Arc<Mutex<Vec<String>>>;

/// An `open` that plays a browser which may be sent somewhere more than once: the `n`th time
/// (from 0) it makes the `n`th of `requests`, with the state of the page it was sent to.
fn browser_answering(requests: &[&str]) -> (impl Fn(&str) + use<>, Visits) {
    let visits = Visits::default();
    let (shared, requests) = (visits.clone(), requests.iter().map(|r| r.to_string()).collect::<Vec<_>>());
    let open = move |url: &str| {
        let n = {
            let mut visits = shared.lock().unwrap();
            visits.push(url.to_string());
            visits.len() - 1
        };
        let asked = fields(url.split_once('?').unwrap().1);
        let (port, state) = (port_of(&asked["redirect_uri"]), asked["state"].clone());
        let request = requests.get(n).cloned().unwrap_or_else(|| "GET /nothing-more".into());
        std::thread::spawn(move || visit(port, &request.replace("{state}", &state)));
    };
    (open, visits)
}

/// What the `n`th page a browser was sent to was asked.
fn visit_asked(visits: &Visits, n: usize) -> HashMap<String, String> {
    let url = visits.lock().unwrap()[n].clone();
    fields(url.split_once('?').unwrap().1)
}

/// How many pages a browser was sent to.
fn visited(visits: &Visits) -> usize {
    visits.lock().unwrap().len()
}

/// The first `n` pages the browser was shown, once it has them.
fn pages(browser: &Browser, n: usize) -> Vec<String> {
    let started = Instant::now();
    loop {
        let pages = browser.lock().unwrap().pages.clone();
        if pages.len() >= n {
            return pages;
        }
        assert!(started.elapsed() < PATIENCE, "the browser was shown {} of {n} pages", pages.len());
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn sign_in_to(endpoints: &Endpoints, hint: &str, open: &dyn Fn(&str)) -> Result<Tokens, NetError> {
    sign_in_within(endpoints, &oauth(), hint, open, &AtomicBool::new(false), Some(PATIENCE))
}

fn auth(result: Result<Tokens, NetError>) -> String {
    match result {
        Err(NetError::Proto(ProtoError::Auth(why))) => why.to_string(),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn protocol(result: Result<Tokens, NetError>) -> String {
    match result {
        Err(NetError::Proto(ProtoError::Protocol(why))) => why.to_string(),
        other => panic!("expected an answer that makes no sense, got {other:?}"),
    }
}

#[test]
fn the_challenge_is_the_hash_of_the_verifier() {
    // The example of RFC 7636, appendix B.
    assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    // A verifier is 43 characters that need no escaping, and never the same twice.
    let (one, other) = (random(32).unwrap(), random(32).unwrap());
    assert_eq!(one.len(), 43);
    assert!(one.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'), "{one}");
    assert_ne!(one, other);
}

/// Browsers refuse some ports (Chromium's ERR_UNSAFE_PORT): the sign-in never comes back to one.
#[test]
fn the_port_is_never_one_a_browser_refuses() {
    for port in [1720, 1719, 1723, 2049, 5060, 6000, 6667, 10080] {
        assert!(!browser_opens(port), "{port}");
    }
    for port in [1024, 2485, 8080, 49152, 65535] {
        assert!(browser_opens(port), "{port}");
    }
    for _ in 0..64 {
        assert!(browser_opens(Redirect::listen().unwrap().port));
    }
}

#[test]
fn the_port_is_open_on_loopback_only() {
    let redirect = Redirect::listen().unwrap();
    assert!(!redirect.listeners.is_empty() && redirect.port != 0);
    for listener in &redirect.listeners {
        let address = listener.local_addr().unwrap();
        assert!(address.ip().is_loopback(), "{address}");
        assert_eq!(address.port(), redirect.port);
    }
}

#[test]
fn signing_in_brings_back_the_tokens() {
    let server = FakeHttp::answering(ok(TOKENS));
    let (open, browser) = browser_asking(&["GET /favicon.ico", "GET /?code=the%2Fcode-123&state={state}&session_state=abc"]);
    let before = mailcraft_time::now();
    let tokens = sign_in_to(&endpoints_of(&server), " ada+mail@example.org ", &open).unwrap();
    assert_eq!((tokens.access.as_str(), tokens.refresh.as_str()), ("acc-ess.tok_en", "re-fresh.tok_en"));
    assert!((before + 3599..=mailcraft_time::now() + 3599).contains(&tokens.expires_at));
    assert!(tokens.fresh(before) && !tokens.fresh(before + 3600));

    // The page the owner was sent to, and what it was asked.
    let url = browser.lock().unwrap().url.clone();
    let (address, query) = url.split_once('?').unwrap();
    assert_eq!(address, endpoints_of(&server).authorize);
    let asked = asked_of(&browser);
    let was = |name: &str| asked.get(name).map_or("(missing)", String::as_str);
    assert_eq!(was("client_id"), "client-1");
    assert_eq!((was("response_type"), was("response_mode"), was("prompt")), ("code", "query", "select_account"));
    assert_eq!(was("scope"), "mail.read mail.send offline_access");
    assert_eq!(was("login_hint"), "ada+mail@example.org");
    assert_eq!(was("code_challenge_method"), "S256");
    assert_eq!(asked.len(), 10, "{asked:?}");
    let (redirect_uri, state) = (was("redirect_uri"), was("state"));
    // Exactly as registered: a path or a trailing slash would not match.
    assert_eq!(redirect_uri, format!("http://localhost:{}", port_of(redirect_uri)));
    assert!(state.len() >= 32, "{state}");
    // Written so that nothing in a value can be taken for the address's own punctuation.
    for escaped in ["login_hint=ada%2Bmail%40example.org", "scope=mail.read%20mail.send%20offline_access", "redirect_uri=http%3A%2F%2Flocalhost%3A"] {
        assert!(query.contains(escaped), "{escaped}: {query}");
    }
    assert!(query.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~%=&".contains(&b)), "{query}");

    // What the code was traded in with.
    assert_eq!(server.asked(), 1);
    let request = server.request(0);
    assert!(request.starts_with("POST /token HTTP/1.1\r\n"), "{request}");
    for header in
        [format!("Host: 127.0.0.1:{}\r\n", server.port), "Content-Type: application/x-www-form-urlencoded\r\n".into(), "Connection: close\r\n".into()]
    {
        assert!(request.contains(&header), "{header:?}: {request}");
    }
    let form = form_of(&server, 0);
    let sent = |name: &str| form.get(name).map_or("(missing)", String::as_str);
    assert_eq!((sent("grant_type"), sent("client_id"), sent("code")), ("authorization_code", "client-1", "the/code-123"));
    assert_eq!((sent("redirect_uri"), sent("scope")), (redirect_uri, "mail.read mail.send offline_access"));
    assert_eq!(form.len(), 6, "{form:?}");
    // The verifier is the one whose hash the page was shown, and only its hash went through the browser.
    let verifier = sent("code_verifier");
    assert!((43..=128).contains(&verifier.len()), "{verifier}");
    assert_eq!(challenge(verifier), was("code_challenge"));
    assert!(!url.contains(verifier));

    // What the browser was shown: nothing for the favicon, and a page that stands on its own.
    let pages = pages(&browser, 2);
    assert!(pages[0].starts_with("HTTP/1.1 404 Not Found\r\n"), "{}", pages[0]);
    let done = &pages[1];
    assert!(done.starts_with("HTTP/1.1 200 OK\r\n") && done.contains("Content-Type: text/html; charset=utf-8\r\n"), "{done}");
    assert!(done.contains("You can close this tab and return to MailCraft."), "{done}");
    let (head, body) = done.split_once("\r\n\r\n").unwrap();
    assert!(head.contains(&format!("Content-Length: {}\r\n", body.len())), "{head}");
    let lower = body.to_lowercase();
    for outside in ["<script", "src=", "href=", "url(", "@import", "http:", "https:", "<img", "<link", "<iframe", "<form"] {
        assert!(!lower.contains(outside), "{outside}: {body}");
    }
    // Nothing of the request is repeated in it.
    assert!(!done.contains("the/code-123") && !done.contains("the%2Fcode") && !done.contains(state));
}

#[test]
fn strangers_at_the_port_are_turned_away_and_the_wait_goes_on() {
    let server = FakeHttp::answering(ok(TOKENS));
    let oversized = format!("GET /?state={{state}}&code=x&junk={}", "x".repeat(3 * MAX_REQUEST));
    let (open, browser) = browser_asking(&[
        // Without the state, or with a guess at it: neither a code nor a refusal is believed.
        "GET /?code=stolen&state=guess",
        "GET /?code=stolen",
        "GET /?error=access_denied&state=guess",
        "GET /",
        // Other addresses, other ways of asking.
        "GET /callback?code=stolen&state={state}",
        "POST /?code=stolen&state={state}",
        "junk",
        &oversized,
        "GET /?code=the-code&state={state}",
    ]);
    // A connection that says nothing, as browsers open to have one ready, holds nothing up.
    let silent = Arc::new(Mutex::new(None));
    let kept = silent.clone();
    let open = move |url: &str| {
        let port = port_of(&fields(url.split_once('?').unwrap().1)["redirect_uri"]);
        *kept.lock().unwrap() = Some(TcpStream::connect(("localhost", port)).unwrap());
        open(url);
    };
    let tokens = sign_in_to(&endpoints_of(&server), "", &open).unwrap();
    assert_eq!(tokens.access, "acc-ess.tok_en");
    assert!(silent.lock().unwrap().is_some());
    // Only the real code was traded in.
    assert_eq!(server.asked(), 1);
    assert_eq!(form_of(&server, 0)["code"], "the-code");
    // No hint, none sent.
    assert!(!asked_of(&browser).contains_key("login_hint"));

    let pages = pages(&browser, 9);
    let status = |n: usize| pages[n].lines().next().unwrap_or("").to_string();
    for (n, page) in pages.iter().enumerate().take(4) {
        assert_eq!(status(n), "HTTP/1.1 400 Bad Request", "{n}");
        assert!(page.contains("Not the sign-in MailCraft is waiting for"), "{n}");
    }
    assert_eq!(status(4), "HTTP/1.1 404 Not Found");
    assert_eq!(status(5), "HTTP/1.1 405 Method Not Allowed");
    assert_eq!(status(6), "HTTP/1.1 405 Method Not Allowed");
    // The one that was hung up on may not have got its answer.
    assert!(pages[7].is_empty() || status(7) == "HTTP/1.1 431 Request Header Fields Too Large", "{}", status(7));
    assert_eq!(status(8), "HTTP/1.1 200 OK");
}

#[test]
fn a_refusal_on_the_page_ends_the_sign_in() {
    let server = FakeHttp::answering(ok(TOKENS));
    // In the provider's words, of which the first line is for people.
    let (open, browser) = browser_asking(&[
        "GET /?error=access_denied&error_description=AADSTS65004%3A+User+declined+to+consent+to+access+the+app.%0D%0ATrace+ID%3A+1234%0D%0ATimestamp%3A+2026-10-11&state={state}",
    ]);
    assert_eq!(auth(sign_in_to(&endpoints_of(&server), "", &open)), "AADSTS65004: User declined to consent to access the app.");
    let page = &pages(&browser, 1)[0];
    assert!(page.starts_with("HTTP/1.1 200 OK\r\n") && page.contains("The sign-in didn't go through"), "{page}");
    assert!(!page.contains("AADSTS65004") && !page.contains("declined"));

    // In one word.
    let (open, _) = browser_asking(&["GET /?error=access_denied&state={state}"]);
    let error = sign_in_to(&endpoints_of(&server), "", &open).unwrap_err();
    assert_eq!(error.to_string(), "sign-in failed: access was refused on the sign-in page");
    let (open, _) = browser_asking(&["GET /?state={state}&error=interaction_required%0D%0A&code=ignored"]);
    assert_eq!(auth(sign_in_to(&endpoints_of(&server), "", &open)), "the sign-in server said \"interaction_required\"");
    // "Not now" is not "no".
    let (open, _) = browser_asking(&["GET /?error=temporarily_unavailable&state={state}"]);
    let busy = sign_in_to(&endpoints_of(&server), "", &open);
    assert_eq!(busy, Err(NetError::Proto(ProtoError::Rejected("the sign-in server said \"temporarily_unavailable\"".into()))));
    // The right state, and nothing to go on.
    let (open, browser) = browser_asking(&["GET /?state={state}&session_state=abc"]);
    assert_eq!(protocol(sign_in_to(&endpoints_of(&server), "", &open)), "the sign-in page came back without a code");
    assert!(pages(&browser, 1)[0].contains("The sign-in didn't go through"));
    // Nothing was ever traded in.
    assert_eq!(server.asked(), 0);
}

#[test]
fn an_owner_can_return_after_five_minutes_without_losing_the_callback_listener() {
    let elapsed = || Duration::from_secs(6 * 60);
    let redirect = Redirect::listen().unwrap();
    let port = redirect.port;
    let browser = std::thread::spawn(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        stream.write_all(b"GET /?code=late-code&state=owner-state HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut page = String::new();
        stream.read_to_string(&mut page).unwrap();
        page
    });
    let answer = redirect.wait_for_elapsed("owner-state", &AtomicBool::new(false), None, elapsed, judge).unwrap();
    assert_eq!(answer, "late-code");
    assert!(browser.join().unwrap().contains("You can close this tab"));
    drop(redirect);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());

    // The same elapsed time really did exceed the old client deadline. Explicit
    // finite test bounds still exercise the error path without a six-minute sleep.
    let finite = Redirect::listen().unwrap();
    let outcome = finite.wait_for_elapsed("owner-state", &AtomicBool::new(false), Some(Duration::from_secs(5 * 60)), elapsed, judge);
    assert!(matches!(outcome, Err(Refused { error: NetError::SignInTimedOut, .. })));
}

#[test]
fn a_production_sign_in_wait_ends_on_explicit_cancel_without_exchanging_a_token() {
    let server = FakeHttp::answering(ok(TOKENS));
    let cancel = AtomicBool::new(false);
    let port = Mutex::new(0);
    let open = |url: &str| {
        let parameters = fields(url.split_once('?').unwrap().1);
        *port.lock().unwrap() = port_of(&parameters["redirect_uri"]);
        cancel.store(true, Ordering::Relaxed);
    };
    assert_eq!(sign_in_at(&endpoints_of(&server), &oauth(), "", &open, &cancel), Err(NetError::SignInCancelled));
    assert!(TcpStream::connect(("127.0.0.1", *port.lock().unwrap())).is_err());
    assert_eq!(server.asked(), 0);
}

#[test]
fn the_token_endpoint_saying_no() {
    let refusal = r#"{"error":"invalid_grant","error_description":"AADSTS70000: The provided value for the 'code' parameter is not valid.\r\nTrace ID: 1234\r\nCorrelation ID: 5678\r\nTimestamp: 2026-10-11 10:00:00Z","error_codes":[70000],"error_uri":"https://login.example.org/error?code=70000"}"#;
    let server = FakeHttp::answering(response("400 Bad Request", refusal));
    let (open, browser) = browser_asking(&["GET /?code=the-code&state={state}"]);
    let error = sign_in_to(&endpoints_of(&server), "", &open).unwrap_err();
    assert_eq!(error.to_string(), "sign-in failed: AADSTS70000: The provided value for the 'code' parameter is not valid.");
    // The browser had its page before the code was traded in.
    assert!(pages(&browser, 1)[0].contains("You can close this tab"));
    // The same from a server that calls it a success.
    let server = FakeHttp::answering(ok(r#"{"error":"invalid_client"}"#));
    assert_eq!(auth(refresh_at(&endpoints_of(&server), &oauth(), "re-fresh")), "the sign-in server said \"invalid_client\"");
    let server =
        FakeHttp::answering(response("503 Service Unavailable", r#"{"error":"temporarily_unavailable","error_description":"  \r\n Busy.\n"}"#));
    assert_eq!(refresh_at(&endpoints_of(&server), &oauth(), "re-fresh"), Err(NetError::Proto(ProtoError::Rejected("Busy.".into()))));
}

#[test]
fn refreshing_brings_new_tokens() {
    let server = FakeHttp::start(|n, _| match n {
        0 => ok(r#"{"token_type":"bearer","expires_in":"7200","access_token":"new-access","refresh_token":"new-refresh"}"#),
        // No new refresh token: the one that was sent stays good.
        1 => ok(r#"{"token_type":"Bearer","expires_in":3600,"access_token":"newer-access"}"#),
        _ => response(
            "400 Bad Request",
            r#"{"error":"invalid_grant","error_description":"AADSTS70008: The refresh token has expired due to inactivity."}"#,
        ),
    });
    let before = mailcraft_time::now();
    let tokens = refresh_at(&endpoints_of(&server), &oauth(), "old-refresh").unwrap();
    assert_eq!((tokens.access.as_str(), tokens.refresh.as_str()), ("new-access", "new-refresh"));
    assert!((before + 7200..=mailcraft_time::now() + 7200).contains(&tokens.expires_at));
    let request = server.request(0);
    assert!(request.starts_with("POST /token HTTP/1.1\r\n"), "{request}");
    let form = form_of(&server, 0);
    assert_eq!(form.len(), 4, "{form:?}");
    assert_eq!(
        (form["grant_type"].as_str(), form["client_id"].as_str(), form["refresh_token"].as_str()),
        ("refresh_token", "client-1", "old-refresh")
    );
    assert_eq!(form["scope"], "mail.read mail.send offline_access");

    let tokens = refresh_at(&endpoints_of(&server), &oauth(), &tokens.refresh).unwrap();
    assert_eq!((tokens.access.as_str(), tokens.refresh.as_str()), ("newer-access", "new-refresh"));
    assert_eq!(form_of(&server, 1)["refresh_token"], "new-refresh");

    // One the provider no longer takes: the owner has to sign in again.
    assert_eq!(auth(refresh_at(&endpoints_of(&server), &oauth(), &tokens.refresh)), "AADSTS70008: The refresh token has expired due to inactivity.");
    // Without one there is nothing to ask.
    assert_eq!(auth(refresh_at(&endpoints_of(&server), &oauth(), "")), "there is no earlier sign-in to renew");
    assert_eq!(auth(refresh(&oauth(), "")), "there is no earlier sign-in to renew");
    assert_eq!(auth(refresh_at(&endpoints_of(&server), &oauth(), "two\r\nlines")), "there is no earlier sign-in to renew");
    assert_eq!(server.asked(), 3);
}

const FAVORITES_SCOPES: &str = "https://graph.microsoft.com/MailboxConfigItem.Read https://graph.microsoft.com/Mail.ReadBasic";

#[test]
fn the_favorites_permissions_are_asked_for_by_themselves_and_never_with_a_sign_in() {
    // Reading Outlook's Favorites takes two permissions more, of which the reference says one
    // takes an administrator in an organisation. An ordinary sign-in must not hang on that:
    // neither its page nor its tokens ask for them, for mail or for the calendar and contacts.
    for resource in [Resource::Mail, Resource::Graph, Resource::GraphMail] {
        let endpoints = Endpoints::for_resource(&oauth(), resource);
        let asked = format!("{} {} {}", endpoints.scope, endpoints.consent, endpoints.lesser);
        assert!(!asked.contains("MailboxConfigItem") && !asked.contains("Mail.ReadBasic"), "{asked}");
    }
    // The owner asks for them on a page of their own: what Graph was asked for before, and
    // these two, in the one request (page and tokens alike), with nothing to fall back to.
    let granted = r#"{"token_type":"Bearer","expires_in":3600,"access_token":"graph-access","refresh_token":"newer-refresh"}"#;
    let server = FakeHttp::answering(ok(granted));
    let wanted = format!("{GRAPH_SCOPES} {FAVORITES_SCOPES} offline_access openid profile email");
    let endpoints = Endpoints { scope: wanted.clone(), ..endpoints_of(&server) };
    let ask =
        |open: &dyn Fn(&str)| sign_in_for_favorites_within(&endpoints, &oauth(), "ada@example.org", open, &AtomicBool::new(false), Some(PATIENCE));
    let (open, visits) = browser_answering(&["GET /?code=the-code&state={state}"]);
    let tokens = ask(&open).unwrap();
    assert_eq!((tokens.access.as_str(), tokens.refresh.as_str()), ("graph-access", "newer-refresh"));
    assert_eq!((visit_asked(&visits, 0)["scope"].as_str(), form_of(&server, 0)["scope"].as_str()), (wanted.as_str(), wanted.as_str()));
    assert_eq!(visit_asked(&visits, 0)["login_hint"], "ada@example.org");
    assert!(!server.request(0).contains("outlook.office.com"));

    // The organisation keeps the permission to its administrators: said as what it is, once,
    // and the owner is not sent to a second page.
    for refusal in [
        "error=access_denied&error_description=AADSTS90094%3A+The+grant+requires+admin+permission.",
        "error=access_denied&error_subcode=cancel&error_description=AADSTS90095%3A+Approval+is+required.%0D%0ATrace+ID%3A+12",
        "error=invalid_client&error_description=AADSTS900941%3A+An+administrator+has+to+agree.",
    ] {
        let (open, visits) = browser_answering(&[&format!("GET /?{refusal}&state={{state}}"), "GET /?code=x&state={state}"]);
        assert_eq!(ask(&open), Err(FavoritesRefusal::Approval), "{refusal}");
        assert_eq!(visited(&visits), 1, "{refusal}");
    }
    // The organisation has shut the door for another reason, which no approval of these
    // permissions would open: its rules for signing in, an application it switched off or
    // keeps from this person, a service it doesn't have. That is another thing to be told.
    for refusal in [
        "error=access_denied&error_description=AADSTS53003%3A+Access+has+been+blocked+by+Conditional+Access+policies.",
        "error=unauthorized_client&error_description=AADSTS7000112%3A+Application+is+disabled.",
        "error=access_denied&error_description=AADSTS50105%3A+The+signed+in+user+is+not+assigned+to+a+role+for+the+application.",
        "error=access_denied&error_description=AADSTS650052%3A+The+app+needs+access+to+a+service+that+your+organization+has+not+enabled.",
        // (Shut, and an administrator would have to agree as well: shut is what it is.)
        "error=access_denied&error_description=AADSTS90094%3A+Admin+consent.+AADSTS53003%3A+Blocked.",
    ] {
        let (open, visits) = browser_answering(&[&format!("GET /?{refusal}&state={{state}}"), "GET /?code=x&state={state}"]);
        assert_eq!((ask(&open), visited(&visits)), (Err(FavoritesRefusal::Organisation), 1), "{refusal}");
    }
    // This kind of account has no such permission.
    for refusal in [
        "error=invalid_scope&error_description=AADSTS70011%3A+No+such+scope.",
        "error=invalid_request&error_description=AADSTS500207%3A+The+account+type+can%27t+be+used+for+the+resource.",
    ] {
        let (open, visits) = browser_answering(&[&format!("GET /?{refusal}&state={{state}}"), "GET /?code=x&state={state}"]);
        assert_eq!((ask(&open), visited(&visits)), (Err(FavoritesRefusal::Account), 1), "{refusal}");
    }
    // The owner said no, or the page came to nothing: that, and nothing about anybody else.
    let (open, _) = browser_answering(&["GET /?error=access_denied&error_description=AADSTS65004%3A+User+declined+to+consent.&state={state}"]);
    assert!(matches!(ask(&open), Err(FavoritesRefusal::Other(NetError::Proto(ProtoError::Auth(_))))));
    let cancelled = sign_in_for_favorites(&oauth(), "", &|_| {}, &AtomicBool::new(true));
    assert_eq!(cancelled, Err(FavoritesRefusal::Other(NetError::SignInCancelled)));
    // Only the first of all those ever got a code to trade in.
    assert_eq!(server.asked(), 1);
}

#[test]
fn no_secret_shows_when_consent_is_needed() {
    // A careless server again: it repeats the form it was sent in its refusal.
    let echo = |_: usize, request: &str| {
        let body = request.split_once("\r\n\r\n").unwrap().1;
        let description = format!("AADSTS65001: Not consented. {} was sent: {body}", "no good ".repeat(16));
        response("400 Bad Request", &format!(r#"{{"error":"invalid_grant","error_description":"{description}","error_codes":[65001]}}"#))
    };
    let server = FakeHttp::start(echo);
    let refresh_token = "re-fresh.0123456789-abcdefghijklmnopqrstuvwxyz";
    let error = refresh_for_at(&graph_endpoints_of(&server), &oauth(), refresh_token, Resource::Graph).unwrap_err();
    let shown = format!("{error} {error:?}");
    assert!(error.is_consent_needed() && shown.contains("AADSTS65001") && shown.contains("***"), "{shown}");
    assert!((0..refresh_token.len() - 8).all(|at| !shown.contains(&refresh_token[at..at + 8])), "{shown}");
}

#[test]
fn no_secret_shows_in_an_error() {
    // A careless server: it repeats the form it was sent, far enough into a long answer that
    // the cut for the error message falls inside it.
    let echo = |_: usize, request: &str| {
        let body = request.split_once("\r\n\r\n").unwrap().1;
        let description = format!("{} was sent: {body}", "no good ".repeat(18));
        response("400 Bad Request", &format!(r#"{{"error":"invalid_grant with {body}","error_description":"{description}"}}"#))
    };
    let server = FakeHttp::start(echo);
    let (open, _) = browser_asking(&["GET /?code=the-secret-code-0123456789-abcdefghijklmnopqrstuvwxyz&state={state}"]);
    let error = sign_in_to(&endpoints_of(&server), "", &open).unwrap_err();
    let shown = format!("{error} {error:?}");
    assert!(matches!(error, NetError::Proto(ProtoError::Auth(_))), "{shown}");
    let form = form_of(&server, 0);
    let (code, verifier) = (form["code"].as_str(), form["code_verifier"].as_str());
    assert!(server.request(0).contains(code) && verifier.len() == 43);
    assert!(shown.contains("***"), "{shown}");
    for secret in [code, verifier] {
        // Not whole, and not a recognisable piece of it.
        assert!((0..secret.len() - 8).all(|at| !shown.contains(&secret[at..at + 8])), "{secret}: {shown}");
    }

    let refresh_token = "re-fresh.0123456789-abcdefghijklmnopqrstuvwxyz";
    let error = refresh_at(&endpoints_of(&server), &oauth(), refresh_token).unwrap_err();
    let shown = format!("{error} {error:?}");
    assert!(matches!(error, NetError::Proto(ProtoError::Auth(_))), "{shown}");
    assert!(shown.contains("***"), "{shown}");
    assert!((0..refresh_token.len() - 8).all(|at| !shown.contains(&refresh_token[at..at + 8])), "{shown}");

    // The tokens that did arrive don't show in what is printed of them.
    let server = FakeHttp::answering(ok(TOKENS));
    let tokens = refresh_at(&endpoints_of(&server), &oauth(), refresh_token).unwrap();
    let shown = format!("{tokens:?}");
    assert!(!shown.contains("acc-ess") && !shown.contains("re-fresh"), "{shown}");
}

/// An identity token with these claims: a header, the claims and a signature, each in base64.
fn id_token(claims: &str) -> String {
    format!("{}.{}.c2lnbmF0dXJl", URL_SAFE_NO_PAD.encode(r#"{"typ":"JWT","alg":"RS256"}"#), URL_SAFE_NO_PAD.encode(claims))
}

/// The name and the address read from an identity token.
fn who(id_token: &str) -> (String, String) {
    let tokens = identity(id_token);
    // Nothing else is touched.
    assert_eq!(Tokens { name: String::new(), email: String::new(), tenant: String::new(), ..tokens.clone() }, Tokens::default());
    (tokens.name, tokens.email)
}

fn named(name: &str, email: &str) -> (String, String) {
    (name.to_string(), email.to_string())
}

#[test]
fn who_signed_in_is_read_from_the_identity_token() {
    let ada = id_token(
        r#"{"aud":"client-1","iss":"https://login.microsoftonline.com/9188040d-6c67-4c5b-b112-36a304b66dad/v2.0","tid":"9188040d-6c67-4c5b-b112-36a304b66dad","iat":1000,"exp":4102444800,"name":"Ada Lovelace","email":"ada@example.org","preferred_username":"a.lovelace@example.org","sub":"123"}"#,
    );
    assert_eq!(who(&ada), named("Ada Lovelace", "ada@example.org"));
    // Without `email`, the name the owner signs in with, when that is an address.
    assert_eq!(
        who(&id_token(r#"{"name":"Ada Lovelace","preferred_username":" a.lovelace@example.org "}"#)),
        named("Ada Lovelace", "a.lovelace@example.org")
    );
    assert_eq!(who(&id_token(r#"{"name":"Ada Lovelace","email":"","preferred_username":"+44 20 7946 0000"}"#)), named("Ada Lovelace", ""));
    assert_eq!(who(&id_token(r#"{"email":"not an address","preferred_username":"ada@example.org"}"#)), named("", "ada@example.org"));
    assert_eq!(who(&id_token(r#"{"sub":"123"}"#)), named("", ""));
    // Padded, as base64 elsewhere is.
    let padded = format!("e30=.{}=.", mailcraft_charset::base64::URL_SAFE.encode(r#"{"name":"Ada"}"#).trim_end_matches('='));
    assert_eq!(who(&padded), named("Ada", ""));

    // With the tokens of a sign-in, and of a refresh only when it brings one.
    let answer = format!(r#"{{"token_type":"Bearer","expires_in":3600,"access_token":"acc-ess","refresh_token":"re-fresh","id_token":"{ada}"}}"#);
    let server = FakeHttp::start(move |n, _| if n < 2 { ok(&answer) } else { ok(TOKENS) });
    let (open, _) = browser_asking(&["GET /?code=the-code&state={state}"]);
    let tokens = sign_in_to(&endpoints_of(&server), "ada@example.org", &open).unwrap();
    assert_eq!((tokens.name.as_str(), tokens.email.as_str(), tokens.access.as_str()), ("Ada Lovelace", "ada@example.org", "acc-ess"));
    let tokens = refresh_at(&endpoints_of(&server), &oauth(), "re-fresh").unwrap();
    assert_eq!((tokens.name.as_str(), tokens.email.as_str()), ("Ada Lovelace", "ada@example.org"));
    let tokens = refresh_at(&endpoints_of(&server), &oauth(), "re-fresh").unwrap();
    assert_eq!((tokens.name.as_str(), tokens.email.as_str(), tokens.access.as_str()), ("", "", "acc-ess.tok_en"));
}

#[test]
fn a_refusal_that_repeats_two_overlapping_secrets_keeps_no_part_of_either() {
    // #2426: blanked one after the other, "abc" would leave the "d" of "bcd" behind.
    let answer = Answer { status: 400, body: br#"{"error":"invalid_grant","error_description":"code abcdx was used"}"#.to_vec() };
    let Err(refused) = tokens_from(&answer, "", MS, 1_000, &["abc", "bcd"]) else { panic!("a refusal") };
    let said = refused.error.to_string();
    assert!(said.contains("code ***x was used"), "{said}");
}

// (The fork: smaller input for CI time.)
proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn arbitrary_requests_never_panic_or_pass(request in proptest::collection::vec(any::<u8>(), 0..400)) {
        prop_assert!(judge(&request, "the-state").1.is_none());
        let mut prefixed = b"GET /?state=the-state&".to_vec();
        prefixed.extend_from_slice(&request);
        let _ = judge(&prefixed, "the-state");
    }

    #[test]
    fn arbitrary_token_answers_never_panic(status in 0u16..700, body in proptest::collection::vec(any::<u8>(), 0..300)) {
        let _ = tokens_from(&Answer { status, body }, "kept", MS, 1_000, &["kept"]);
    }

    #[test]
    fn arbitrary_identity_tokens_give_a_clean_name_or_none(token in "[A-Za-z0-9_=.-]{0,200}", text in any::<String>()) {
        let claims = serde_json::json!({ "name": text, "email": text, "preferred_username": format!("{text}@example.org") }).to_string();
        for token in [token, text.clone(), id_token(&text), id_token(&claims)] {
            let (name, email) = who(&token);
            prop_assert!(name.chars().count() <= MAX_IDENTITY && !name.chars().any(unprintable), "{:?}", name);
            prop_assert!(email.len() <= MAX_IDENTITY && !email.chars().any(|c| unprintable(c) || c.is_whitespace()), "{:?}", email);
            prop_assert!(email.is_empty() || email.contains('@'));
        }
    }
}

#[test]
fn the_link_for_an_administrator_names_the_application_and_the_permissions_and_nothing_else() {
    let settings = OAuth { client_id: "0f6c8d2a-1b3e-4c5d-9e7f-a1b2c3d4e5f6".into(), ..oauth() };
    let parts = |link: &str| -> (String, HashMap<String, String>) {
        let (address, query) = link.split_once('?').unwrap();
        (address.to_string(), fields(query))
    };
    // Everything the program asks an owner for, so that one approval covers what is asked
    // later: the mail servers, Microsoft Graph with the Favorites' two, and who signs in.
    let link = admin_consent_url(&settings, "").unwrap();
    let (address, asked) = parts(&link);
    assert_eq!(address, "https://login.microsoftonline.com/organizations/v2.0/adminconsent");
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert_eq!(asked["client_id"], "0f6c8d2a-1b3e-4c5d-9e7f-a1b2c3d4e5f6");
    assert_eq!(asked["scope"], ADMIN_SCOPES);
    assert_eq!(asked["redirect_uri"], "http://localhost");
    // Nothing of outlook.office365.com is asked for: the mail servers are outlook.office.com.
    assert!(!ADMIN_SCOPES.contains("office365"));
    // The organisation's own directory when it is known, by its id or by a domain of its own.
    for tenant in ["3a1c5e7b-9d2f-4a6c-8e0b-1d3f5a7c9e2b", "lumen.example", " Lumen.Example "] {
        let (address, _) = parts(&admin_consent_url(&settings, tenant).unwrap());
        assert_eq!(address, format!("https://login.microsoftonline.com/{}/v2.0/adminconsent", tenant.trim()));
    }
    // No administrator is to be found in "any directory" or among personal accounts: the
    // administrator's own sign-in says which organisation it is then.
    for tenant in ["common", "consumers", "organizations", mailcraft_model::Directory::PERSONAL_TENANT, ""] {
        let (address, _) = parts(&admin_consent_url(&settings, tenant).unwrap());
        assert_eq!(address, "https://login.microsoftonline.com/organizations/v2.0/adminconsent", "{tenant}");
    }
    // What can't be part of an address isn't put into one.
    for tenant in ["lumen.example/evil", "a b", "x?y=z", "../common", "lumen.example#frag"] {
        assert!(matches!(admin_consent_url(&settings, tenant), Err(NetError::Config(_))), "{tenant}");
    }
    assert!(matches!(admin_consent_url(&OAuth { client_id: String::new(), ..oauth() }, ""), Err(NetError::Config(_))));
    // Nothing of a sign-in is in it: no state, no hint of who asked, no token.
    for never in ["state", "login_hint", "code", "token", "@"] {
        assert!(!link.contains(never), "{never}: {link}");
    }
}

// ---- an administrator's approval ----

/// What an administrator is asked to approve: everything the program asks an owner for, and what
/// later shared-mailbox slices will ask for (searching the directory for one among them).
const ADMIN_SCOPES: &str = "https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send https://graph.microsoft.com/Mail.Send https://graph.microsoft.com/Calendars.ReadWrite https://graph.microsoft.com/Contacts.Read https://graph.microsoft.com/MailboxSettings.Read https://graph.microsoft.com/Mail.ReadWrite https://graph.microsoft.com/MailboxConfigItem.Read https://graph.microsoft.com/Mail.ReadBasic https://graph.microsoft.com/Mail.ReadWrite.Shared https://graph.microsoft.com/Mail.Send.Shared https://graph.microsoft.com/Calendars.ReadWrite.Shared https://graph.microsoft.com/Tasks.ReadWrite https://graph.microsoft.com/MailboxSettings.ReadWrite https://graph.microsoft.com/Contacts.ReadWrite https://graph.microsoft.com/Contacts.ReadWrite.Shared https://graph.microsoft.com/User.ReadBasic.All https://graph.microsoft.com/Group.Read.All https://graph.microsoft.com/Group.ReadWrite.All https://graph.microsoft.com/User.Read https://graph.microsoft.com/User.RevokeSessions.All offline_access openid profile email";
/// The same, service by service.
const ADMIN_SCOPES_MAIL: &str =
    "https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send offline_access openid profile email";
const ADMIN_SCOPES_GRAPH: &str = "https://graph.microsoft.com/Mail.Send https://graph.microsoft.com/Calendars.ReadWrite https://graph.microsoft.com/Contacts.Read https://graph.microsoft.com/MailboxSettings.Read https://graph.microsoft.com/Mail.ReadWrite https://graph.microsoft.com/MailboxConfigItem.Read https://graph.microsoft.com/Mail.ReadBasic https://graph.microsoft.com/Mail.ReadWrite.Shared https://graph.microsoft.com/Mail.Send.Shared https://graph.microsoft.com/Calendars.ReadWrite.Shared https://graph.microsoft.com/Tasks.ReadWrite https://graph.microsoft.com/MailboxSettings.ReadWrite https://graph.microsoft.com/Contacts.ReadWrite https://graph.microsoft.com/Contacts.ReadWrite.Shared https://graph.microsoft.com/User.ReadBasic.All https://graph.microsoft.com/Group.Read.All https://graph.microsoft.com/Group.ReadWrite.All https://graph.microsoft.com/User.Read https://graph.microsoft.com/User.RevokeSessions.All offline_access openid profile email";
/// A directory's id and an application's, both invented.
const DIRECTORY: &str = "3a1c5e7b-9d2f-4a6c-8e0b-1d3f5a7c9e2b";
const APPLICATION: &str = "0f6c8d2a-1b3e-4c5d-9e7f-a1b2c3d4e5f6";

fn approval(tenant: &str, open: &dyn Fn(&str)) -> Result<(), AdminRefusal> {
    let settings = OAuth { client_id: APPLICATION.into(), ..oauth() };
    admin_consent_within(&settings, tenant, open, &AtomicBool::new(false), Some(PATIENCE))
}

#[test]
fn one_approval_covers_everything_the_program_asks_an_owner_for() {
    let approved: Vec<String> = admin_scope().split(' ').map(str::to_string).collect();
    assert_eq!(approved.join(" "), ADMIN_SCOPES);
    // What the page of a sign-in asks for, to mail and to Graph, and what the tokens are for: a
    // page that asked for one permission more would send the owner to find an administrator again.
    for resource in [Resource::Mail, Resource::Graph, Resource::GraphMail] {
        let endpoints = Endpoints::for_resource(&oauth(), resource);
        for asked in format!("{} {} {}", endpoints.scope, endpoints.consent, endpoints.lesser).split_whitespace() {
            assert!(approved.iter().any(|scope| scope == asked), "{resource:?}: {asked}");
        }
    }
    // And what the Favorites take through Graph, which an owner is asked for later, and what a
    // shared mailbox takes, read and sent from (#70).
    for asked in
        format!("{GRAPH_SCOPES} {FAVORITES_SCOPES} {} {}", shared_scope(), shared_send_scope()).split(' ').chain(shared_calendar_scope().split(' '))
    {
        assert!(approved.iter().any(|scope| scope == asked), "{asked}");
    }
    // And what signing out everywhere takes, which only an administrator can allow.
    assert!(end_sessions_endpoints(&oauth()).scope.split(' ').all(|asked| approved.iter().any(|scope| scope == asked)));
    // No permission twice.
    let mut seen: Vec<&str> = approved.iter().map(String::as_str).collect();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), approved.len());

    // Service by service, for a provider that won't have them on one page: each with who signs in.
    assert_eq!(apart(ADMIN_SCOPES), [ADMIN_SCOPES_MAIL, ADMIN_SCOPES_GRAPH]);
    assert_eq!(apart("offline_access openid"), Vec::<String>::new());
    assert_eq!(apart(""), Vec::<String>::new());
    assert_eq!(apart("a/x  b/y a/z who"), ["a/x a/z who", "b/y who"]);
}

#[test]
fn an_administrators_yes_comes_back_to_the_loopback_port() {
    let (open, visits) = browser_answering(&[&format!(
        "GET /?admin_consent=True&tenant={DIRECTORY}&scope=https%3A%2F%2Fgraph.microsoft.com%2FMail.Send&state={{state}}"
    )]);
    assert_eq!(approval("lumen.example", &open), Ok(()));
    // The page the administrator was sent to: Microsoft's, for the organisation's own directory,
    // asked for the application, the permissions, the way back and the state, and nothing else.
    let url = visits.lock().unwrap()[0].clone();
    let (address, query) = url.split_once('?').unwrap();
    assert_eq!(address, "https://login.microsoftonline.com/lumen.example/v2.0/adminconsent");
    let asked = visit_asked(&visits, 0);
    assert_eq!(asked.len(), 4, "{asked:?}");
    assert_eq!((asked["client_id"].as_str(), asked["scope"].as_str()), (APPLICATION, ADMIN_SCOPES));
    // As registered, on a port of this machine: no path, no trailing slash.
    assert_eq!(asked["redirect_uri"], format!("http://localhost:{}", port_of(&asked["redirect_uri"])));
    assert!(asked["state"].len() >= 32, "{}", asked["state"]);
    assert!(query.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~%=&".contains(&b)), "{query}");
    assert_eq!(visited(&visits), 1);
    // No directory that is known: the administrator's own sign-in says which organisation it is.
    let (open, visits) = browser_answering(&["GET /?admin_consent=true&state={state}"]);
    assert_eq!(approval("", &open), Ok(()));
    assert!(visits.lock().unwrap()[0].starts_with("https://login.microsoftonline.com/organizations/v2.0/adminconsent?"));

    // What the browser is shown: a page that stands on its own and repeats nothing it was sent.
    let (open, browser) = browser_asking(&[&format!("GET /?admin_consent=True&tenant={DIRECTORY}&state={{state}}")]);
    assert_eq!(approval("", &open), Ok(()));
    let page = &pages(&browser, 1)[0];
    assert!(page.starts_with("HTTP/1.1 200 OK\r\n") && page.contains("MailCraft is approved for your organisation"), "{page}");
    assert!(!page.contains(DIRECTORY) && !page.contains(&asked_of(&browser)["state"]));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// The page an administrator is sent to from here: what [`admin_consent_url`] names, the
    /// way back to this machine, and a state nobody could guess.
    #[test]
    fn the_page_an_administrator_is_sent_to_holds_nothing_of_the_owner(tenant in "([a-z0-9]{1,12}\\.example|)") {
        let settings = OAuth { client_id: APPLICATION.into(), ..oauth() };
        let (opened, cancel) = (Mutex::new(String::new()), AtomicBool::new(false));
        // (Nobody comes back: the wait is called off as soon as the page is "open".)
        let open = |url: &str| {
            *opened.lock().unwrap() = url.to_string();
            cancel.store(true, Ordering::Relaxed);
        };
        prop_assert_eq!(admin_consent_within(&settings, &tenant, &open, &cancel, Some(PATIENCE)), Err(AdminRefusal::Cancelled));
        let url = opened.lock().unwrap().clone();
        let (address, query) = url.split_once('?').unwrap();
        let link = admin_consent_url(&settings, &tenant).unwrap();
        prop_assert_eq!(address, link.split_once('?').unwrap().0);
        let (asked, passed_on) = (fields(query), fields(link.split_once('?').unwrap().1));
        prop_assert_eq!(asked.len(), 4);
        prop_assert_eq!((&asked["client_id"], &asked["scope"]), (&passed_on["client_id"], &passed_on["scope"]));
        prop_assert_eq!(&asked["redirect_uri"], &format!("http://localhost:{}", port_of(&asked["redirect_uri"])));
        prop_assert!(asked["state"].len() >= 32 && asked["state"].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    }
}

// ---- shared mailboxes (#70) ----

const SHARED_SCOPE: &str = "https://graph.microsoft.com/Mail.ReadWrite.Shared";

#[test]
fn a_shared_mailboxs_permission_is_on_a_sign_ins_page_and_never_what_its_tokens_are_for() {
    for resource in [Resource::Mail, Resource::Graph, Resource::GraphMail] {
        let endpoints = Endpoints::for_resource(&oauth(), resource);
        assert!(endpoints.consent.split(' ').any(|s| s == SHARED_SCOPE), "{resource:?}: {}", endpoints.consent);
        let rest = format!("{} {} {}", endpoints.scope, endpoints.fewer, endpoints.lesser);
        assert!(!rest.contains("Shared"), "{resource:?}: {rest}");
    }
    assert!(shared_scope().split(' ').any(|scope| scope == SHARED_SCOPE));
    assert!(shared_scope().contains("https://graph.microsoft.com/Mail.ReadWrite ") && shared_scope().contains("offline_access"));
    // Reading one doesn't ask for sending from one: that is asked for at the first send.
    assert!(!shared_scope().contains(SHARED_SEND_SCOPE));
    let send = shared_send_scope();
    assert!(send.split(' ').any(|scope| scope == SHARED_SEND_SCOPE) && send.split(' ').any(|scope| scope == SHARED_SCOPE), "{send}");
    assert!(send.contains("https://graph.microsoft.com/Mail.ReadWrite ") && send.contains("offline_access"));
}

const SHARED_SEND_SCOPE: &str = "https://graph.microsoft.com/Mail.Send.Shared";

#[test]
fn sending_from_a_shared_mailbox_asks_for_its_permission_and_nothing_less() {
    let granted = r#"{"token_type":"Bearer","expires_in":3600,"access_token":"send-access","refresh_token":"re-fresh-3"}"#;
    let unasked = r#"{"error":"invalid_grant","error_description":"AADSTS65001: The user or administrator has not consented to use the application with ID 'client-1' named 'MailCraft'.","error_codes":[65001],"suberror":"consent_required"}"#;
    let server = FakeHttp::answering(ok(granted));
    let got = refresh_graph_shared_send_at(&endpoints_of(&server), &oauth(), "re-fresh").unwrap();
    assert_eq!((got.tokens.access.as_str(), got.tokens.refresh.as_str(), server.asked()), ("send-access", "re-fresh-3", 1));
    assert_eq!(form_of(&server, 0)["scope"], shared_send_scope());
    // Not agreed to yet: the window asks the owner; nothing is had without it.
    let server = FakeHttp::answering(response("400 Bad Request", unasked));
    assert!(refresh_graph_shared_send_at(&endpoints_of(&server), &oauth(), "re-fresh").unwrap_err().is_consent_needed());
    assert_eq!(server.asked(), 1);
}

const TASKS_SCOPE: &str = "https://graph.microsoft.com/Tasks.ReadWrite";
/// What reading and sending from shared mailboxes and reading the calendars shared with the owner
/// take: on a sign-in's page since 2026-11-17, never asked for by themselves.
const SHARED_ALL: &str = "https://graph.microsoft.com/Mail.ReadWrite.Shared https://graph.microsoft.com/Mail.Send.Shared https://graph.microsoft.com/Calendars.ReadWrite.Shared";

const SETTINGS_WRITE: &str = "https://graph.microsoft.com/MailboxSettings.ReadWrite";

#[test]
fn listen_never_keeps_a_blocked_port_and_gives_up_after_the_cap() {
    // Every port blocked: refused after exactly MAX_PORT_TRIES binds, never an endless loop.
    let tries = std::cell::Cell::new(0);
    let all = |_: u16| {
        tries.set(tries.get() + 1);
        true
    };
    assert!(Redirect::listen_avoiding(all).is_err());
    assert_eq!(tries.get(), MAX_PORT_TRIES);

    // The first two ports drawn are blocked: the third is kept, on loopback only.
    let seen = std::cell::RefCell::new(Vec::new());
    let first_two = |port: u16| {
        seen.borrow_mut().push(port);
        seen.borrow().len() <= 2
    };
    let redirect = Redirect::listen_avoiding(first_two).unwrap();
    let seen = seen.borrow();
    // (An IPv6 clash on a later port may cost one more draw.)
    assert!(seen.len() >= 3);
    assert_eq!(Some(&redirect.port), seen.last());
    assert!(redirect.listeners.iter().all(|l| l.local_addr().is_ok_and(|a| a.ip().is_loopback())));
}

#[test]
fn a_shared_run_whose_answer_names_a_lesser_scope_is_a_consent_needed() {
    // RFC 6749 §5.1: a stated scope is believed; a missing one means what was asked for.
    let body = |scope: &str| format!(r#"{{"token_type":"Bearer","expires_in":3600,"access_token":"a","refresh_token":"r","scope":"{scope}"}}"#);
    let lesser = body("https://graph.microsoft.com/Mail.ReadWrite.Shared offline_access");
    let server = FakeHttp::answering(ok(&lesser));
    assert!(refresh_graph_shared_send_at(&endpoints_of(&server), &oauth(), "re").unwrap_err().is_consent_needed());
    let server = FakeHttp::answering(ok(&body("offline_access Mail.Send.Shared")));
    assert!(refresh_graph_shared_at(&endpoints_of(&server), &oauth(), "re").unwrap_err().is_consent_needed());
    let full = body("https://graph.microsoft.com/Mail.ReadWrite.Shared https://graph.microsoft.com/Mail.Send.Shared");
    let server = FakeHttp::answering(ok(&full));
    assert!(refresh_graph_shared_send_at(&endpoints_of(&server), &oauth(), "re").is_ok());
}

/// Signing out of Microsoft everywhere (G1): the page asks for that one permission and no refresh
/// token, an ordinary sign-in never does, and another account's tokens are never handed over.
#[test]
fn ending_every_sign_in_asks_for_that_alone_and_for_the_same_account() {
    for resource in [Resource::Mail, Resource::Graph] {
        let e = Endpoints::for_resource(&oauth(), resource);
        assert!(!format!("{} {} {}", e.scope, e.consent, e.lesser).contains("RevokeSessions"));
    }
    let wanted = "https://graph.microsoft.com/User.RevokeSessions.All openid profile email";
    assert_eq!(end_sessions_endpoints(&oauth()).scope, wanted);

    let tid = "72f988bf-86f1-41af-91ab-2d7cd011db47";
    let id = |email: &str| {
        let claims = format!(
            r#"{{"aud":"client-1","iss":"https://login.microsoftonline.com/{tid}/v2.0","tid":"{tid}","iat":1000,"exp":4102444800,"email":"{email}","sub":"1"}}"#
        );
        format!(r#"{{"token_type":"Bearer","expires_in":3600,"access_token":"one-use","id_token":"{}"}}"#, id_token(&claims))
    };
    for (signed_in, ours) in [("Ada@Example.org", true), ("bob@example.org", false)] {
        let server = FakeHttp::answering(ok(&id(signed_in)));
        let endpoints = Endpoints { scope: wanted.into(), ..endpoints_of(&server) };
        let (open, visits) = browser_answering(&["GET /?code=the-code&state={state}"]);
        let got = sign_in_to_end_sessions_at(&endpoints, &oauth(), &["ada@example.org", ""], &open, &AtomicBool::new(false), Some(PATIENCE));
        assert_eq!(got.is_ok(), ours, "{signed_in}: {got:?}");
        assert_eq!(visit_asked(&visits, 0)["login_hint"], "ada@example.org");
        assert_eq!(visit_asked(&visits, 0)["scope"], wanted);
    }
}
