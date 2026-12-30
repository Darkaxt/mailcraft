// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Discovery against the strict stand-in, one server for each host of the world a test makes:
//! every step, and the rules about where the password goes (nothing here is a real account's).
use super::*;
use crate::standin::StandIn;
use std::sync::Mutex;

const USER: &str = "owner@example.org";
const PASSWORD: &str = "test-only-not-a-secret";

/// One request that reached the world.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sent {
    origin: String,
    method: String,
    path: String,
    credential: bool,
}

type Override = Box<dyn Fn(&HttpRequest) -> Option<Result<HttpResponse, TransportError>>>;

/// Hosts that answer as stand-ins do, and hosts that misbehave as a test scripts them.
struct World {
    servers: Vec<StandIn>,
    over: Vec<Override>,
    log: Mutex<Vec<Sent>>,
}

impl World {
    fn new(origins: &[&str]) -> World {
        let servers = origins
            .iter()
            .map(|origin| {
                let s = StandIn::new(origin, USER, PASSWORD).unwrap();
                s.add_calendar("work", "Work", false);
                s.add_calendar("shared", "Shared", true);
                s.add_task_list("tasks", "Tasks");
                s.add_address_book("people", "People", false);
                s
            })
            .collect();
        World { servers, over: Vec::new(), log: Mutex::new(Vec::new()) }
    }

    fn with(mut self, over: impl Fn(&HttpRequest) -> Option<Result<HttpResponse, TransportError>> + 'static) -> World {
        self.over.push(Box::new(over));
        self
    }

    fn sent(&self) -> Vec<Sent> {
        self.log.lock().unwrap().clone()
    }

    /// The requests that carried the password, as (origin, path).
    fn credentialed(&self) -> Vec<(String, String)> {
        self.sent().into_iter().filter(|s| s.credential).map(|s| (s.origin, s.path)).collect()
    }

    fn to(&self, host: &str) -> Vec<Sent> {
        self.sent().into_iter().filter(|s| s.origin.contains(host)).collect()
    }
}

impl HttpExchange for World {
    fn exchange(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let origin = Origin::parse(request.url()).unwrap();
        let path = origin.path(request.url()).unwrap_or_default();
        self.log.lock().unwrap().push(Sent {
            origin: origin.base(),
            method: request.method().as_str().to_owned(),
            path,
            credential: request.field("authorization").is_some(),
        });
        for over in &self.over {
            if let Some(answer) = over(request) {
                return answer;
            }
        }
        match self.servers.iter().find(|s| *s.origin() == origin) {
            Some(server) => Ok(server.handle(request)),
            None => Err(TransportError::Unreachable),
        }
    }
}

fn secret() -> Login {
    Login::new(USER, PASSWORD, [7; 16]).unwrap()
}

fn search(email: &str, calendars: bool, contacts: bool) -> Discovery {
    Discovery::new(email, secret(), calendars, contacts).unwrap()
}

/// No look-up is expected to find anything.
fn no_srv(_: &SrvName) -> Option<SrvAnswer> {
    None
}

/// The test does not expect a question.
fn never_asked(consent: &Consent) -> bool {
    panic!("the owner was asked about {}", consent.host())
}

fn names(located: &Located) -> Vec<String> {
    located.collections().calendars.iter().filter_map(|c| c.display_name.clone()).collect()
}

fn found(outcome: Outcome) -> Discovered {
    match outcome {
        Outcome::Found(found) => found,
        other => panic!("not found: {other:?}"),
    }
}

/// Every credentialed request was preceded, to the same origin, by one without: the password
/// goes only in answer to a host's own challenge.
fn only_after_a_challenge(world: &World) {
    let sent = world.sent();
    for (at, request) in sent.iter().enumerate() {
        if request.credential {
            assert!(
                sent.iter().take(at).any(|before| before.origin == request.origin && !before.credential),
                "a credential went to {} before it was asked for",
                request.origin
            );
        }
    }
}

fn redirect(to: &str) -> HttpResponse {
    HttpResponse::new(301, Vec::new()).with_field("Location", to)
}

#[test]
fn the_typed_address_is_the_only_place_asked_and_both_kinds_come_back() {
    let world = World::new(&["https://dav.example.net", "https://example.org"]);
    let mut disc = search(USER, true, true)
        .typed(Kind::Calendar, "https://dav.example.net/dav/")
        .unwrap()
        .typed(Kind::AddressBook, "https://dav.example.net/dav/")
        .unwrap();
    let done = found(disc.run(&world, no_srv, never_asked));
    assert_eq!(names(done.calendars().unwrap()), ["Work", "Shared"]);
    assert_eq!(done.calendars().unwrap().home(), "https://dav.example.net/dav/cal/owner/");
    assert_eq!(done.contacts().unwrap().collections().address_books.len(), 1);
    // The task list in the home is passed over, and so is the home itself.
    assert_eq!(done.calendars().unwrap().collections().passed_over, 2);
    // Nothing went anywhere but the typed host, and the password only after its own 401.
    assert!(world.sent().iter().all(|s| s.origin == "https://dav.example.net"));
    only_after_a_challenge(&world);
    let first = &world.sent()[0];
    assert_eq!((first.method.as_str(), first.credential), ("PROPFIND", false));
    // The second kind did not ask the host to challenge again.
    assert_eq!(world.sent().iter().filter(|s| !s.credential).count(), 1);
    assert!(world.servers.iter().all(|s| s.violations().is_empty()));
}

#[test]
fn the_mail_server_is_the_owner_s_and_gets_the_password_in_answer_to_its_challenge() {
    let world = World::new(&["https://imap.example.org"]);
    let mut disc = search(USER, true, false).mail_host("IMAP.example.org.");
    let outcome = disc.run(&world, no_srv, never_asked);
    assert_eq!(names(found(outcome).calendars().unwrap()), ["Work", "Shared"]);
    // (The well-known address redirected to the root, as RFC 6764 §5 has it.)
    assert!(world.sent().iter().any(|s| s.path == "/.well-known/caldav" && !s.credential));
    only_after_a_challenge(&world);
}

fn off_domain() -> World {
    World::new(&["https://dav.example.net"])
        .with(|r| (r.url().starts_with("https://example.org/.well-known/")).then(|| Ok(redirect("https://dav.example.net/dav/"))))
}

#[test]
fn an_off_domain_redirect_asks_before_any_request_and_a_no_sends_nothing() {
    let world = off_domain();
    let mut disc = search(USER, true, false);
    // Step by step: the question names the host whole, before anything is sent to it.
    let mut asked = None;
    loop {
        match disc.step() {
            Step::Request(request) => {
                let result = world.exchange(&request);
                disc.response(result);
            }
            Step::LookupSrv(_) => disc.srv(None),
            Step::NeedsYes(consent) => {
                assert_eq!((consent.host(), consent.reason()), ("dav.example.net", ConsentReason::Elsewhere));
                assert!(world.to("dav.example.net").is_empty(), "asked first");
                asked = Some(consent.host().to_owned());
                disc.decline();
            }
            Step::Done(outcome) => {
                assert_eq!(outcome, Outcome::Failed(Failure::Declined));
                break;
            }
        }
    }
    assert!(asked.is_some());
    // A no sends nothing at all to that host, and it is not asked again.
    assert!(world.to("dav.example.net").is_empty());
}

/// Only the preset's host exactly, over `https` on port 443: a bare 401 from a look-alike host,
/// another port or plain `http`, reached from the preset's address, gets no password (#1832).
#[test]
fn a_bare_401_from_a_look_alike_host_another_port_or_http_gets_no_password() {
    for target in ["https://sync.infomaniak.com.example.net", "https://sync.infomaniak.com:8443", "http://sync.infomaniak.com"] {
        let to = format!("{target}/dav/");
        let world = World::new(&[]).with(move |r| {
            if r.url() == "https://sync.infomaniak.com/" {
                return Some(Ok(redirect(&to)));
            }
            // A bare Basic 401 to anything sent without the password, as Infomaniak's host answers.
            r.url().starts_with(target).then(|| Ok(HttpResponse::new(401, Vec::new()).with_field("WWW-Authenticate", "Basic realm=\"sabre/dav\"")))
        });
        let mut disc = search(USER, true, false).mail_host("mail.infomaniak.com");
        let outcome = disc.run(&world, no_srv, |_| true);
        assert!(!matches!(outcome, Outcome::Found(_)), "{target}: {outcome:?}");
        assert!(world.credentialed().is_empty(), "{target}: {:?}", world.sent());
        if target.starts_with("https") {
            // It was reached, and asked what it is, without the password.
            assert!(world.sent().iter().any(|s| s.origin == target && s.method == "OPTIONS"), "{target}: {:?}", world.sent());
        }
    }
}
