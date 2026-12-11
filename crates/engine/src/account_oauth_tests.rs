// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An account that signs in with an own identity provider, through the account commands: what is
//! taken, what is refused, and that Microsoft's and Google's built-in values stay theirs.

use mailcraft_model::{OAuthProvider, SaslChoice};
use serde_json::{Value, json};

use crate::Session;

const ISSUER: &str = "https://id.example.org/realms/mail";

fn own(extra: Value) -> Value {
    let mut v = json!({
        "email": "alice@example.org",
        "username": "alice",
        "incoming": {"host": "mail.example.org", "port": 993},
        "outgoing": {"host": "mail.example.org", "port": 465},
        "auth": "oauth2",
        "provider": "custom",
        "clientId": "mailcraft",
        "issuer": ISSUER,
        "authorizeUrl": format!("{ISSUER}/protocol/openid-connect/auth"),
        "tokenUrl": format!("{ISSUER}/protocol/openid-connect/token"),
    });
    if let (Some(v), Value::Object(extra)) = (v.as_object_mut(), extra) {
        v.extend(extra);
    }
    v
}

fn add(s: &mut Session, v: &Value) -> u64 {
    s.run("account.add", v).unwrap()["id"].as_u64().unwrap()
}

#[test]
fn an_imap_account_is_set_up_with_its_own_identity_provider() {
    let mut s = Session::empty();
    let id = add(&mut s, &own(json!({"scopes": "mail", "mechanism": "oauthbearer", "redirectPort": 53682})));
    let a = s.mailbox.account(id).unwrap();
    let oauth = a.oauth.as_ref().unwrap();
    assert_eq!((oauth.provider, oauth.client_id.as_str(), oauth.issuer.as_str()), (OAuthProvider::Custom, "mailcraft", ISSUER));
    assert_eq!((oauth.mechanism, oauth.redirect_port, oauth.scopes.as_str()), (SaslChoice::OAuthBearer, Some(53_682), "mail"));
    assert!(oauth.ready().is_ok());
    // account.list says how it signs in, and nothing secret.
    let listed = s.run("account.list", &json!({})).unwrap();
    let shown = listed.to_string();
    assert!(shown.contains("\"provider\":\"custom\"") && shown.contains(ISSUER), "{shown}");
    assert!(!shown.to_ascii_lowercase().contains("secret\":\""), "{shown}");
}

#[test]
fn what_cant_be_used_is_refused() {
    let mut s = Session::empty();
    for extra in [
        json!({"clientId": ""}),
        json!({"clientId": "has space"}),
        json!({"clientId": "x".repeat(201)}),
        json!({"tokenUrl": "http://id.example.org/token"}),
        json!({"authorizeUrl": "https://user:pw@id.example.org/auth"}),
        json!({"issuer": "https://id.example.org/?x"}),
        json!({"scopes": "a\"b"}),
        json!({"mechanism": "plain"}),
        json!({"mechanism": 3}),
        json!({"redirectPort": 0}),
        json!({"redirectPort": 70000}),
        json!({"tokenUrl": 5}),
        json!({"clientSecret": "s3cret"}),
    ] {
        let error = s.run("account.add", &own(extra.clone())).unwrap_err().to_string();
        assert!(!error.contains("s3cret"), "{error}");
        assert!(s.mailbox.accounts.iter().all(|a| !a.signs_in_with_own_provider()), "{extra}");
    }
    // Only an account with IMAP and SMTP servers.
    let no_servers = own(json!({"incoming": null, "outgoing": null}));
    assert!(s.run("account.add", &no_servers).is_err());
    // (A JMAP account has no such sign-in: the settings go with the servers.)
    let jmap = own(json!({"kind": "jmap", "jmap": {"session": "https://jmap.example.org/session"}}));
    let id = add(&mut s, &jmap);
    assert!(s.mailbox.account(id).unwrap().oauth.is_none());
}

/// A client secret is kept under the settings it is for: when they change it is no longer found,
/// and the account stops saying one is kept, unless the change comes with one (#1844 review).
#[test]
fn a_kept_client_secret_follows_the_settings_it_is_for() {
    let mut s = Session::empty();
    let kept = |s: &Session, id: u64| s.mailbox.account(id).unwrap().oauth.as_ref().unwrap().has_secret;
    let id = add(&mut s, &own(json!({"hasSecret": true})));
    s.run("account.edit", &json!({"id": id, "displayName": "Alice", "mechanism": "xoauth2"})).unwrap();
    assert!(kept(&s, id), "a change that leaves the settings it is for keeps it");
    s.run("account.edit", &json!({"id": id, "revokeUrl": format!("{ISSUER}/revoke-elsewhere")})).unwrap();
    assert!(!kept(&s, id), "another revocation address");
    s.run("account.edit", &json!({"id": id, "hasSecret": true})).unwrap();
    s.run("account.edit", &json!({"id": id, "issuer": "https://other.example.org/realms/mail"})).unwrap();
    assert!(!kept(&s, id), "another issuer");
    // A change that comes with a secret for the new settings keeps saying so.
    s.run("account.edit", &json!({"id": id, "hasSecret": true})).unwrap();
    s.run("account.edit", &json!({"id": id, "tokenUrl": format!("{ISSUER}/token2"), "hasSecret": true})).unwrap();
    assert!(kept(&s, id));
    // The address and the mail servers are among what it is kept under too: the window deletes it
    // when one of them changes, whoever changed it (#1844 review).
    s.run("account.edit", &json!({"id": id, "incoming": {"host": "imap.example.org", "port": 993}})).unwrap();
    assert!(!kept(&s, id), "another incoming server");
    s.run("account.edit", &json!({"id": id, "hasSecret": true})).unwrap();
    s.run("account.edit", &json!({"id": id, "outgoing": {"host": "mail.example.org", "port": 587}})).unwrap();
    assert!(!kept(&s, id), "another outgoing port");
    s.run("account.edit", &json!({"id": id, "hasSecret": true})).unwrap();
    s.run("account.edit", &json!({"id": id, "email": "alice.other@example.org"})).unwrap();
    assert!(!kept(&s, id), "another address");
    // Only what is kept under counts: the same address in other letters, or the same server
    // again, keeps it.
    s.run("account.edit", &json!({"id": id, "hasSecret": true})).unwrap();
    s.run("account.edit", &json!({"id": id, "email": "Alice.Other@example.org", "incoming": {"host": "IMAP.example.org", "port": 993}})).unwrap();
    assert!(kept(&s, id), "the same address and server");
}

/// An own identity provider's token never goes to Microsoft's or Google's mail servers, so an
/// account that would send it there is refused when it is set up or edited, whichever server it
/// is and whichever cloud (#1844 review).
#[test]
fn an_own_provider_is_refused_with_microsofts_or_googles_mail_servers() {
    let mut s = Session::empty();
    let before = s.mailbox.accounts.len();
    for (incoming, outgoing) in [
        ("outlook.office365.com", "mail.example.org"),
        ("mail.example.org", "smtp.office365.com"),
        ("imap.gmail.com", "smtp.gmail.com"),
        ("outlook.office365.us", "outlook.office365.us"),
        ("IMAP.GMAIL.COM.", "mail.example.org"),
    ] {
        let v = own(json!({"incoming": {"host": incoming, "port": 993}, "outgoing": {"host": outgoing, "port": 465}}));
        let error = s.run("account.add", &v).unwrap_err().to_string();
        assert!(error.contains("own identity provider"), "{incoming} {outgoing}: {error}");
        assert_eq!(s.mailbox.accounts.len(), before, "{incoming} {outgoing}");
    }
    // An own account can't be moved onto them either, and is left as it was.
    let id = add(&mut s, &own(json!({})));
    assert!(s.run("account.edit", &json!({"id": id, "outgoing": {"host": "smtp.gmail.com", "port": 465}})).is_err());
    let a = s.mailbox.account(id).unwrap();
    assert_eq!(a.outgoing.as_ref().map(|o| o.host.as_str()), Some("mail.example.org"));
    // A Microsoft account on Microsoft's servers keeps its own sign-in.
    let ms =
        add(&mut s, &json!({"email": "noor@example.org", "incoming": {"host": "outlook.office365.com"}, "auth": "oauth2", "provider": "microsoft"}));
    assert_eq!(s.mailbox.account(ms).unwrap().oauth.as_ref().unwrap().provider, OAuthProvider::Microsoft);
}

/// A long address the sign-in goes to is never shortened in its host: two that differ only at the
/// end of the domain are told apart, the path alone is shortened, and a short one is said whole
/// (#1844 review).
#[test]
fn an_agent_is_always_shown_the_whole_host_a_sign_in_goes_to() {
    let mut s = Session::empty();
    let id = add(&mut s, &own(json!({})));
    let host = format!("id.{}example.", "very-long-subdomain.".repeat(5));
    let path = format!("/realms/{}/protocol/openid-connect/token", "p".repeat(90));
    for suffix in ["org", "net"] {
        let token = format!("https://{host}{suffix}:8443{path}");
        let said = crate::agent::describe(&s, "account.edit", &json!({"id": id, "tokenUrl": token}));
        assert!(said.contains(&format!("https://{host}{suffix}:8443/realms/")), "{said}");
        assert!(said.contains("openid-connect/token") && !said.contains(&path), "the path is shortened: {said}");
    }
    let short = format!("{ISSUER}/token-elsewhere");
    let said = crate::agent::describe(&s, "account.edit", &json!({"id": id, "tokenUrl": short}));
    assert!(said.contains(&short), "{said}");
}
