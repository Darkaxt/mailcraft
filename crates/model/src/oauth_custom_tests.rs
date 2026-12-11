// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Signing in with an own identity provider: the settings, how they are written and read, and
//! what is refused.

use crate::oauth::scopes;
use crate::{OAuth, OAuthProvider, SaslChoice};

fn own() -> OAuth {
    OAuth {
        provider: OAuthProvider::Custom,
        client_id: "mailcraft".into(),
        issuer: "https://id.example.org/realms/mail".into(),
        authorize: "https://id.example.org/realms/mail/protocol/openid-connect/auth".into(),
        token: "https://id.example.org/realms/mail/protocol/openid-connect/token".into(),
        revoke: "https://id.example.org/realms/mail/protocol/openid-connect/revoke".into(),
        scopes: "mail".into(),
        mechanism: SaslChoice::OAuthBearer,
        redirect_port: Some(53_682),
        has_secret: true,
        ..OAuth::default()
    }
}

#[test]
fn the_settings_go_round_and_come_back() {
    let oauth = own();
    let text = serde_json::to_string(&oauth).unwrap();
    assert_eq!(serde_json::from_str::<OAuth>(&text).unwrap(), oauth);
    assert!(
        text.contains("\"provider\":\"custom\"") && text.contains("\"mechanism\":\"oauthbearer\"") && text.contains("\"hasSecret\":true"),
        "{text}"
    );
    // A secret is never part of the settings: only that there is one.
    assert!(!text.to_ascii_lowercase().contains("secret\":\""), "{text}");
}

#[test]
fn a_file_from_before_reads_as_it_did() {
    let old: OAuth = serde_json::from_str(r#"{"provider":"google","clientId":"abc"}"#).unwrap();
    assert_eq!((old.provider, old.client_id.as_str(), old.issuer.as_str(), old.mechanism), (OAuthProvider::Google, "abc", "", SaslChoice::Auto));
    // Nothing new is written for an account that has none of it.
    assert_eq!(serde_json::to_string(&old).unwrap(), r#"{"provider":"google","clientId":"abc"}"#);
    // Nothing said is Microsoft, as ever.
    assert_eq!(serde_json::from_str::<OAuth>("{}").unwrap().provider, OAuthProvider::Microsoft);
}

#[test]
fn a_provider_this_version_doesnt_know_is_never_microsoft() {
    for provider in [r#""carrierPigeon""#, "7", "null", r#"{"x":1}"#, r#""Microsoft365x""#] {
        let oauth: OAuth = serde_json::from_str(&format!(r#"{{"provider":{provider}}}"#)).unwrap();
        assert_eq!(oauth.provider, OAuthProvider::Custom, "{provider}");
        // With no addresses, it can't sign in anywhere.
        assert!(oauth.ready().is_err());
    }
    for (word, provider) in [("microsoft", OAuthProvider::Microsoft), ("google", OAuthProvider::Google), ("custom", OAuthProvider::Custom)] {
        assert_eq!(serde_json::from_str::<OAuth>(&format!(r#"{{"provider":"{word}"}}"#)).unwrap().provider, provider);
    }
    // A new value that can't be read doesn't stop the rest being read.
    let odd: OAuth = serde_json::from_str(r#"{"provider":"custom","clientId":"c","mechanism":"carrier","redirectPort":-4,"issuer":7}"#).unwrap();
    assert_eq!((odd.client_id.as_str(), odd.mechanism, odd.redirect_port, odd.issuer.as_str()), ("c", SaslChoice::Auto, None, ""));
}

#[test]
fn the_binding_changes_with_every_value_a_remembered_sign_in_belongs_to() {
    let base = own().binding();
    for changed in [
        OAuth { issuer: "https://id2.example.org".into(), ..own() },
        OAuth { token: "https://id.example.org/other".into(), ..own() },
        OAuth { client_id: "other".into(), ..own() },
        // Where the refresh token goes when the account is removed.
        OAuth { revoke: "https://elsewhere.example.org/revoke".into(), ..own() },
        OAuth { provider: OAuthProvider::Microsoft, ..OAuth::default() },
    ] {
        assert_ne!(changed.binding(), base, "{changed:?}");
    }
    // Microsoft's and Google's stay what they were: their remembered sign-ins are found as before.
    let microsoft = OAuth { provider: OAuthProvider::Microsoft, ..OAuth::default() }.binding();
    assert_eq!(microsoft.matches('|').count(), 3, "{microsoft}");
    // Not with the ones it doesn't.
    assert_eq!(OAuth { scopes: String::new(), mechanism: SaslChoice::XOAuth2, redirect_port: None, ..own() }.binding(), base);
}
