// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Finding an identity provider's addresses from its issuer, against synthetic documents.

use mailcraft_model::ClientAuth;

use super::discovery::{addresses, may_redirect, read};
use crate::NetError;

const ISSUER: &str = "https://id.example.org/realms/mail";

/// What a Keycloak-shaped provider says of itself.
fn keycloak(issuer: &str) -> String {
    serde_json::json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/protocol/openid-connect/auth"),
        "token_endpoint": format!("{issuer}/protocol/openid-connect/token"),
        "revocation_endpoint": format!("{issuer}/protocol/openid-connect/revoke"),
        "userinfo_endpoint": format!("{issuer}/protocol/openid-connect/userinfo"),
        "jwks_uri": format!("{issuer}/protocol/openid-connect/certs"),
        "grant_types_supported": ["authorization_code", "refresh_token", "password"],
        "code_challenge_methods_supported": ["plain", "S256"],
        "scopes_supported": ["openid", "email", "profile", "offline_access"],
        "token_endpoint_auth_methods_supported": ["private_key_jwt", "client_secret_basic", "client_secret_post"],
    })
    .to_string()
}

fn error(result: Result<super::discovery::Discovered, NetError>) -> String {
    match result {
        Err(NetError::Config(why)) => why.to_string(),
        other => panic!("expected the description to be refused, got {other:?}"),
    }
}

#[test]
fn a_keycloak_shaped_description_gives_the_addresses() {
    let found = read(ISSUER, keycloak(ISSUER).as_bytes()).unwrap();
    assert_eq!(found.authorize, format!("{ISSUER}/protocol/openid-connect/auth"));
    assert_eq!(found.token, format!("{ISSUER}/protocol/openid-connect/token"));
    assert_eq!(found.revoke, format!("{ISSUER}/protocol/openid-connect/revoke"));
    assert!(found.outside.is_empty() && !found.lacks_offline_access());
    // It lists both: the header, which every provider takes (RFC 6749 §2.3.1).
    assert_eq!(found.client_auth, ClientAuth::Basic);
    assert!(!found.issuer_in_response);
}

#[test]
fn a_description_naming_another_issuer_is_refused() {
    for typed in [
        "https://id.example.org/realms/other",
        "https://id.example.org/realms/mail/",
        "https://ID.example.org/realms/mail",
        " https://evil.example/realms/mail",
    ] {
        let why = error(read(typed, keycloak(ISSUER).as_bytes()));
        assert!(why.contains("another issuer"), "{typed}: {why}");
        // The refusal names the issuer the description gives (#1844 real-server test).
        assert!(why.contains(ISSUER), "{typed}: {why}");
    }
}

/// Before the owner has agreed to anything, a provider on the network never sends discovery on to
/// this computer, a private network or plain `http`; an issuer on this computer (a test's) may
/// (#1844 review).
#[test]
fn a_redirect_from_the_network_to_this_computer_a_private_network_or_http_is_not_followed() {
    let url = |text: &str| crate::http::Url::parse(text).unwrap();
    let from = url("https://id.example.org/.well-known/openid-configuration");
    for next in [
        "https://127.0.0.1/x",
        "https://localhost:8443/x",
        "https://[::1]/x",
        "http://127.0.0.1:8080/x",
        "https://10.1.2.3/x",
        "https://192.168.1.10/x",
        "https://169.254.169.254/latest/meta-data",
    ] {
        assert!(!may_redirect(&from, &url(next)), "{next}");
    }
    assert!(may_redirect(&from, &url("https://login.example.net/.well-known/openid-configuration")));
    let local = url("http://127.0.0.1:9000/realms/mail");
    assert!(may_redirect(&local, &url("http://localhost:9001/x")) && may_redirect(&local, &url("https://id.example.org/x")));
}

/// A provider on the network can't point its sign-in, token or revocation address at this computer
/// or a private network (by an address written as one); one that is there itself may (#1844
/// review).
#[test]
fn a_description_from_the_network_never_points_at_this_computer_or_a_private_network() {
    let issuer = "https://id.example.org/realms/mail";
    let doc = |authorize: &str, token: &str, revoke: &str| {
        serde_json::json!({
            "issuer": issuer,
            "authorization_endpoint": authorize,
            "token_endpoint": token,
            "revocation_endpoint": revoke,
        })
        .to_string()
    };
    let good = format!("{issuer}/auth");
    for inside in [
        "https://127.0.0.1/token",
        "https://localhost:8443/token",
        "https://[::1]/token",
        "https://10.1.2.3/token",
        "https://192.168.1.10/token",
        "https://[fd00::1]/token",
        "https://169.254.169.254/token",
    ] {
        for body in [doc(inside, &good, ""), doc(&good, inside, ""), doc(&good, &good, inside)] {
            let error = read(issuer, body.as_bytes()).unwrap_err();
            assert!(format!("{error}").contains("private network"), "{inside}: {error}");
        }
    }
    assert!(read(issuer, doc(&good, &format!("{issuer}/token"), "").as_bytes()).is_ok());
    // An issuer on a private network itself: its addresses there are its own.
    let local = "https://10.1.2.3/realms/mail";
    let body = serde_json::json!({"issuer": local, "authorization_endpoint": format!("{local}/auth"), "token_endpoint": "https://10.1.2.4/token"})
        .to_string();
    assert!(read(local, body.as_bytes()).is_ok());
}
