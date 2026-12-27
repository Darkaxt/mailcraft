// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Accounts and sign-in through a fake `Platform` and a fake token endpoint: Microsoft's page is
//! played by the platform (opened, it hands the address the system would have opened the app
//! with to the core), and the token endpoint is a server on this machine. Nothing leaves it, and
//! every name is invented.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use mailcraft_charset::base64::URL_SAFE_NO_PAD;
use mailcraft_engine::Session;

use crate::fake_tests::{FakeSecrets, block_on, now};
use crate::{
    Core, CoreError, HostError, NetworkKind, NotificationRecord, Permission, PermissionOutcome, Platform, RedirectKind, SecretStore, SignInOutcome,
};

const SCHEME: &str = "org.example.mailcraft";
const ADA: &str = "ada@lumen.example";
const ORGANISATION: &str = "3a1c5e7b-9d2f-4a6c-8e0b-1d3f5a7c9e2b";

/// A token endpoint on this machine: answers each request with what `answer` makes of its form.
struct TokenServer {
    port: u16,
    forms: Arc<Mutex<Vec<String>>>,
}

impl TokenServer {
    fn start(answer: impl Fn(&str) -> (u16, String) + Send + 'static) -> TokenServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let forms = Arc::new(Mutex::new(Vec::new()));
        let kept = forms.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut data = Vec::new();
                let mut chunk = [0u8; 4096];
                let body_at = loop {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break None;
                    }
                    data.extend_from_slice(&chunk[..n]);
                    if let Some(i) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        break Some(i + 4);
                    }
                };
                let Some(body_at) = body_at else { continue };
                let head = String::from_utf8_lossy(&data[..body_at]).to_lowercase();
                let length: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                while data.len() < body_at + length {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    data.extend_from_slice(&chunk[..n]);
                }
                let form = String::from_utf8_lossy(&data[body_at..]).to_string();
                kept.lock().unwrap().push(form.clone());
                let (status, body) = answer(&form);
                let reason = if status == 200 { "OK" } else { "Bad Request" };
                let reply = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        TokenServer { port, forms }
    }

    fn asked(&self) -> usize {
        self.forms.lock().unwrap().len()
    }
}

/// What the token endpoint gives for a good code: access and refresh tokens, and who it is.
fn tokens_for(email: &str, name: &str, refresh: &str) -> String {
    let claims = format!(
        r#"{{"iss":"https://login.microsoftonline.com/{ORGANISATION}/v2.0","aud":"{client}","iat":1000,"exp":4102444800,"email":"{email}","name":"{name}","tid":"{ORGANISATION}"}}"#,
        client = crate::sync::MS_CLIENT_ID
    );
    let id_token = format!("e30.{}.sig", URL_SAFE_NO_PAD.encode(claims.as_bytes()));
    format!(r#"{{"token_type":"Bearer","expires_in":3599,"access_token":"the-access-token","refresh_token":"{refresh}","id_token":"{id_token}"}}"#)
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).and_then(|pair| std::str::from_utf8(pair).ok()).and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (b'+', _) => {
                out.push(b' ');
                i += 1;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_of(url: &str) -> HashMap<String, String> {
    let query = url.split_once('?').map_or("", |(_, q)| q);
    query.split('&').filter_map(|pair| pair.split_once('=')).map(|(k, v)| (percent_decoded(k), percent_decoded(v))).collect()
}

type OnPage = Box<dyn Fn(&Core, &HashMap<String, String>) + Send + Sync>;

/// A phone: Microsoft's page is `on_page`, what it does when it is opened.
struct Phone {
    secrets: Arc<FakeSecrets>,
    has_store: AtomicBool,
    opens: AtomicBool,
    core: Mutex<Weak<Core>>,
    on_page: Mutex<OnPage>,
    pages: Mutex<Vec<String>>,
}

impl Platform for Phone {
    fn secrets(&self) -> Result<Option<Arc<dyn SecretStore>>, HostError> {
        Ok(self.has_store.load(Ordering::Relaxed).then(|| self.secrets.clone() as Arc<dyn SecretStore>))
    }

    fn redirect(&self) -> Result<RedirectKind, HostError> {
        Ok(RedirectKind::CustomScheme { scheme: SCHEME.to_string() })
    }

    fn open_sign_in_page(&self, url: String) -> Result<(), HostError> {
        if !self.opens.load(Ordering::Relaxed) {
            return Err(HostError::Failed);
        }
        self.pages.lock().unwrap().push(url.clone());
        let core = self.core.lock().unwrap().upgrade();
        if let Some(core) = core {
            (self.on_page.lock().unwrap())(&core, &query_of(&url));
        }
        Ok(())
    }

    fn sign_in_returned(&self) -> Result<(), HostError> {
        Ok(())
    }

    fn notify(&self, _: NotificationRecord) -> Result<(), HostError> {
        Err(HostError::Unsupported)
    }

    fn schedule_reminder(&self, _: i64, _: NotificationRecord) -> Result<(), HostError> {
        Err(HostError::Unsupported)
    }

    fn open_file(&self, _: String, _: Vec<u8>) -> Result<(), HostError> {
        Err(HostError::Unsupported)
    }

    fn open_link(&self, _: String) -> Result<(), HostError> {
        Err(HostError::Unsupported)
    }

    fn now(&self) -> Result<i64, HostError> {
        Ok(now())
    }

    fn utc_offset_minutes(&self, _: i64) -> Result<i32, HostError> {
        Ok(0)
    }

    fn time_zone_name(&self) -> Result<String, HostError> {
        Err(HostError::Unsupported)
    }

    fn memory_budget(&self) -> Result<Option<u64>, HostError> {
        Ok(None)
    }

    fn network(&self) -> Result<NetworkKind, HostError> {
        Ok(NetworkKind::Unknown)
    }
}

struct Rig {
    core: Arc<Core>,
    phone: Arc<Phone>,
}

impl Rig {
    fn new(server: &TokenServer) -> Rig {
        let phone = Arc::new(Phone {
            secrets: Arc::new(FakeSecrets::default()),
            has_store: AtomicBool::new(true),
            opens: AtomicBool::new(true),
            core: Mutex::new(Weak::new()),
            on_page: Mutex::new(Box::new(|_, _| {})),
            pages: Mutex::new(Vec::new()),
        });
        let core = Core::start(phone.clone(), Session::empty).unwrap();
        *phone.core.lock().unwrap() = Arc::downgrade(&core);
        *core.signins.server.lock().unwrap() =
            Some((format!("http://127.0.0.1:{0}/authorize", server.port), format!("http://127.0.0.1:{0}/token", server.port)));
        Rig { core, phone }
    }

    /// Microsoft's page comes back with `tail` after the redirect address (`{state}` filled in).
    fn page_comes_back_with(&self, tail: &'static str) {
        *self.phone.on_page.lock().unwrap() = Box::new(move |core, asked| {
            let address = format!("{SCHEME}://oauth2redirect{}", tail.replace("{state}", &asked["state"]));
            assert!(core.hand_back_redirect(address), "a sign-in was waiting for it");
        });
    }

    fn sign_in(&self, hint: &str) -> SignInOutcome {
        block_on(self.core.sign_in_microsoft(hint.to_string(), Default::default())).unwrap()
    }

    fn secret(&self, key: &str) -> Option<String> {
        self.phone.secrets.kept.lock().unwrap().iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }

    /// The sign-ins kept (Send/Receive's own entries, the index of the names it wrote among them,
    /// are no sign-in).
    fn secrets_kept(&self) -> usize {
        self.phone.secrets.kept.lock().unwrap().iter().filter(|(k, _)| !k.starts_with("mailcraft:")).count()
    }

    fn accounts(&self) -> Vec<(u64, String)> {
        block_on(self.core.folders(0)).unwrap().accounts.into_iter().filter(|a| a.kind == "microsoft").map(|a| (a.id, a.email)).collect()
    }
}

const CODE_BACK: &str = "?code=the-code&state={state}";

fn good_server() -> TokenServer {
    TokenServer::start(|_| (200, tokens_for(ADA, "Ada Lumen", "refresh-token-1")))
}

fn signed_in(rig: &Rig) -> u64 {
    rig.page_comes_back_with(CODE_BACK);
    match rig.sign_in("") {
        SignInOutcome::SignedIn { account, .. } => account,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_sign_in_adds_the_account_and_keeps_only_the_refresh_token_in_the_secure_store() {
    let server = good_server();
    let rig = Rig::new(&server);
    rig.page_comes_back_with(CODE_BACK);
    let outcome = rig.sign_in("ada@lumen.example");
    let SignInOutcome::SignedIn { account, email, name } = outcome.clone() else { panic!("{outcome:?}") };
    assert_eq!((email.as_str(), name.as_str()), (ADA, "Ada Lumen"));
    assert_eq!(rig.accounts(), vec![(account, ADA.to_string())]);
    // A phone keeps a month of mail offline until the owner says otherwise (the desktop, twelve).
    assert_eq!(block_on(rig.core.keep_offline(account)).unwrap(), "1m");
    // The refresh token is in the store, under the account's address, and nothing else is.
    assert_eq!(rig.secret("refresh:ada@lumen.example|graph").as_deref(), Some("refresh-token-1"));
    assert_eq!(rig.secrets_kept(), 1);
    // No token is in the outcome's debug text, nor is the access token kept anywhere.
    let text = format!("{outcome:?}");
    assert!(!text.contains("refresh-token-1") && !text.contains("the-access-token"));
    assert!(!rig.phone.secrets.kept.lock().unwrap().iter().any(|(_, v)| v.contains("the-access-token")));
    // The page was sent where the system brings the app back to, for what a Graph account takes
    // and, so that the owner is asked once, the shared mailboxes' two the phone uses; not the
    // to-dos', nor the shared calendars', which the phone doesn't read.
    let page = query_of(&rig.phone.pages.lock().unwrap()[0]);
    assert_eq!(page["redirect_uri"], format!("{SCHEME}://oauth2redirect"));
    assert_eq!(page["login_hint"], ADA);
    let scope = &page["scope"];
    assert!(scope.contains("Mail.ReadWrite.Shared") && scope.contains("Mail.Send.Shared"), "{scope}");
    assert!(!scope.contains("Tasks") && !scope.contains("Calendars.ReadWrite.Shared"), "{scope}");
    // (Nor what keeping the rules, the automatic replies and the categories in step takes, #661:
    // the mailbox's settings are only read.)
    assert!(page["scope"].contains("MailboxSettings.Read") && !page["scope"].contains("MailboxSettings.ReadWrite"), "{}", page["scope"]);
    // The code went to the token endpoint once, with the verifier whose hash the page was shown.
    assert_eq!(server.asked(), 1);
    // The next hand-back finds nobody waiting.
    assert!(!rig.core.hand_back_redirect(format!("{SCHEME}://oauth2redirect?code=x&state=y")));
}

#[test]
fn an_address_with_the_wrong_state_is_refused_and_nothing_is_traded_or_kept() {
    let server = good_server();
    let rig = Rig::new(&server);
    for tail in [
        "?code=c&state=not-the-state",
        "?code=c",
        "?code=c&state={state}&evil=1",
        "?code=c&state={state}&code=d",
        "?state={state}",
        "?code=c&state={state}#more",
    ] {
        rig.page_comes_back_with(tail);
        let outcome = rig.sign_in("");
        assert!(matches!(outcome, SignInOutcome::Failed { .. } | SignInOutcome::Declined), "{tail}: {outcome:?}");
        assert!(rig.accounts().is_empty(), "{tail}");
    }
    assert_eq!((server.asked(), rig.secrets_kept()), (0, 0));
}

#[test]
fn a_store_that_refuses_or_is_missing_means_no_account_and_no_half_kept_sign_in() {
    let server = good_server();
    let rig = Rig::new(&server);
    rig.page_comes_back_with(CODE_BACK);
    rig.phone.secrets.refuse.store(true, Ordering::Relaxed);
    assert!(matches!(rig.sign_in(""), SignInOutcome::Failed { .. }));
    rig.phone.secrets.refuse.store(false, Ordering::Relaxed);
    rig.phone.has_store.store(false, Ordering::Relaxed);
    assert!(matches!(rig.sign_in(""), SignInOutcome::Failed { .. }));
    assert_eq!((rig.accounts().len(), rig.secrets_kept()), (0, 0));
}

#[test]
fn a_permission_signed_in_by_somebody_else_is_not_kept() {
    let server = good_server();
    let rig = Rig::new(&server);
    let account = signed_in(&rig);
    let other = TokenServer::start(|_| (200, tokens_for("bob@lumen.example", "Bob", "bobs-refresh-token")));
    *rig.core.signins.server.lock().unwrap() =
        Some((format!("http://127.0.0.1:{0}/authorize", other.port), format!("http://127.0.0.1:{0}/token", other.port)));
    rig.page_comes_back_with(CODE_BACK);
    let outcome = block_on(rig.core.grant_permission(account, Permission::Tasks)).unwrap();
    assert!(matches!(outcome, PermissionOutcome::Failed { .. }), "{outcome:?}");
    assert_eq!(rig.secret("refresh:ada@lumen.example|graph").as_deref(), Some("refresh-token-1"));
    assert_eq!(rig.secrets_kept(), 1);
}

#[test]
fn removing_an_account_removes_its_mail_and_its_sign_in_and_nothing_else() {
    let server = good_server();
    let rig = Rig::new(&server);
    let account = signed_in(&rig);
    rig.phone.secrets.kept.lock().unwrap().push(("refresh:someone@else.example|graph".into(), "theirs".into()));
    // A wrong id removes nothing.
    assert!(block_on(rig.core.remove_account(account + 99)).is_err());
    assert_eq!((rig.accounts().len(), rig.secrets_kept()), (1, 2));
    block_on(rig.core.remove_account(account)).unwrap();
    assert!(rig.accounts().is_empty());
    assert_eq!(rig.secret("refresh:ada@lumen.example|graph"), None);
    assert_eq!(rig.secret("refresh:someone@else.example|graph").as_deref(), Some("theirs"));
    // Gone: removing it again is an error, not a panic.
    assert!(matches!(block_on(rig.core.remove_account(account)), Err(CoreError::Failed { .. })));
}

/// Polls `fut` (without waiting on a waker: the core's calls are polled again every few
/// milliseconds) until `until` holds, then drops it unfinished, as an app's cancelled coroutine does.
fn drop_when<F: std::future::Future>(fut: F, until: impl Fn() -> bool) {
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut fut = std::pin::pin!(fut);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !until() {
        assert!(fut.as_mut().poll(&mut cx).is_pending(), "the call ended before it could be dropped");
        assert!(std::time::Instant::now() < deadline, "the call never got there");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn a_check_dropped_while_its_account_is_removed_never_puts_its_sign_in_back() {
    let (answer, wait) = std::sync::mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let answered = Arc::new(AtomicBool::new(false));
    let told = answered.clone();
    let server = TokenServer::start(move |form| {
        if percent_decoded(form).contains("grant_type=refresh_token") {
            // Microsoft's answer is held until the test lets it go.
            let _ = wait.lock().unwrap().recv();
            told.store(true, Ordering::Release);
            return (200, tokens_for(ADA, "Ada", "rotated-refresh-token"));
        }
        (200, tokens_for(ADA, "Ada Lumen", "refresh-token-1"))
    });
    let rig = Rig::new(&server);
    let account = signed_in(&rig);
    let asked = server.asked();
    // The check is on its way to Microsoft; the app's coroutine is cancelled.
    drop_when(rig.core.permission_state(account, Permission::Tasks), || server.asked() > asked);
    block_on(rig.core.remove_account(account)).unwrap();
    assert_eq!(rig.secret("refresh:ada@lumen.example|graph"), None);
    // Microsoft's renewed sign-in arrives after the removal.
    answer.send(()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !answered.load(Ordering::Acquire) {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(rig.secret("refresh:ada@lumen.example|graph"), None, "the removed account's sign-in came back");
    assert_eq!(rig.secrets_kept(), 0);
}

#[test]
fn an_older_checks_renewal_never_replaces_a_newer_sign_in() {
    let point = |rig: &Rig, s: &TokenServer| {
        *rig.core.signins.server.lock().unwrap() =
            Some((format!("http://127.0.0.1:{0}/authorize", s.port), format!("http://127.0.0.1:{0}/token", s.port)));
    };
    let (answer, wait) = std::sync::mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    // The check's Microsoft, which holds its answer until the test lets it go.
    let holding = TokenServer::start(move |_| {
        let _ = wait.lock().unwrap().recv();
        (200, tokens_for(ADA, "Ada", "rotated-from-the-old-one"))
    });
    let rig = Rig::new(&TokenServer::start(|_| (200, tokens_for(ADA, "Ada Lumen", "first-sign-in"))));
    let account = signed_in(&rig);
    point(&rig, &holding);
    let core = rig.core.clone();
    let check = std::thread::spawn(move || block_on(core.permission_state(account, Permission::Tasks)));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while holding.asked() == 0 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // The owner signs the account in again while the check's answer is on its way.
    let newer = TokenServer::start(|_| (200, tokens_for(ADA, "Ada Lumen", "newer-sign-in")));
    point(&rig, &newer);
    assert_eq!(signed_in(&rig), account);
    assert_eq!(rig.secret("refresh:ada@lumen.example|graph").as_deref(), Some("newer-sign-in"));
    answer.send(()).unwrap();
    check.join().unwrap().unwrap();
    assert_eq!(rig.secret("refresh:ada@lumen.example|graph").as_deref(), Some("newer-sign-in"), "an older answer replaced a newer sign-in");
}
