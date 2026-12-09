// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Synthetic metadata and D-Bus services: no session accounts or provider credentials.

use super::*;
use zbus::zvariant::{OwnedObjectPath, Str};

fn string(value: &str) -> OwnedValue {
    OwnedValue::from(Str::from(value))
}

fn fixture(provider: &str, email: &str) -> zbus::fdo::ManagedObjects {
    let account = HashMap::from([
        ("ProviderType".into(), string(provider)),
        ("ProviderName".into(), string("Example provider")),
        ("MailDisabled".into(), OwnedValue::from(false)),
    ]);
    let mail = HashMap::from([("EmailAddress".into(), string(email)), ("Name".into(), string("Example Owner"))]);
    HashMap::from([(
        OwnedObjectPath::try_from("/org/gnome/OnlineAccounts/Accounts/account_1").unwrap(),
        HashMap::from([(ACCOUNT.try_into().unwrap(), account), (MAIL.try_into().unwrap(), mail)]),
    )])
}

#[test]
fn hostile_or_missing_addresses_never_reach_setup() {
    for email in [
        "",
        "not-an-address",
        "@example.org",
        "owner@@example.org",
        "owner@example.org\n",
        "own\u{202e}er@example.org",
        "a b@example.org",
        &format!("{}@example.org", "x".repeat(255)),
    ] {
        assert!(parse(fixture("google", email)).unwrap().is_empty(), "{email:?}");
    }
}

/// Run with dbus-run-session and MAILCRAFT_TEST_PRIVATE_BUS=1; never touches a user's session.
#[test]
#[ignore = "requires an isolated D-Bus session (see docs/gnome-accounts.md)"]
fn private_bus_discovery_reads_only_public_metadata() {
    assert_eq!(std::env::var("MAILCRAFT_TEST_PRIVATE_BUS").as_deref(), Ok("1"));
    let _lock = PRIVATE_BUS.lock().unwrap();
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let _server = serve_metadata(
        LinkedFixture { oauth: true, enabled: std::sync::Arc::new(AtomicBool::new(true)) },
        calls.clone(),
        std::sync::Arc::new(AtomicBool::new(true)),
        Default::default(),
        "synthetic-mail-token",
    );
    assert!(available());
    let accounts = discover().unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].email, "owner@example.org");
    assert!(accounts[0].linked.is_none(), "OAuth is offered only for separate setup");
    assert!(calls.lock().unwrap().is_empty(), "discovery never reads OAuth registration or credentials");
}

fn linked_fixture(provider: &str, oauth: bool) -> zbus::fdo::ManagedObjects {
    let mut objects = fixture(provider, "owner@example.org");
    for interfaces in objects.values_mut() {
        interfaces.get_mut(ACCOUNT).unwrap().insert("Id".into(), string("account_1"));
        let mail = interfaces.get_mut(MAIL).unwrap();
        for key in ["ImapSupported", "SmtpSupported", "ImapUseSsl", "SmtpUseTls", "SmtpUseAuth"] {
            mail.insert(key.into(), OwnedValue::from(true));
        }
        mail.insert(
            "ImapHost".into(),
            string(if provider == "windows_live" {
                "outlook.office365.com"
            } else if oauth {
                "imap.gmail.com"
            } else {
                "imap.example.org:993"
            }),
        );
        mail.insert(
            "SmtpHost".into(),
            string(if provider == "windows_live" {
                "smtp-mail.outlook.com"
            } else if oauth {
                "smtp.gmail.com"
            } else {
                "smtp.example.org:587"
            }),
        );
        mail.insert("ImapUserName".into(), string("incoming@example.org"));
        mail.insert("SmtpUserName".into(), string("outgoing@example.org"));
        mail.insert(if oauth { "SmtpAuthXoauth2" } else { "SmtpAuthPlain" }.into(), OwnedValue::from(true));
        interfaces.insert(if oauth { OAUTH } else { PASSWORD }.try_into().unwrap(), HashMap::new());
    }
    objects
}

#[test]
fn linked_configuration_requires_secure_password_based_mail() {
    for (provider, oauth, supported) in [
        ("google", true, false),
        ("windows_live", true, false),
        ("ms_graph", true, false),
        ("unknown", true, false),
        ("exchange", false, false),
        ("imap_smtp", false, true),
    ] {
        let accounts = parse(linked_fixture(provider, oauth)).unwrap();
        assert_eq!(accounts[0].linked.is_some(), supported, "{provider}");
    }
    for key in ["ImapSupported", "SmtpSupported", "ImapUseSsl", "SmtpUseTls", "SmtpUseAuth", "SmtpAuthPlain"] {
        let mut objects = linked_fixture("imap_smtp", false);
        for interfaces in objects.values_mut() {
            interfaces.get_mut(MAIL).unwrap().insert(key.into(), OwnedValue::from(false));
        }
        assert!(parse(objects).unwrap()[0].linked.is_none(), "{key}");
    }
    for key in ["ImapAcceptSslErrors", "SmtpAcceptSslErrors"] {
        let mut objects = linked_fixture("imap_smtp", false);
        for interfaces in objects.values_mut() {
            interfaces.get_mut(MAIL).unwrap().insert(key.into(), OwnedValue::from(true));
        }
        assert!(parse(objects).unwrap()[0].linked.is_none());
    }
    for host in ["imap.example.org:bad", "https://imap.example.org", "imap.example.org:0"] {
        let mut objects = linked_fixture("imap_smtp", false);
        for interfaces in objects.values_mut() {
            interfaces.get_mut(MAIL).unwrap().insert("ImapHost".into(), string(host));
        }
        assert!(parse(objects).unwrap()[0].linked.is_none(), "{host}");
    }
}

struct LinkedFixture {
    oauth: bool,
    enabled: std::sync::Arc<AtomicBool>,
}
impl LinkedFixture {
    fn objects(&self) -> zbus::fdo::ManagedObjects {
        let mut objects = linked_fixture(if self.oauth { "google" } else { "imap_smtp" }, self.oauth);
        if !self.enabled.load(Ordering::Relaxed) {
            for interfaces in objects.values_mut() {
                interfaces.get_mut(ACCOUNT).unwrap().insert("MailDisabled".into(), OwnedValue::from(true));
            }
        }
        objects
    }
}
struct Credentials {
    metadata: LinkedFixture,
    calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    allowed: std::sync::Arc<AtomicBool>,
}
#[zbus::interface(name = "org.gnome.OnlineAccounts.Account")]
impl Credentials {
    #[zbus(property)]
    fn id(&self) -> &str {
        "account_1"
    }
    #[zbus(property)]
    fn provider_type(&self) -> &str {
        if self.metadata.oauth { "google" } else { "imap_smtp" }
    }
    #[zbus(property)]
    fn provider_name(&self) -> &str {
        "Example provider"
    }
    #[zbus(property)]
    fn mail_disabled(&self) -> bool {
        !self.metadata.enabled.load(Ordering::Relaxed)
    }
    fn ensure_credentials(&self) -> zbus::fdo::Result<i32> {
        self.calls.lock().unwrap().push("ensure".into());
        if self.allowed.load(Ordering::Relaxed) { Ok(3600) } else { Err(zbus::fdo::Error::Failed("synthetic-private-error".into())) }
    }
}
struct Passwords {
    smtp_state: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}
#[zbus::interface(name = "org.gnome.OnlineAccounts.PasswordBased")]
impl Passwords {
    fn get_password(&self, id: &str) -> zbus::fdo::Result<String> {
        self.calls.lock().unwrap().push(id.into());
        if id == "smtp-password" {
            match self.smtp_state.load(Ordering::Relaxed) {
                1 => return Err(zbus::fdo::Error::Failed("synthetic-private-error".into())),
                2 => return Ok(String::new()),
                3 => return Ok("x".repeat(65_537)),
                _ => {}
            }
        }
        Ok(format!("synthetic-{id}"))
    }
}
struct AccessToken {
    token: &'static str,
    calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}
#[zbus::interface(name = "org.gnome.OnlineAccounts.OAuth2Based")]
impl AccessToken {
    #[zbus(property)]
    fn client_id(&self) -> &str {
        self.calls.lock().unwrap().push("client-id".into());
        "synthetic-client"
    }
    #[zbus(property)]
    fn client_secret(&self) -> &str {
        self.calls.lock().unwrap().push("client-secret".into());
        "synthetic-registration-secret"
    }
    fn get_access_token(&self) -> (String, i32) {
        self.calls.lock().unwrap().push("token".into());
        (self.token.into(), 3600)
    }
}

struct MailMetadata {
    properties: Properties,
}
#[zbus::interface(name = "org.gnome.OnlineAccounts.Mail")]
impl MailMetadata {
    #[zbus(property, name = "EmailAddress")]
    fn email_address(&self) -> String {
        text(&self.properties, "EmailAddress").unwrap_or_default().to_string()
    }
    #[zbus(property, name = "Name")]
    fn name(&self) -> String {
        text(&self.properties, "Name").unwrap_or_default().to_string()
    }
    #[zbus(property, name = "ImapHost")]
    fn imap_host(&self) -> String {
        text(&self.properties, "ImapHost").unwrap_or_default().to_string()
    }
    #[zbus(property, name = "SmtpHost")]
    fn smtp_host(&self) -> String {
        text(&self.properties, "SmtpHost").unwrap_or_default().to_string()
    }
    #[zbus(property, name = "ImapUserName")]
    fn imap_user_name(&self) -> String {
        text(&self.properties, "ImapUserName").unwrap_or_default().to_string()
    }
    #[zbus(property, name = "SmtpUserName")]
    fn smtp_user_name(&self) -> String {
        text(&self.properties, "SmtpUserName").unwrap_or_default().to_string()
    }
    #[zbus(property, name = "ImapSupported")]
    fn imap_supported(&self) -> bool {
        flag(&self.properties, "ImapSupported")
    }
    #[zbus(property, name = "ImapUseSsl")]
    fn imap_use_ssl(&self) -> bool {
        flag(&self.properties, "ImapUseSsl")
    }
    #[zbus(property, name = "ImapUseTls")]
    fn imap_use_tls(&self) -> bool {
        flag(&self.properties, "ImapUseTls")
    }
    #[zbus(property, name = "ImapAcceptSslErrors")]
    fn imap_accept_ssl_errors(&self) -> bool {
        flag(&self.properties, "ImapAcceptSslErrors")
    }
    #[zbus(property, name = "SmtpSupported")]
    fn smtp_supported(&self) -> bool {
        flag(&self.properties, "SmtpSupported")
    }
    #[zbus(property, name = "SmtpUseSsl")]
    fn smtp_use_ssl(&self) -> bool {
        flag(&self.properties, "SmtpUseSsl")
    }
    #[zbus(property, name = "SmtpUseTls")]
    fn smtp_use_tls(&self) -> bool {
        flag(&self.properties, "SmtpUseTls")
    }
    #[zbus(property, name = "SmtpAcceptSslErrors")]
    fn smtp_accept_ssl_errors(&self) -> bool {
        flag(&self.properties, "SmtpAcceptSslErrors")
    }
    #[zbus(property, name = "SmtpUseAuth")]
    fn smtp_use_auth(&self) -> bool {
        flag(&self.properties, "SmtpUseAuth")
    }
    #[zbus(property, name = "SmtpAuthPlain")]
    fn smtp_auth_plain(&self) -> bool {
        flag(&self.properties, "SmtpAuthPlain")
    }
    #[zbus(property, name = "SmtpAuthLogin")]
    fn smtp_auth_login(&self) -> bool {
        flag(&self.properties, "SmtpAuthLogin")
    }
    #[zbus(property, name = "SmtpAuthXoauth2")]
    fn smtp_auth_xoauth2(&self) -> bool {
        flag(&self.properties, "SmtpAuthXoauth2")
    }
}

fn serve_metadata(
    metadata: LinkedFixture,
    calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    allowed: std::sync::Arc<AtomicBool>,
    smtp_state: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    token: &'static str,
) -> zbus::blocking::Connection {
    let oauth = metadata.oauth;
    let properties = metadata.objects().into_values().next().unwrap().remove(MAIL).unwrap();
    let path = "/org/gnome/OnlineAccounts/Accounts/account_1";
    let builder = zbus::blocking::connection::Builder::session()
        .unwrap()
        .name(SERVICE)
        .unwrap()
        .serve_at(path, Credentials { metadata, calls: calls.clone(), allowed })
        .unwrap()
        .serve_at(path, MailMetadata { properties })
        .unwrap();
    let builder = if oauth {
        builder.serve_at(path, AccessToken { token, calls }).unwrap()
    } else {
        builder.serve_at(path, Passwords { calls, smtp_state }).unwrap()
    };
    builder.build().unwrap()
}

static PRIVATE_BUS: std::sync::Mutex<()> = std::sync::Mutex::new(());
