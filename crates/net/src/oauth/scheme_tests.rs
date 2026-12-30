// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Signing in through a custom scheme (what a phone does) end to end: a fake token endpoint, and
//! a hand-back that plays the system bringing the program the address its page came back to.
//! The same through loopback is in `tests.rs`; here the address is hostile. Nothing leaves this
//! machine.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use proptest::prelude::*;

use super::*;
use crate::fake::{FakeHttp, json_answer};

const SCHEME: &str = "org.example.mail";
const PATH: &str = "/oauth2redirect";
const TOKENS: &str = r#"{"token_type":"Bearer","expires_in":3599,"access_token":"acc-ess.tok_en","refresh_token":"re-fresh.tok_en"}"#;

fn oauth() -> OAuth {
    OAuth { provider: OAuthProvider::Microsoft, client_id: "client-1".into(), tenant: String::new(), ..Default::default() }
}

fn fields(query: &str) -> HashMap<String, String> {
    http::pairs(query).into_iter().collect()
}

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

fn token_server() -> FakeHttp {
    FakeHttp::answering(json_answer("200 OK", TOKENS))
}

/// What the page was sent to, as the "browser" saw it.
type Seen = Arc<Mutex<String>>;

fn asked_of(seen: &Seen) -> HashMap<String, String> {
    let url = seen.lock().unwrap().clone();
    fields(url.split_once('?').map_or("", |(_, query)| query))
}

/// A hand-back that gives `template` with `{state}` filled in with the state of the page it was
/// opened for.
fn handback_of(seen: &Seen, template: &str) -> impl Fn(&AtomicBool, Duration) -> Result<String, NetError> + use<> {
    let (seen, template) = (seen.clone(), template.to_string());
    move |_, _| {
        let state = asked_of(&seen).get("state").cloned().unwrap_or_default();
        Ok(template.replace("{state}", &state))
    }
}

/// An `open` that notes the address of the page.
fn noting(seen: &Seen) -> impl Fn(&str) + use<> {
    let seen = seen.clone();
    move |url: &str| *seen.lock().unwrap() = url.to_string()
}

/// A sign-in that comes back to `template`, through the registered scheme. Gives what the
/// sign-in said and the address of the page it opened.
fn sign_in_back(server: &FakeHttp, template: &str) -> (Result<Tokens, Ending>, Seen) {
    let seen = Seen::default();
    let handback = handback_of(&seen, template);
    let via = RedirectStrategy::CustomScheme(CustomScheme::new(SCHEME, PATH, &handback).unwrap());
    let result = sign_in_ending_via(&endpoints_of(server), &oauth(), "ada@example.org", &noting(&seen), &AtomicBool::new(false), &via);
    (result, seen)
}

/// The error of a sign-in that ended in none of the ways that have a name of their own.
fn other(end: Ending) -> NetError {
    match end {
        Ending::Other(error) => error,
        end => panic!("{end:?}"),
    }
}

fn refused(result: Result<Tokens, Ending>, server: &FakeHttp, what: &str) {
    assert!(result.is_err(), "{what}: {result:?}");
    assert_eq!(server.asked(), 0, "{what}: nothing is traded for an address that isn't right");
}

#[test]
fn a_sign_in_through_a_custom_scheme_brings_tokens() {
    let server = token_server();
    let (result, seen) = sign_in_back(&server, &format!("{SCHEME}:{PATH}?code=the-code&state={{state}}"));
    let tokens = result.unwrap();
    assert_eq!((tokens.access.as_str(), tokens.refresh.as_str()), ("acc-ess.tok_en", "re-fresh.tok_en"));
    // The page was told where to come back to, with PKCE and a state, and nothing of loopback.
    let page = asked_of(&seen);
    let uri = format!("{SCHEME}:{PATH}");
    assert_eq!(page["redirect_uri"], uri);
    assert_eq!((page["code_challenge_method"].as_str(), page["response_type"].as_str()), ("S256", "code"));
    assert!(!seen.lock().unwrap().contains("localhost") && page["state"].len() >= 24);
    // The code went to the token endpoint with the verifier whose hash the page was shown, and
    // with the same address.
    assert_eq!(server.asked(), 1);
    let form = fields(server.request(0).split_once("\r\n\r\n").unwrap().1);
    assert_eq!(form["code"], "the-code");
    assert_eq!(form["redirect_uri"], uri);
    assert_eq!(challenge(&form["code_verifier"]), page["code_challenge"]);
    assert_eq!(form["grant_type"], "authorization_code");
}

#[test]
fn an_address_that_is_not_the_registered_one_is_refused_and_nothing_is_traded() {
    let hostile = [
        // The state.
        format!("{SCHEME}:{PATH}?code=c&state=not-the-state"),
        format!("{SCHEME}:{PATH}?code=c"),
        format!("{SCHEME}:{PATH}?code=c&state="),
        format!("{SCHEME}:{PATH}?code=c&state={{state}}x"),
        format!("{SCHEME}:{PATH}?code=c&state=x{{state}}"),
        format!("{SCHEME}:{PATH}?code=c&STATE={{state}}"),
        // The scheme.
        format!("http:{PATH}?code=c&state={{state}}"),
        format!("https://localhost:1234{PATH}?code=c&state={{state}}"),
        format!("org.example.mail2:{PATH}?code=c&state={{state}}"),
        format!("org.example:{PATH}?code=c&state={{state}}"),
        format!("xorg.example.mail:{PATH}?code=c&state={{state}}"),
        format!("javascript:{PATH}?code=c&state={{state}}"),
        "?code=c&state={state}".to_string(),
        format!(":{PATH}?code=c&state={{state}}"),
        "nonsense".to_string(),
        String::new(),
        // The path.
        format!("{SCHEME}:/other?code=c&state={{state}}"),
        format!("{SCHEME}:{PATH}x?code=c&state={{state}}"),
        format!("{SCHEME}:{PATH}/?code=c&state={{state}}"),
        format!("{SCHEME}:{PATH}/more?code=c&state={{state}}"),
        format!("{SCHEME}:/{PATH}?code=c&state={{state}}"),
        format!("{SCHEME}://{}?code=c&state={{state}}", &PATH[1..]),
        format!("{SCHEME}:///{}?code=c&state={{state}}", &PATH[1..]),
        format!("{SCHEME}://host{PATH}?code=c&state={{state}}"),
        format!("{SCHEME}:{}?code=c&state={{state}}", PATH.to_uppercase()),
        format!("{SCHEME}:?code=c&state={{state}}"),
        format!("{SCHEME}:code=c&state={{state}}"),
        format!("{SCHEME}:{PATH}&code=c&state={{state}}"),
        format!("{SCHEME}:{PATH};x?code=c&state={{state}}"),
        // Extra names, and names said twice.
        format!("{SCHEME}:{PATH}?code=c&state={{state}}&evil=1"),
        format!("{SCHEME}:{PATH}?code=c&state={{state}}&redirect_uri=x"),
        format!("{SCHEME}:{PATH}?code=c&state={{state}}&admin_consent=True"),
        format!("{SCHEME}:{PATH}?code=c&code=d&state={{state}}"),
        format!("{SCHEME}:{PATH}?code=c&state={{state}}&state={{state}}"),
        format!("{SCHEME}:{PATH}?code=c&state={{state}}&%63ode=d"),
        format!("{SCHEME}:{PATH}?code=c&state={{state}}&=x"),
        // A fragment, white space, control characters, other letters.
        format!("{SCHEME}:{PATH}?code=c&state={{state}}#more"),
        format!("{SCHEME}:{PATH}#code=c&state={{state}}"),
        format!("{SCHEME}:{PATH}?code=c&state={{state}} "),
        format!(" {SCHEME}:{PATH}?code=c&state={{state}}"),
        format!("{SCHEME}:{PATH}?code=c&state={{state}}\r\nHost: evil"),
        format!("{SCHEME}:{PATH}?code=c\u{0}&state={{state}}"),
        format!("{SCHEME}:{PATH}?code=\u{e9}&state={{state}}"),
        format!("{SCHEME}\u{200b}:{PATH}?code=c&state={{state}}"),
        // No code, or one that can't be sent on.
        format!("{SCHEME}:{PATH}?state={{state}}"),
        format!("{SCHEME}:{PATH}?code=&state={{state}}"),
        format!("{SCHEME}:{PATH}?code=%00&state={{state}}"),
        format!("{SCHEME}:{PATH}?code=a%0Ab&state={{state}}"),
        format!("{SCHEME}:{PATH}?code=%C3%A9&state={{state}}"),
    ];
    for address in &hostile {
        let server = token_server();
        let (result, _) = sign_in_back(&server, address);
        refused(result, &server, address);
    }
}

#[test]
fn an_error_says_nothing_of_the_address_the_code_or_the_state() {
    let server = token_server();
    let secret = "SECRET-code-12345";
    let (result, seen) = sign_in_back(&server, &format!("{SCHEME}:{PATH}?code={secret}&state=wrong&extra={secret}"));
    let error = other(result.unwrap_err());
    let text = format!("{error:?} {error}");
    let state = asked_of(&seen)["state"].clone();
    assert!(!text.contains(secret) && !text.contains("wrong") && !text.contains(&state) && !text.contains(SCHEME), "{text}");
    let (result, _) = sign_in_back(&server, &format!("{SCHEME}:{PATH}?code={secret}&state={{state}}&extra={secret}"));
    let error = other(result.unwrap_err());
    let text = format!("{error:?} {error}");
    assert!(!text.contains(secret), "{text}");
}

#[test]
fn a_custom_scheme_is_not_for_google() {
    let server = token_server();
    let handback = |_: &AtomicBool, _: Duration| -> Result<String, NetError> { Err(NetError::SignInTimedOut) };
    let via = RedirectStrategy::CustomScheme(CustomScheme::new(SCHEME, PATH, &handback).unwrap());
    let google = OAuth { provider: OAuthProvider::Google, ..oauth() };
    let opened = Arc::new(Mutex::new(false));
    let shared = opened.clone();
    let result = sign_in_ending_via(&endpoints_of(&server), &google, "", &move |_| *shared.lock().unwrap() = true, &AtomicBool::new(false), &via);
    assert!(matches!(result, Err(Ending::Other(NetError::Config(_)))), "{result:?}");
    assert!(!*opened.lock().unwrap());
}

#[test]
fn a_field_that_is_not_listed_ends_the_sign_in_and_so_does_the_issuer() {
    let server = token_server();
    for extra in ["cloud_instance_name=x", "iss=https%3A%2F%2Flogin.example.org", "foo=bar"] {
        let (result, _) = sign_in_back(&server, &format!("{SCHEME}:{PATH}?code=c&state={{state}}&{extra}"));
        assert!(result.is_err(), "{extra}");
    }
    assert_eq!(server.asked(), 0);
}

/// Hand-backs that give each answer in turn, with the state of the page just opened (or, for
/// `{old}`, the state of the first page).
fn in_turn(seen: &Seen, answers: &[&str]) -> (impl Fn(&AtomicBool, Duration) -> Result<String, NetError> + use<>, Arc<Mutex<Vec<String>>>) {
    let (seen, answers) = (seen.clone(), answers.iter().map(|a| a.to_string()).collect::<Vec<_>>());
    let states: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = states.clone();
    let handback = move |_: &AtomicBool, _: Duration| {
        let state = asked_of(&seen).get("state").cloned().unwrap_or_default();
        let mut states = log.lock().unwrap();
        states.push(state.clone());
        let n = states.len();
        let old = states.first().cloned().unwrap_or_default();
        let answer = answers.get(n - 1).cloned().unwrap_or_default();
        Ok(answer.replace("{state}", &state).replace("{old}", &old))
    };
    (handback, states)
}

#[test]
fn the_retries_each_have_a_state_of_their_own_and_an_old_address_is_refused() {
    let scope_no = "error=invalid_scope&error_description=AADSTS70011%3A+The+scope+is+not+valid.";
    // Consent, then lesser, then bare: each page is sent for a new state.
    let server = token_server();
    let seen = Seen::default();
    let first = format!("{SCHEME}:{PATH}?{scope_no}&state={{state}}");
    let last = format!("{SCHEME}:{PATH}?code=c&state={{state}}");
    let (handback, states) = in_turn(&seen, &[&first, &first, &last]);
    let via = RedirectStrategy::CustomScheme(CustomScheme::new(SCHEME, PATH, &handback).unwrap());
    let endpoints = Endpoints { consent: "graph.send graph.calendars".into(), lesser: "graph.send".into(), ..endpoints_of(&server) };
    let result = sign_in_ending_via(&endpoints, &oauth(), "ada@example.org", &noting(&seen), &AtomicBool::new(false), &via);
    assert!(result.is_ok(), "{result:?}");
    let states = states.lock().unwrap().clone();
    assert_eq!(states.len(), 3);
    assert!(states[0] != states[1] && states[1] != states[2] && states[0] != states[2]);
    // The address of the first attempt, brought again on the second, is another sign-in's.
    let server = token_server();
    let seen = Seen::default();
    let replay = format!("{SCHEME}:{PATH}?code=c&state={{old}}");
    let (handback, _) = in_turn(&seen, &[&first, &replay]);
    let via = RedirectStrategy::CustomScheme(CustomScheme::new(SCHEME, PATH, &handback).unwrap());
    let endpoints = Endpoints { consent: "graph.send".into(), ..endpoints_of(&server) };
    let result = sign_in_ending_via(&endpoints, &oauth(), "ada@example.org", &noting(&seen), &AtomicBool::new(false), &via);
    assert!(result.is_err(), "{result:?}");
    assert_eq!(server.asked(), 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Whatever the system hands over, the sign-in ends in tokens or an error, never a panic,
    /// and tokens only for an address that says the state.
    #[test]
    fn any_address_ends_without_a_panic(address in "\\PC{0,300}", with_state in any::<bool>()) {
        let server = token_server();
        let template = if with_state { format!("{SCHEME}:{PATH}?code=c&state={{state}}") } else { address };
        let (result, _) = sign_in_back(&server, &template);
        if result.is_ok() {
            prop_assert!(with_state);
        }
    }
}
