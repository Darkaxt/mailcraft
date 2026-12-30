// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An own identity provider is never Microsoft's, Google's, Yahoo's or AOL's sign-in (#3074).

use crate::{OAuth, OAuthProvider};

/// Each provider's published issuer and endpoints, and other spellings of one of its hosts, with
/// whose the refusal says it is.
const THEIRS: &[(&str, &[&str])] = &[
    (
        "Microsoft's",
        &[
            "https://login.microsoftonline.com/common/v2.0",
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "https://login.microsoftonline.us/common/oauth2/v2.0/token",
            "https://login.microsoftonline.de/common/oauth2/token",
            "https://login.partner.microsoftonline.cn/common/oauth2/v2.0/token",
            "https://login.chinacloudapi.cn/common/oauth2/token",
            "https://login.microsoft.com/common/oauth2/token",
            "https://login-us.microsoftonline.com/common/oauth2/token",
            "https://login.live.com/oauth20_token.srf",
            "https://login.windows.net/common/oauth2/token",
            "https://login.microsoftonline-p.com/common/oauth2/v2.0/authorize",
            "https://login.microsoftonline-p.com/common/oauth2/v2.0/token",
            "https://accounts.accesscontrol.windows.net/common/oauth2/v2.0/token",
            "https://login.sovcloud-identity.fr/common/oauth2/v2.0/token",
            "https://sts.sovcloud-identity.fr/common/oauth2/v2.0/token",
            "https://mtlsauth.sovcloud-identity.fr/common/oauth2/v2.0/token",
            "https://login.sovcloud-identity.de/common/oauth2/v2.0/token",
            "https://login.sovcloud-identity.sg/common/oauth2/v2.0/token",
            "https://sts.chinacloudapi.cn/common/oauth2/token",
            "https://accounts.accesscontrol.chinacloudapi.cn/common/oauth2/v2.0/token",
            "https://login.partner.microsoftonline-p.cn/common/oauth2/v2.0/token",
            "https://mtlsauth.microsoft.com/common/oauth2/v2.0/token",
            "https://login.usgovcloudapi.net/common/oauth2/v2.0/token",
            "https://sts.windows.net/72f988bf-86f1-41af-91ab-2d7cd011db47/",
            "HTTPS://LOGIN.MicrosoftOnline.COM./common/v2.0",
            "https://login.microsoftonline.com:8443/common/v2.0",
            "  https://login.microsoftonline.com  ",
        ],
    ),
    (
        "Google's",
        &[
            "https://accounts.google.com",
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://oauth2.googleapis.com/token",
            "https://oauth2.googleapis.com/revoke",
            "https://www.googleapis.com/oauth2/v4/token",
            "https://content.googleapis.com/oauth2/v4/token",
            "https://oauth2.mtls.googleapis.com/token",
            "https://Accounts.Google.com.:443",
            "https://accounts.google.de/o/oauth2/token",
            "https://accounts.google.cat/o/oauth2/token",
            "https://accounts.google.co.uk/o/oauth2/v2/auth",
            "https://accounts.google.com.au/o/oauth2/revoke",
            "https://sub.accounts.google.fr/o/oauth2/token",
            "https://oauth2.googleapis.cn/token",
            "https://www.googleapis.cn/oauth2/v4/token",
        ],
    ),
    (
        "Yahoo's",
        &[
            "https://api.login.yahoo.com",
            "https://api.login.yahoo.com/oauth2/request_auth",
            "https://api.login.yahoo.com/oauth2/get_token",
            "https://login.yahoo.com",
        ],
    ),
    ("AOL's", &["https://api.login.aol.com", "https://api.login.aol.com/oauth2/get_token", "https://login.aol.com"]),
];

const ADDRESSES: [&str; 4] = ["identity provider (issuer)", "sign-in", "token", "revocation"];

fn with_address(which: usize, address: &str) -> OAuth {
    let mut oauth = OAuth {
        provider: OAuthProvider::Custom,
        client_id: "mailcraft".into(),
        issuer: "https://id.example.org".into(),
        authorize: "https://id.example.org/auth".into(),
        token: "https://id.example.org/token".into(),
        revoke: "https://id.example.org/revoke".into(),
        ..OAuth::default()
    };
    let field = match which {
        0 => &mut oauth.issuer,
        1 => &mut oauth.authorize,
        2 => &mut oauth.token,
        _ => &mut oauth.revoke,
    };
    *field = address.into();
    oauth
}

#[test]
fn each_providers_sign_in_is_refused_in_every_address_alone() {
    for (whose, addresses) in THEIRS {
        for address in *addresses {
            for (which, what) in ADDRESSES.iter().enumerate() {
                let oauth = with_address(which, address);
                for refused in [oauth.check(), oauth.ready()] {
                    let why = refused.expect_err(address).to_string();
                    assert!(why.contains(&format!("the {what} address is {whose}")), "{address} as {what}: {why}");
                }
            }
        }
    }
}

/// #3074's own case, with no issuer and the sign-in and token addresses under two countries' names.
#[test]
fn no_issuer_and_two_countries_names_are_refused() {
    let mut oauth = with_address(1, "https://accounts.google.co.uk/o/oauth2/v2/auth");
    oauth.issuer = String::new();
    oauth.token = "https://accounts.google.de/o/oauth2/token".into();
    oauth.revoke = String::new();
    oauth.scopes = "https://mail.google.com/".into();
    assert!(oauth.ready().unwrap_err().to_string().contains("Google's"));
}
