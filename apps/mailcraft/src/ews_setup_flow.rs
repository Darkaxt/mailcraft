// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The host's side of Add Account for an Exchange server account (#252, E7): the search through
//! the strict stand-in for Autodiscover, and the test of the account through the host's own
//! transport against a loopback server that answers with the strict stand-in for Exchange Web
//! Services behind Basic, NTLM or Kerberos alone. Nothing leaves the machine; every name, address
//! and fingerprint is invented.

use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mailcraft_ews::standin::block_on;
use mailcraft_ews::standin_autodiscover::{AutodiscoverStandIn, Route, settings};
use mailcraft_ews::{HttpExchange, HttpRequest, HttpResponse, Secret, TransportError};
use mailcraft_net::{CertificateFault, CertificateInfo, CertificateProblem};
use mailcraft_ui_egui::ews_setup::{EwsConsentReason, EwsSetupEnd, EwsSetupEvent, EwsSetupFailure, EwsSetupJob};

use crate::ews_setup::{Probed, Who, World, setup_with};
use crate::ews_up_flow::{Mode, PASSWORD, serve};

const ME: &str = "ada@example.org";
const EWS: &str = "https://mail.example.org/EWS/Exchange.asmx";
const INTERNAL: &str = "https://exch01.corp.example.org/EWS/Exchange.asmx";

/// The world of one test: Autodiscover's stand-in, what the DNS says, and how the account's test
/// goes: scripted, or the host's own transport at a loopback server that stands in for `EWS`.
struct Fake {
    autodiscover: AutodiscoverStandIn,
    exchangers: Vec<String>,
    srv: Option<Vec<(String, u16)>>,
    scripted: Mutex<Option<Probed>>,
    /// Where the account is really tested.
    loopback: Option<String>,
    /// What the test of the account was asked: the address, whether a password was in the job, and
    /// the fingerprint trusted.
    probes: Mutex<Vec<(String, bool, String)>>,
    lookups: Mutex<Vec<String>>,
}

impl Fake {
    fn new(autodiscover: AutodiscoverStandIn) -> Fake {
        Fake {
            autodiscover,
            exchangers: Vec::new(),
            srv: None,
            scripted: Mutex::new(None),
            loopback: None,
            probes: Mutex::new(Vec::new()),
            lookups: Mutex::new(Vec::new()),
        }
    }

    fn scripted(self, probed: Probed) -> Fake {
        *self.scripted.lock().unwrap() = Some(probed);
        self
    }
}

impl World for Fake {
    fn exchange(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        block_on(self.autodiscover.exchange(request)).unwrap()
    }

    fn mail_exchangers(&self, domain: &str) -> Vec<String> {
        self.lookups.lock().unwrap().push(domain.to_owned());
        self.exchangers.clone()
    }

    fn srv(&self, _name: &str) -> (Option<Vec<(String, u16)>>, Vec<String>) {
        (self.srv.clone(), Vec::new())
    }

    fn probe(&self, url: &str, who: &Who, trusted: &str) -> Probed {
        self.probes.lock().unwrap().push((url.to_owned(), !who.password.is_empty(), trusted.to_owned()));
        if let Some(probed) = self.scripted.lock().unwrap().take() {
            return probed;
        }
        match &self.loopback {
            Some(loopback) => crate::ews_setup::Real.probe(loopback, who, trusted),
            None => Probed::Failed(EwsSetupFailure::Unreachable),
        }
    }

    fn look(&self, url: &str, trusted: &str) -> Probed {
        self.probes.lock().unwrap().push((url.to_owned(), false, trusted.to_owned()));
        self.scripted.lock().unwrap().take().unwrap_or(Probed::Failed(EwsSetupFailure::Unreachable))
    }
}

fn info(fingerprint: &str) -> CertificateInfo {
    CertificateInfo {
        fingerprint: fingerprint.into(),
        subject: "mail.example.org".into(),
        issuer: "An Invented CA".into(),
        not_before: 1_700_000_000,
        not_after: 1_900_000_000,
    }
}

fn make_job(email: &str, username: &str, password: &str, url: &str) -> (EwsSetupJob, Sender<bool>) {
    let (tx, answers) = channel();
    let job = EwsSetupJob {
        email: email.into(),
        username: username.into(),
        password: password.into(),
        url: url.into(),
        trusted: String::new(),
        certificate_only: false,
        cloud_archive: false,
        cancel: Arc::new(AtomicBool::new(false)),
        answers,
    };
    (job, tx)
}

/// The Autodiscover stand-in's user: its `BASIC` is "standin" and "password".
fn standin_job(url: &str) -> (EwsSetupJob, Sender<bool>) {
    make_job(ME, "standin", "password", url)
}

/// Runs a job to its end on this thread; what it told, in order.
fn run(world: &Fake, job: &EwsSetupJob) -> Vec<EwsSetupEvent> {
    let mut told = Vec::new();
    setup_with(world, job, &mut |event| told.push(event));
    told
}

fn ended(told: &[EwsSetupEvent]) -> EwsSetupEnd {
    match told.last() {
        Some(EwsSetupEvent::Finished(end)) => end.clone(),
        other => panic!("not finished: {other:?}"),
    }
}

fn document() -> Route {
    Route::Document(settings(INTERNAL, EWS, "exch01.corp.example.org"))
}

/// A loopback server that stands in for the Exchange server, with the sign-in Autodiscover's
/// stand-in takes.
fn server(mode: Mode) -> crate::ews_up_flow::Server {
    let server = serve(mode);
    if mode == Mode::Basic {
        server.standin.state().authorization = Secret::basic("standin", "password").unwrap().expose().to_owned();
    }
    server
}

#[test]
fn the_server_is_found_from_the_address_and_the_account_is_tried_at_it() {
    let standin = AutodiscoverStandIn::new().route("autodiscover.example.org", document());
    let loopback = server(Mode::Basic);
    let mut world = Fake::new(standin);
    world.loopback = Some(loopback.url.clone());
    let (job, _) = standin_job("");
    let told = run(&world, &job);
    // The external address is tried first (Outlook Anywhere's, which any network reaches).
    assert_eq!(ended(&told), EwsSetupEnd::Works { url: EWS.into(), signed_in_with: "basic".into(), cloud_archive: false });
    assert_eq!(told.len(), 1, "no question was asked");
    assert_eq!(world.lookups.lock().unwrap().as_slice(), ["example.org"], "only the domain goes to the DNS");
    // The sign-in went to the owner's own domain only.
    assert_eq!(world.autodiscover.hosts_sent_credentials(), ["autodiscover.example.org"]);
    assert_eq!(world.probes.lock().unwrap().as_slice(), [(EWS.to_owned(), true, String::new())]);
}

#[test]
fn a_host_outside_the_domain_is_asked_about_and_gets_no_password_before_a_yes() {
    for yes in [true, false] {
        let standin = AutodiscoverStandIn::new()
            .route("example.org", Route::Redirect(302, "https://autodiscover.other.example/autodiscover/autodiscover.xml".into()))
            .route("autodiscover.other.example", document());
        let mut world = Fake::new(standin).scripted(Probed::Works("basic"));
        world.srv = None;
        let (job, answers) = standin_job("");
        let (events, seen): (Sender<EwsSetupEvent>, Receiver<EwsSetupEvent>) = channel();
        let (told, hosts_at_the_question) = std::thread::scope(|scope| {
            let world = &world;
            scope.spawn(move || setup_with(world, &job, &mut |event| events.send(event).unwrap()));
            let first = seen.recv_timeout(Duration::from_secs(10)).expect("the owner is asked");
            // The question is out and nothing is answered: what was sent where, so far.
            let credentials = world.autodiscover.hosts_sent_credentials();
            answers.send(yes).unwrap();
            let mut told = vec![first];
            while let Ok(event) = seen.recv_timeout(Duration::from_secs(10)) {
                let done = matches!(event, EwsSetupEvent::Finished(_));
                told.push(event);
                if done {
                    break;
                }
            }
            (told, credentials)
        });
        assert_eq!(told[0], EwsSetupEvent::Consent { host: "autodiscover.other.example".into(), reason: EwsConsentReason::Redirect });
        assert!(!hosts_at_the_question.iter().any(|host| host == "autodiscover.other.example"), "{hosts_at_the_question:?}");
        if yes {
            assert!(matches!(ended(&told), EwsSetupEnd::Works { .. }), "{told:?}");
        } else {
            assert!(!world.autodiscover.hosts_sent_credentials().iter().any(|host| host.ends_with("other.example")));
            assert!(matches!(ended(&told), EwsSetupEnd::Failed(_)), "{told:?}");
            assert!(world.probes.lock().unwrap().is_empty(), "no account test: nothing is sent to a host that was declined");
        }
    }
}

#[test]
fn a_mailbox_in_microsoft_365_stops_the_search_and_nothing_is_sent_to_anyone() {
    // By the domain's mail exchangers, before anything is asked.
    let mut world = Fake::new(AutodiscoverStandIn::new().route("autodiscover.example.org", document()));
    world.exchangers = vec!["example-org.mail.protection.outlook.com".into()];
    let (job, _) = standin_job("");
    let told = run(&world, &job);
    assert_eq!(ended(&told), EwsSetupEnd::ExchangeOnline);
    assert!(world.autodiscover.state().seen.is_empty(), "nothing was asked of the domain");
    assert!(world.probes.lock().unwrap().is_empty());
    // By Autodiscover's own redirect to Microsoft's host: asked nothing there.
    let standin = AutodiscoverStandIn::new()
        .route("example.org", Route::Redirect(302, "https://autodiscover.outlook.com/autodiscover/autodiscover.xml".into()))
        .route("autodiscover.outlook.com", document());
    let world = Fake::new(standin);
    let (job, _) = standin_job("");
    assert_eq!(ended(&run(&world, &job)), EwsSetupEnd::ExchangeOnline);
    assert!(!world.autodiscover.hosts_asked().iter().any(|host| host.ends_with("outlook.com")));
    assert!(world.probes.lock().unwrap().is_empty());
    // And by the address itself.
    let world = Fake::new(AutodiscoverStandIn::new());
    let (job, _) = job_for("ada@outlook.com");
    assert_eq!(ended(&run(&world, &job)), EwsSetupEnd::ExchangeOnline);
    assert!(world.autodiscover.state().seen.is_empty());
}

fn job_for(email: &str) -> (EwsSetupJob, Sender<bool>) {
    make_job(email, "standin", "password", "")
}

#[test]
fn a_certificate_the_system_does_not_trust_ends_the_test_with_the_question_and_nothing_else() {
    for (problem, changed) in
        [(CertificateProblem::NotTrusted(info(&"ab".repeat(32))), false), (CertificateProblem::Changed(info(&"cd".repeat(32))), true)]
    {
        let world = Fake::new(AutodiscoverStandIn::new()).scripted(Probed::Certificate(problem.clone()));
        let (job, _) = standin_job(EWS);
        let end = ended(&run(&world, &job));
        let EwsSetupEnd::Certificate(question) = end else { panic!("{end:?}") };
        assert_eq!((question.url.as_str(), question.changed), (EWS, changed));
        assert_eq!(question.fingerprint, problem.info().fingerprint);
        assert_eq!((question.subject.as_str(), question.issuer.as_str()), ("mail.example.org", "An Invented CA"));
        assert_eq!((question.not_before, question.not_after), (1_700_000_000, 1_900_000_000));
    }
}

#[test]
fn a_certificate_nobody_may_trust_is_told_in_words_and_never_offered() {
    for (fault, said) in [
        (CertificateFault::Expired, mailcraft_ui_egui::ews_setup::EwsCertificateFault::Expired),
        (CertificateFault::NotYetValid, mailcraft_ui_egui::ews_setup::EwsCertificateFault::NotYetValid),
        (CertificateFault::WrongName, mailcraft_ui_egui::ews_setup::EwsCertificateFault::WrongName),
    ] {
        let world =
            Fake::new(AutodiscoverStandIn::new()).scripted(Probed::Certificate(CertificateProblem::Unacceptable(fault, info(&"ab".repeat(32)))));
        let (job, _) = standin_job(EWS);
        assert_eq!(ended(&run(&world, &job)), EwsSetupEnd::Failed(EwsSetupFailure::Certificate(said)));
    }
}

#[test]
fn a_run_for_an_account_on_a_microsoft_host_is_refused_before_any_request() {
    let request = mailcraft_model::sync::EwsMailRequest {
        url: "https://outlook.office365.com/EWS/Exchange.asmx".into(),
        email: ME.into(),
        ..Default::default()
    };
    let mut pieces = Vec::new();
    crate::ews_runner::run_mail_with(&request, PASSWORD, &AtomicBool::new(false), &mut |piece| pieces.push(piece));
    assert_eq!(pieces.len(), 1);
    assert!(pieces[0].errors.iter().any(|line| line.contains("Microsoft")), "{:?}", pieces[0].errors);
    assert!(crate::ews_runner::client("https://outlook.office365.com/EWS/Exchange.asmx", "ada", ME, PASSWORD).is_err());
}
