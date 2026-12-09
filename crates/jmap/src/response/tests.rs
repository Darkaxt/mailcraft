// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::request::ApiRequest;
use serde_json::json;

fn calls(count: usize) -> (ApiRequest, Vec<CallId>) {
    let mut request = ApiRequest::new();
    let ids = (0..count).map(|_| request.add_call("Core/echo", Map::new()).unwrap()).collect();
    (request, ids)
}

// RFC 8620 §3.4.1: the example response, with an error for the third call.
#[test]
fn reads_example_response() {
    let (_, ids) = calls(3);
    let body = br#"{
          "methodResponses": [
            ["method1", {"arg1": 3, "arg2": "foo"}, "c0"],
            ["method2", {"isBlah": true}, "c1"],
            ["anotherResponseFromMethod2", {"data": 10, "yetmoredata": "Hello"}, "c1"],
            ["error", {"type": "unknownMethod"}, "c2"]
          ],
          "sessionState": "75128aab4b1b"
        }"#;
    let mut response = ApiResponse::parse(body, &Redactor::new()).unwrap();
    assert_eq!(response.session_state(), "75128aab4b1b");
    assert_eq!(response.take_named(&ids[0], "method1").unwrap()["arg2"], json!("foo"));
    let second = response.take(&ids[1]).unwrap();
    assert_eq!(second.iter().map(MethodResponse::name).collect::<Vec<_>>(), ["method2", "anotherResponseFromMethod2"]);
    match response.take(&ids[2]) {
        Err(CallFailure::Method(error)) => {
            assert_eq!(error.kind(), &MethodErrorKind::UnknownMethod)
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(response.take(&ids[0]), Err(CallFailure::Missing));
}

// Requirement 3.5: an error type that echoes a secret is not kept.
#[test]
fn error_type_echoing_a_secret() {
    let (_, ids) = calls(1);
    let mut redactor = Redactor::new();
    redactor.add("hunter22");
    let body = json!({"methodResponses": [["error", {"type": "hunter22"}, "c0"]], "sessionState": "s"});
    let mut response = ApiResponse::parse(body.to_string().as_bytes(), &redactor).unwrap();
    match response.take(&ids[0]) {
        Err(CallFailure::Method(error)) => {
            assert_eq!(error.kind(), &MethodErrorKind::Other(String::new()))
        }
        other => panic!("{other:?}"),
    }
}
