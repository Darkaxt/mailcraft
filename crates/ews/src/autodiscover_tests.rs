// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Autodiscover state machine against the strict stand-in: each step, the redirects and the
//! owner's say, Exchange Online, and answers that are hostile.

use proptest::prelude::*;

use super::*;
use crate::standin::block_on;
use crate::standin_autodiscover::{AutodiscoverStandIn, BASIC, Route, redirect_addr, redirect_url, settings};

const INTERNAL: &str = "https://exch01.corp.example.org/EWS/Exchange.asmx";
const EXTERNAL: &str = "https://mail.example.org/EWS/Exchange.asmx";

fn good() -> Route {
    Route::Document(settings(INTERNAL, EXTERNAL, "exch01.corp.example.org"))
}

fn search(email: &str) -> Autodiscover {
    Autodiscover::new(email, Secret::new(BASIC)).unwrap()
}

/// A whole search: no SRV record, and the owner's answers given in order (then no).
struct Run {
    outcome: Outcome,
    asked: Vec<(String, ConsentReason)>,
    srv: Vec<String>,
    /// The hosts in the domain the owner was asked to send the sign-in to (AU3-V1), when they
    /// are answered yes by themselves ([`run_with`]).
    sign_in: Vec<String>,
}

/// A whole search, where a host in the domain that asks for the sign-in is agreed to without
/// counting among `yes` (most tests are about something else: [`strict`] for the question).
fn run_with(standin: &AutodiscoverStandIn, search: Autodiscover, srv: Option<Vec<&str>>, yes: &[bool]) -> Run {
    run_as(standin, search, srv, yes, true)
}

fn run_as(standin: &AutodiscoverStandIn, mut search: Autodiscover, srv: Option<Vec<&str>>, yes: &[bool], sign_in_yes: bool) -> Run {
    let (mut asked, mut looked, mut sign_in, mut at) = (Vec::new(), Vec::new(), Vec::new(), 0usize);
    let srv = srv.map(|hosts| hosts.into_iter().map(|host| (host.to_owned(), 443)).collect::<Vec<_>>());
    let outcome = block_on(search.run(
        standin,
        |name| {
            looked.push(name.to_owned());
            srv.clone()
        },
        |consent| {
            if sign_in_yes && consent.reason() == ConsentReason::SignIn {
                sign_in.push(consent.host().to_owned());
                return true;
            }
            asked.push((consent.host().to_owned(), consent.reason()));
            at += 1;
            yes.get(at - 1).copied().unwrap_or(false)
        },
    ))
    .unwrap();
    Run { outcome, asked, srv: looked, sign_in }
}

fn go(standin: &AutodiscoverStandIn, srv: Option<Vec<&str>>, yes: &[bool]) -> Run {
    run_with(standin, search("ada@example.org"), srv, yes)
}

fn found(run: &Run) -> &Discovered {
    let Outcome::Found(found) = &run.outcome else { panic!("not found: {:?}", run.outcome) };
    found
}

/// Every sign-in went to the owner's domain or to a host in `also`.
fn only_to(standin: &AutodiscoverStandIn, also: &[&str]) {
    for seen in &standin.state().seen {
        if seen.credentials {
            assert!(seen.authorized, "{}", seen.host);
            assert!(is_within(&seen.host, "example.org") || also.contains(&seen.host.as_str()), "the sign-in went to {}", seen.host);
        }
    }
}

// ---- the three places, in order ----

#[test]
fn the_domain_itself_is_asked_first() {
    let standin = AutodiscoverStandIn::new().route("example.org", good());
    let run = go(&standin, None, &[]);
    let found = found(&run);
    assert_eq!(found.urls(), [EXTERNAL, INTERNAL]);
    assert_eq!((found.external_url(), found.internal_url(), found.server()), (Some(EXTERNAL), Some(INTERNAL), Some("exch01.corp.example.org")));
    assert_eq!(standin.hosts_asked(), ["example.org"]);
    let state = standin.state();
    assert_eq!((state.seen[0].url.as_str(), state.seen[0].email.as_str()), ("https://example.org/autodiscover/autodiscover.xml", "ada@example.org"));
    assert!(run.asked.is_empty() && run.srv.is_empty());
}

// ---- redirects ----

fn hop(from: &str, to: &str) -> (String, Route) {
    (from.to_owned(), Route::Redirect(302, format!("https://{to}/autodiscover/autodiscover.xml")))
}

fn chain(hosts: &[&str], settled: Route) -> AutodiscoverStandIn {
    let mut standin = AutodiscoverStandIn::new();
    for pair in hosts.windows(2) {
        let (from, route) = hop(pair[0], pair[1]);
        standin = standin.route(&from, route);
    }
    standin.route(hosts[hosts.len() - 1], settled)
}

#[test]
fn a_redirect_inside_the_domain_is_followed_without_asking() {
    let standin = chain(&["example.org", "mail.example.org"], good());
    let run = go(&standin, None, &[]);
    found(&run);
    assert!(run.asked.is_empty());
    assert_eq!(standin.hosts_asked(), ["example.org", "mail.example.org"]);
    only_to(&standin, &[]);
    for status in [301, 302, 303, 307, 308] {
        let standin = AutodiscoverStandIn::new()
            .route("example.org", Route::Redirect(status, "/autodiscover/autodiscover.xml".into()))
            .route("autodiscover.example.org", good());
        // (A path on the same host is the same host again: a loop, ended by the cap.)
        let run = run_with(&standin, search("ada@example.org"), None, &[]);
        assert_eq!(run.outcome, Outcome::Failed(Failure::TooManyRedirects), "{status}");
    }
    let standin =
        AutodiscoverStandIn::new().route("example.org", Route::Redirect(301, "https://example.org:8443/autodiscover/autodiscover.xml".into()));
    assert_eq!(run_with(&standin, search("ada@example.org"), None, &[]).outcome, Outcome::Failed(Failure::TooManyRedirects));
}

#[test]
fn a_redirect_outside_the_domain_stops_and_asks() {
    let standin = chain(&["example.org", "login.example.net"], good());
    let mut machine = search("ada@example.org");
    let Step::Request(request) = machine.step() else { panic!("no request") };
    machine.response(block_on(standin.exchange(&request)).unwrap());
    // Stopped, naming the host; the question is the same however often it is asked; nothing was sent there.
    for _ in 0..3 {
        let Step::NeedsYes(consent) = machine.step() else { panic!("not asked") };
        assert_eq!((consent.host(), consent.reason()), ("login.example.net", ConsentReason::Redirect));
    }
    assert_eq!(standin.hosts_asked(), ["example.org"]);
    machine.agree();
    let Step::Request(request) = machine.step() else { panic!("not sent on") };
    assert_eq!(request.url(), "https://login.example.net/autodiscover/autodiscover.xml");
    machine.response(block_on(standin.exchange(&request)).unwrap());
    // It asks for the sign-in, and only then does the sign-in go.
    let Step::Request(again) = machine.step() else { panic!("no sign-in asked for") };
    assert_eq!(again.field("authorization"), Some(BASIC));
    machine.response(block_on(standin.exchange(&again)).unwrap());
    assert!(matches!(machine.step(), Step::Done(Outcome::Found(_))));
    assert_eq!(standin.hosts_asked(), ["example.org", "login.example.net"]);

    // Said no: it is never sent there, and the next place in the domain is tried.
    let standin = chain(&["example.org", "login.example.net"], good()).route("autodiscover.example.org", good());
    let run = go(&standin, None, &[false]);
    found(&run);
    assert_eq!(standin.hosts_asked(), ["example.org", "autodiscover.example.org"]);
}

#[test]
fn a_redirect_that_is_not_https_is_refused() {
    for location in [
        "http://mail.example.org/autodiscover/autodiscover.xml",
        "HTTP://mail.example.org/autodiscover/autodiscover.xml",
        "http://127.0.0.1/autodiscover/autodiscover.xml",
        "ftp://mail.example.org/",
        "//mail.example.org/autodiscover/autodiscover.xml",
        "autodiscover/autodiscover.xml",
        "https://user:pw@mail.example.org/autodiscover/autodiscover.xml",
        "https://mail.example.org/a b",
        "javascript:alert(1)",
        "",
    ] {
        let standin = AutodiscoverStandIn::new().route("example.org", Route::Redirect(302, location.into())).route("mail.example.org", good());
        let run = run_with(&standin, search("ada@example.org"), None, &[]);
        assert_eq!(run.outcome, Outcome::Failed(Failure::InsecureRedirect), "{location:?}");
        // (The stand-in fails the test by itself if anything is asked over plain HTTP.)
        assert_eq!(standin.hosts_asked(), ["example.org", "autodiscover.example.org"], "{location:?}");
    }
    // The same in an answer's redirectUrl.
    let standin =
        AutodiscoverStandIn::new().route("example.org", Route::Document(redirect_url("http://mail.example.org/autodiscover/autodiscover.xml")));
    assert_eq!(run_with(&standin, search("ada@example.org"), None, &[]).outcome, Outcome::Failed(Failure::InsecureRedirect));
}

// ---- Exchange Online ----

#[test]
fn a_mailbox_in_exchange_online_is_said_so_and_nothing_is_sent_there() {
    // The settings name a Microsoft 365 host.
    let online = Route::Document(settings(
        "https://outlook.office365.com/EWS/Exchange.asmx",
        "https://outlook.office365.com/EWS/Exchange.asmx",
        "outlook.office365.com",
    ));
    let standin = AutodiscoverStandIn::new().route("example.org", online);
    let run = go(&standin, None, &[]);
    assert_eq!(run.outcome, Outcome::ExchangeOnline);
    assert!(run.asked.is_empty());

    // Only the server says so.
    let route = Route::Document(settings(INTERNAL, EXTERNAL, "mail.eur01.outlook.com"));
    let standin = AutodiscoverStandIn::new().route("example.org", route);
    assert_eq!(run_with(&standin, search("ada@example.org"), None, &[]).outcome, Outcome::ExchangeOnline);

    // A redirect to Microsoft's Autodiscover: never asked, never sent the sign-in.
    for target in ["https://autodiscover-s.outlook.com/autodiscover/autodiscover.xml", "https://outlook.office365.com/autodiscover/autodiscover.xml"]
    {
        let standin = AutodiscoverStandIn::new()
            .route("example.org", Route::Redirect(302, target.into()))
            .route("autodiscover-s.outlook.com", good())
            .route("outlook.office365.com", good());
        let run = run_with(&standin, search("ada@example.org"), None, &[true, true]);
        assert_eq!(run.outcome, Outcome::ExchangeOnline, "{target}");
        assert!(run.asked.is_empty(), "{target}");
        assert_eq!(standin.hosts_asked(), ["example.org"], "{target}");
    }
    let standin = AutodiscoverStandIn::new()
        .route("example.org", Route::Document(redirect_url("https://autodiscover-s.outlook.com/autodiscover/autodiscover.xml")));
    assert_eq!(run_with(&standin, search("ada@example.org"), None, &[true]).outcome, Outcome::ExchangeOnline);

    // A redirect to an address in a tenant.
    let standin = AutodiscoverStandIn::new().route("example.org", Route::Document(redirect_addr("ada@example.onmicrosoft.com")));
    let run = run_with(&standin, search("ada@example.org"), None, &[true]);
    assert_eq!((run.outcome, run.asked.len(), standin.hosts_asked().len()), (Outcome::ExchangeOnline, 0, 1));

    // The owner's own address is a Microsoft one: no request at all.
    for email in ["ada@outlook.com", "ada@Hotmail.OUTLOOK.com", "ada@contoso.onmicrosoft.com"] {
        let standin = AutodiscoverStandIn::new();
        assert_eq!(run_with(&standin, search(email), None, &[]).outcome, Outcome::ExchangeOnline, "{email}");
        assert!(standin.hosts_asked().is_empty(), "{email}");
    }
}

#[test]
fn look_alikes_of_microsoft_hosts_are_not_exchange_online() {
    for yes in [
        "outlook.com",
        "mail.outlook.com",
        "outlook.office365.com",
        "x.y.onmicrosoft.com",
        "partner.outlook.cn",
        "hotmail.com",
        "autodiscover.hotmail.com",
        "live.com",
        "msn.com",
    ] {
        assert!(is_exchange_online(yes), "{yes}");
    }
    for no in [
        "outlook.abc.com",
        "mail.outlook.abc.com",
        "live.bbc.com",
        "msn.xy.org",
        "live.co.uk",
        "hotmail.co.uk",
        "outlook.de",
        "live.somecompany.example",
        "hotmail.com.evil.example",
        "hotmail",
        "notoutlook.com",
        "outlook.com.example.org",
        "office365.com.evil.example",
        "example.org",
        "outlook",
        "",
        "xoffice.com",
    ] {
        assert!(!is_exchange_online(no), "{no}");
    }
}

// ---- the server's own address ----

#[test]
fn an_address_on_another_host_asks_before_the_password_goes_there() {
    let route = || {
        Route::Document(settings(
            "https://exch.hoster.example.net/EWS/Exchange.asmx",
            "https://exch.hoster.example.net/EWS/Exchange.asmx",
            "exch.hoster.example.net",
        ))
    };
    let standin = AutodiscoverStandIn::new().route("example.org", route());
    let run = go(&standin, None, &[true]);
    assert_eq!(found(&run).urls(), ["https://exch.hoster.example.net/EWS/Exchange.asmx"]);
    assert_eq!(run.asked, [("exch.hoster.example.net".to_owned(), ConsentReason::MailServer)]);

    let standin = AutodiscoverStandIn::new().route("example.org", route());
    let run = run_with(&standin, search("ada@example.org"), None, &[false]);
    assert_eq!(run.outcome, Outcome::Failed(Failure::Declined));

    // A host agreed to for a redirect is not asked about again for the address.
    let standin = AutodiscoverStandIn::new()
        .route("example.org", Route::Redirect(302, "https://exch.hoster.example.net/autodiscover/autodiscover.xml".into()))
        .route("exch.hoster.example.net", route());
    let run = run_with(&standin, search("ada@example.org"), None, &[true]);
    found(&run);
    assert_eq!(run.asked.len(), 1);
}

// ---- failures ----

// ---- hostile answers ----

/// An answer read as it is for `ada@example.org`.
fn answer_for_ada(body: &[u8]) -> Answer {
    read_answer(body, "ada@example.org")
}

// ---- the request, the secrets, misuse ----

// ---- any answer, in any order ----

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn arbitrary_answers_are_never_a_panic(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let _ = answer_for_ada(&bytes);
    }

    #[test]
    fn any_run_of_responses_ends_with_nothing_sent_outside_the_domain(
        responses in proptest::collection::vec((any::<u16>(), "[ -~]{0,60}", proptest::collection::vec(any::<u8>(), 0..200), 0u8..4), 0..40),
        srv in proptest::collection::vec("[ -~]{0,30}", 0..5),
    ) {
        let mut machine = search("ada@example.org");
        let mut feed = responses.into_iter();
        let mut done = false;
        for _ in 0..200 {
            match machine.step() {
                Step::Request(request) => {
                    // Only ever HTTPS, and only to the owner's domain: nobody has agreed to anything.
                    prop_assert!(request.url().starts_with("https://"));
                    let host = host_of(request.url()).unwrap_or_default();
                    prop_assert!(is_within(&host, "example.org"), "{host}");
                    match feed.next() {
                        Some((status, location, body, kind)) => {
                            let response = HttpResponse::new(status, body).with_field("Location", &location);
                            machine.response(if kind == 0 { Err(TransportError::Other) } else { Ok(response) });
                        }
                        None => machine.response(Err(TransportError::TimedOut)),
                    }
                }
                Step::LookupSrv(_) => machine.srv(Some(srv.iter().map(|host| (host.clone(), 443)).collect())),
                Step::NeedsYes(_) => machine.decline(),
                Step::Done(_) => { done = true; break; }
            }
        }
        prop_assert!(done);
    }
}

// ---- the sign-in goes only in answer to a challenge ----

// ---- Microsoft's own mail ----

// ---- the SRV port, the server's name, the redacted name ----

// ---- which hosts the sign-in goes to unasked (AU3-V1) ----

// ---- the alias of autodiscover.<domain> ----

// ---- the personal archive (#1818) ----
