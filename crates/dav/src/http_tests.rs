// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

#[test]
fn secrets_and_addresses_stay_out_of_debug() {
    let s = Secret::basic("user", "hunter2").unwrap();
    assert!(!format!("{s:?}").contains("hunter2"));
    let r = HttpRequest::new(Method::Put, "https://dav.example.org/secret-path", &[("Authorization", s.expose())], b"BODY".to_vec()).unwrap();
    let shown = format!("{r:?}");
    assert!(!shown.contains("secret-path") && !shown.contains("Basic") && !shown.contains("BODY"));
    assert!(!r.is_repeatable());
}

#[test]
fn only_https_or_loopback_and_no_user_info() {
    assert!(check_endpoint("https://dav.example.org/").is_ok());
    assert_eq!(check_endpoint("http://dav.example.org/"), Err(EndpointError::NotEncrypted));
    assert!(check_endpoint("http://localhost:8080/").is_ok());
    assert_eq!(check_endpoint("https://u:p@dav.example.org/"), Err(EndpointError::Credentials));
    assert_eq!(check_endpoint("ftp://dav.example.org/"), Err(EndpointError::Malformed));
}
