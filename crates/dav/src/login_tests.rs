// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Digest sign-in (#3373): the examples of the RFCs, what is answered and what isn't.
use proptest::prelude::*;

use super::*;

const BAIKAL: &str = "Digest realm=\"BaikalDAV\",qop=\"auth\",nonce=\"5f1e\",opaque=\"df58\"";

fn origin() -> Origin {
    Origin::parse("https://dav.example.org").unwrap()
}

fn asks(values: &[&str]) -> HttpResponse {
    values.iter().fold(HttpResponse::new(401, Vec::new()), |r, v| r.with_field("WWW-Authenticate", v))
}

fn login(user: &str, password: &str, cnonce: &str) -> Login {
    Login { cnonce: cnonce.into(), ..Login::new(user, password, [0; 16]).unwrap() }
}

fn sent(auth: &Auth, method: Method, target: &str) -> String {
    auth.value(method, target).expose().to_owned()
}

#[test]
fn the_examples_of_the_rfcs_come_out() {
    // RFC 2617 §3.5, then RFC 7616 §3.9.1, whose server offers SHA-256 first.
    let old = "Digest realm=\"testrealm@host.com\", qop=\"auth,auth-int\", nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", opaque=\"5ccc069c403ebaf9f0171e9517f40e41\"";
    let auth = login("Mufasa", "Circle Of Life", "0a4f113b").answer(&asks(&[old]), &origin()).unwrap();
    assert_eq!(
        sent(&auth, Method::Get, "/dir/index.html"),
        "Digest username=\"Mufasa\", realm=\"testrealm@host.com\", nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", uri=\"/dir/index.html\", \
         response=\"6629fae49393a05397450978507c4ef1\", qop=auth, nc=00000001, cnonce=\"0a4f113b\", opaque=\"5ccc069c403ebaf9f0171e9517f40e41\""
    );
    let rest = "nonce=\"7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v\", opaque=\"FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS\"";
    let new = |algorithm: &str| format!("Digest realm=\"http-auth@example.org\", qop=\"auth, auth-int\", algorithm={algorithm}, {rest}");
    let auth = login("Mufasa", "Circle of Life", "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ");
    let auth = auth.answer(&asks(&[&new("SHA-256"), &new("MD5")]), &origin()).unwrap();
    let value = sent(&auth, Method::Get, "/dir/index.html");
    assert!(value.contains("response=\"8ca523f5e9506fed4657c9700eebdbec\"") && value.ends_with("algorithm=MD5"), "{value}");
}

#[test]
fn a_nonce_that_is_too_old_is_replaced_and_a_refused_password_is_not_sent_again() {
    let auth = login("ada", "pw", "c").answer(&asks(&[BAIKAL]), &origin()).unwrap();
    sent(&auth, Method::Get, "/");
    let again = |more: &str| auth.renewed(&asks(&[&format!("Digest qop=\"auth\", {more}")]));
    let new = again("realm=\"BaikalDAV\", nonce=\"new\", stale=TRUE").unwrap();
    let value = sent(&new, Method::Get, "/");
    assert!(value.contains("nonce=\"new\"") && value.contains("nc=00000001"), "{value}");
    for refused in [
        "realm=\"BaikalDAV\", nonce=\"new\"",
        "realm=\"BaikalDAV\", nonce=\"new\", stale=false",
        "realm=\"BaikalDAV\", nonce=\"5f1e\", stale=true",
        "realm=\"Another\", nonce=\"new\", stale=true",
        "realm=\"BaikalDAV\", nonce=\"n\u{fffd}w\", stale=true",
    ] {
        assert!(again(refused).is_none(), "{refused}");
        let response = asks(&[&format!("Digest qop=\"auth\", {refused}")]);
        assert_eq!(auth.too_old(&response), refused.ends_with("stale=true"), "{refused}");
    }
    // Another challenge before the one that replaces it hides nothing.
    let two = "Digest realm=\"Another\", nonce=\"a\", qop=\"auth\", Digest realm=\"BaikalDAV\", nonce=\"new\", qop=\"auth\", stale=true";
    assert!(sent(&auth.renewed(&asks(&[two])).unwrap(), Method::Get, "/").contains("nonce=\"new\""));
    let basic: Auth = Secret::basic("ada", "pw").unwrap().into();
    assert!(basic.renewed(&asks(&["Digest realm=\"x\", nonce=\"n\", qop=\"auth\", stale=true"])).is_none());
}

#[test]
fn nothing_of_it_is_shown() {
    let login = login("ada", "pw", "c");
    let auth = login.answer(&asks(&[BAIKAL]), &origin());
    assert_eq!(format!("{login:?} {auth:?}"), "Login(<redacted>) Some(Auth(<redacted>))");
}

proptest! {
    #[test]
    fn any_challenge_is_read_without_a_panic(value in "(Digest |Basic |realm=|nonce=|qop=auth|[ ,=\"\\\\a-zé\t]){0,40}", target in ".{0,40}") {
        if let Some(auth) = login("é", "ü", "c").answer(&asks(&[&value]), &origin()) {
            prop_assert!(!sent(&auth, Method::Get, &target).chars().any(char::is_control));
            let _ = auth.renewed(&asks(&[&value]));
        }
    }
}
