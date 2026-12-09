// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

#[test]
fn an_https_address_may_be_used() {
    for good in ["https://mail.example.org", "https://mail.example.org/", "HTTPS://Mail.Example.org:8443/zimbra", "http://localhost:7070"] {
        assert_eq!(ZimbraServer::check_url(good), Ok(()), "{good}");
    }
    let server = ZimbraServer { url: "https://mail.example.org/".into(), ..Default::default() };
    assert_eq!((server.host(), server.base(), server.problem()), (Some("mail.example.org"), "https://mail.example.org", None));
}
