// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The rules of a Microsoft account's server (#566), against a small stand-in on loopback that
//! keeps the Inbox's `messageRules` and answers as the documented service does. Nothing here
//! leaves this machine.

use std::sync::{Arc, Mutex};

use mailcraft_model::remote_rules::{RemoteRule, RuleOp, RuleOpKind, RuleResult, RulesUpload};
use mailcraft_model::{Action, Condition, Importance, Sensitivity};
use serde_json::{Value, json};

use super::rules::{push_rules_at, rule_body, rule_of};
use crate::fake::{FakeHttp, json_answer};

const TOKEN: &str = "graph.acc-ess_tok.en-0123456789";

#[derive(Default)]
struct Server {
    rules: Vec<Value>,
    /// Folders: an id a rule may give, and the immutable id it is known by.
    folders: Vec<(String, String)>,
    /// Answer every write with this status instead of doing it.
    write_status: Option<u16>,
    /// Answer every look-up of a folder with this status.
    folder_status: Option<u16>,
    /// Answer a change to a rule it says is read-only with this status; with none, answer yes and
    /// leave the rule as it was.
    read_only_status: Option<u16>,
    /// Every request, as `METHOD target` with its `Prefer` header.
    asked: Vec<String>,
    next: u32,
}

fn raw(status: &str) -> Vec<u8> {
    format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes()
}

fn serve(state: &Arc<Mutex<Server>>) -> FakeHttp {
    let state = state.clone();
    FakeHttp::start(move |_, request| {
        let mut server = state.lock().unwrap();
        let (head, body) = request.split_once("\r\n\r\n").unwrap_or((request, ""));
        let line = head.lines().next().unwrap_or("");
        let prefer = head.lines().find_map(|l| l.strip_prefix("Prefer: ")).unwrap_or("");
        server.asked.push(format!("{line} [{prefer}]"));
        let mut parts = line.split(' ');
        let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let path = target.split('?').next().unwrap_or("");
        let pieces: Vec<&str> = path.split('/').collect();
        let json = serde_json::from_str::<Value>(body).unwrap_or(Value::Null);
        // ["", "v1.0", "me", "mailFolders", {folder}, "messageRules", {rule}]
        if pieces.get(1..4) != Some(&["v1.0", "me", "mailFolders"]) {
            return raw("404 Not Found");
        }
        match (method, pieces.get(4), pieces.get(5), pieces.get(6)) {
            ("GET", Some(_), None, None) if server.folder_status.is_some() => raw(&format!("{} Other", server.folder_status.unwrap_or(0))),
            ("GET", Some(folder), None, None) => match server.folders.iter().find(|f| f.0 == *folder) {
                Some((_, id)) => json_answer("200 OK", &json!({"id": id}).to_string()),
                None => raw("404 Not Found"),
            },
            ("GET", Some(&"inbox"), Some(&"messageRules"), None) => json_answer("200 OK", &json!({"value": server.rules}).to_string()),
            (write, Some(&"inbox"), Some(&"messageRules"), id) => {
                if let Some(status) = server.write_status {
                    return raw(&format!("{status} Other"));
                }
                server.next += 1;
                let made = format!("R{}", server.next);
                match (write, id) {
                    ("POST", None) => {
                        let mut rule = json;
                        rule["id"] = json!(made);
                        server.rules.push(rule.clone());
                        json_answer("201 Created", &rule.to_string())
                    }
                    // As Graph does (checked on a real tenant, #2430): a list in a part that is
                    // `null` or empty is refused, and a part given replaces the one there.
                    ("PATCH", Some(_)) if refused_part(&json) => raw("400 Bad Request"),
                    ("PATCH", Some(id)) => match server.rules.iter_mut().find(|r| r["id"] == *id) {
                        Some(rule) if rule["isReadOnly"] == true => {
                            let rule = rule.to_string();
                            match server.read_only_status {
                                Some(status) => raw(&format!("{status} Other")),
                                None => json_answer("200 OK", &rule),
                            }
                        }
                        Some(rule) => {
                            for (k, v) in json.as_object().cloned().unwrap_or_default() {
                                rule[k] = v;
                            }
                            json_answer("200 OK", &rule.to_string())
                        }
                        None => raw("404 Not Found"),
                    },
                    ("DELETE", Some(id)) => {
                        let before = server.rules.len();
                        server.rules.retain(|r| r["id"] != *id);
                        raw(if server.rules.len() < before { "204 No Content" } else { "404 Not Found" })
                    }
                    _ => raw("405 Method Not Allowed"),
                }
            }
            _ => raw("404 Not Found"),
        }
    })
}

fn state(rules: Vec<Value>) -> Arc<Mutex<Server>> {
    Arc::new(Mutex::new(Server { rules, ..Default::default() }))
}

fn upload(ops: Vec<RuleOp>) -> RulesUpload {
    RulesUpload { account: 1, email: "ada@example.org".into(), ops }
}

fn news_rule() -> RemoteRule {
    RemoteRule {
        name: "News".into(),
        sequence: 3,
        enabled: true,
        conditions: vec![Condition::FromContains(vec!["news@example.org".into()]), Condition::HasAttachment],
        actions: vec![Action::Categorize("Blue".into()), Action::MarkRead],
        move_to: "IMM-news".into(),
        stop: true,
        ..Default::default()
    }
}

#[test]
fn a_rule_of_known_parts_is_read_whole() {
    let rule = rule_of(&json!({
        "id": "A1", "displayName": "From the shop", "sequence": 2, "isEnabled": true, "isReadOnly": false, "hasError": false,
        "conditions": {"senderContains": ["shop@example.org"], "subjectContains": ["Order"], "importance": "high",
                       "hasAttachments": true, "bodyContains": null, "isEncrypted": false, "categories": []},
        "actions": {"moveToFolder": "IMM-shop", "assignCategories": ["Orders", "Shop"], "markAsRead": true,
                    "markImportance": "low", "delete": false, "stopProcessingRules": true, "forwardTo": []}
    }))
    .unwrap();
    assert_eq!(rule.id, "A1");
    assert_eq!(rule.name, "From the shop");
    assert_eq!(rule.sequence, 2);
    assert!(rule.enabled && rule.stop && !rule.read_only && !rule.error);
    assert!(rule.unknown.is_empty(), "{:?}", rule.unknown);
    assert_eq!(rule.move_to, "IMM-shop");
    assert!(rule.conditions.contains(&Condition::FromContains(vec!["shop@example.org".into()])));
    assert!(rule.conditions.contains(&Condition::SubjectContains(vec!["Order".into()])));
    assert!(rule.conditions.contains(&Condition::Importance(Importance::High)));
    assert!(rule.conditions.contains(&Condition::HasAttachment));
    assert_eq!(rule.conditions.len(), 4);
    assert!(rule.actions.contains(&Action::Categorize("Orders".into())));
    assert!(rule.actions.contains(&Action::Categorize("Shop".into())));
    assert!(rule.actions.contains(&Action::MarkRead));
    assert!(rule.actions.contains(&Action::SetImportance(Importance::Low)));
    assert!(!rule.actions.contains(&Action::Delete));
}

#[test]
fn exact_sender_and_recipient_rule_predicates_preserve_all_transport_alternatives() {
    let rule = rule_of(&json!({"id":"R-exact", "displayName":"Exact senders", "isEnabled":true,
        "conditions":{
            "fromAddresses":[{"emailAddress":{"address":"One@example.org","name":"Ignored name"}},
                {"emailAddress":{"address":"two@example.org","name":"Also ignored"}}],
            "sentToAddresses":[{"emailAddress":{"address":"alias@example.org"}}]},
        "actions":{"markAsRead":true}}))
    .unwrap();
    assert!(rule.unknown.is_empty(), "{:?}", rule.unknown);
    // The server's exact address lists read as upstream's From / SentTo, which match whole
    // addresses and round-trip to the same predicates.
    assert!(rule.conditions.contains(&Condition::From(vec!["One@example.org".into(), "two@example.org".into()])));
    assert!(rule.conditions.contains(&Condition::SentTo(vec!["alias@example.org".into()])));
    let mut message = mailcraft_model::Message {
        from: mailcraft_model::Address::new("not a predicate", "one@example.org"),
        cc: vec![mailcraft_model::Address::new("", "ALIAS@example.org")],
        ..Default::default()
    };
    assert!(rule.conditions.iter().all(|condition| condition.matches(&message)));
    message.from.email = "prefix-one@example.org".into();
    assert!(!rule.conditions.iter().all(|condition| condition.matches(&message)));
    // Written back, they stay the server's own exact address predicates.
    let body = rule_body(&rule).unwrap();
    assert!(body["conditions"].get("fromAddresses").is_some() && body["conditions"].get("sentToAddresses").is_some(), "{body}");
}

#[test]
fn malformed_or_oversized_exact_address_predicates_stay_wholly_unknown() {
    let good = json!({"emailAddress":{"address":"sender@example.org"}});
    for addresses in [
        json!([good.clone(),{"emailAddress":{"name":"No address"}}]),
        json!([{"emailAddress":{"address":"bad\u{0}@example.org"}}]),
        json!([{"emailAddress":{"address":"Name <sender@example.org>"}}]),
    ] {
        let rule =
            rule_of(&json!({"id":"R-bad", "isEnabled":true, "conditions":{"fromAddresses":addresses}, "actions":{"markAsRead":true}})).unwrap();
        assert!(rule.conditions.is_empty());
        assert!(rule.unknown.iter().any(|part| part == "fromAddresses"));
    }
}

#[test]
fn every_condition_exception_and_action_of_outlooks_is_read_whole_and_written_back() {
    let people = |a: &[&str]| json!(a.iter().map(|a| json!({"emailAddress": {"name": "N", "address": a}})).collect::<Vec<_>>());
    let entry = json!({
        "id": "A4", "displayName": "Everything", "sequence": 3, "isEnabled": true,
        "conditions": {
            "senderContains": ["shop", "store"], "bodyOrSubjectContains": ["order"], "headerContains": ["X-Shop"],
            "fromAddresses": people(&["ann@example.org"]), "sentToAddresses": people(&["team@example.org", "ops@example.org"]),
            "sensitivity": "private", "withinSizeRange": {"minimumSize": 10, "maximumSize": 500},
            "isMeetingRequest": true, "isAutomaticReply": false, "categories": ["Red"],
            "sentOnlyToMe": true, "sentToMe": true, "sentCcMe": true, "sentToOrCcMe": true, "notSentToMe": true
        },
        "exceptions": {"isAutomaticReply": true, "subjectContains": ["draft", "test"]},
        "actions": {"copyToFolder": "IMM-copies", "markAsRead": true, "stopProcessingRules": false}
    });
    let rule = rule_of(&entry).unwrap();
    assert!(rule.unknown.is_empty(), "{:?}", rule.unknown);
    for c in [
        Condition::FromContains(vec!["shop".into(), "store".into()]),
        Condition::SubjectOrBodyContains(vec!["order".into()]),
        Condition::HeaderContains(vec!["X-Shop".into()]),
        Condition::From(vec!["ann@example.org".into()]),
        Condition::SentTo(vec!["team@example.org".into(), "ops@example.org".into()]),
        Condition::Sensitivity(Sensitivity::Private),
        Condition::SizeBetween { min: 10, max: 500 },
        Condition::MeetingRequest,
        Condition::Category(vec!["Red".into()]),
        Condition::SentOnlyToMe,
        Condition::ToMe,
        Condition::CcMe,
        Condition::ToOrCcMe,
        Condition::NotToMe,
    ] {
        assert!(rule.conditions.contains(&c), "{c:?} in {:?}", rule.conditions);
    }
    // `false` is a part the rule doesn't have.
    assert!(!rule.conditions.contains(&Condition::AutomaticReply));
    assert_eq!(rule.conditions.len(), 14);
    assert_eq!(rule.exceptions.len(), 2);
    assert_eq!(rule.copy_to, "IMM-copies");
    assert_eq!(rule.actions, vec![Action::MarkRead]);
    // Written back, it says the same.
    let body = rule_body(&rule).unwrap();
    let again = rule_of(&json!({"id": "A4", "displayName": body["displayName"], "isEnabled": true, "conditions": body["conditions"],
        "exceptions": body["exceptions"], "actions": body["actions"]}))
    .unwrap();
    assert_eq!((again.conditions.len(), again.exceptions.len()), (14, 2));
    assert!(rule.conditions.iter().all(|c| again.conditions.contains(c)) && rule.exceptions.iter().all(|c| again.exceptions.contains(c)));
    assert_eq!((again.copy_to.as_str(), again.actions.as_slice()), ("IMM-copies", [Action::MarkRead].as_slice()));
    assert_eq!(body["conditions"]["fromAddresses"], json!([{"emailAddress": {"address": "ann@example.org"}}]));
    assert_eq!(body["conditions"]["headerContains"], json!(["X-Shop"]));
    // Graph's sizes are in kilobytes (`sizeRange`), as a rule's are: 10 KB to 500 KB goes up as
    // 10 and 500, never as bytes.
    assert_eq!(body["conditions"]["withinSizeRange"], json!({"minimumSize": 10, "maximumSize": 500}));
    // Graph's sensitivity values, as it documents them.
    for (sensitivity, said) in [
        (Sensitivity::Normal, "normal"),
        (Sensitivity::Personal, "personal"),
        (Sensitivity::Private, "private"),
        (Sensitivity::Confidential, "confidential"),
    ] {
        let rule = RemoteRule { conditions: vec![Condition::Sensitivity(sensitivity)], ..rule.clone() };
        assert_eq!(rule_body(&rule).unwrap()["conditions"]["sensitivity"], json!(said), "{sensitivity:?}");
    }
}

#[test]
fn a_rule_made_here_is_sent_whole_and_comes_back_with_its_id() {
    let s = state(Vec::new());
    let server = serve(&s);
    let op = RuleOp { kind: RuleOpKind::Create, rule: 7, body: Some(news_rule()), ..Default::default() };
    let done = push_rules_at(&server.url(""), TOKEN, &upload(vec![op]));
    assert!(!done.token_refused);
    let outcome = &done.outcomes[0];
    assert_eq!(outcome.result, RuleResult::Done, "{outcome:?}");
    assert_eq!(outcome.id, "R1");
    assert_eq!((outcome.enabled, outcome.sequence), (Some(true), Some(3)));
    let made = s.lock().unwrap().rules[0].clone();
    assert_eq!(made["displayName"], "News");
    assert_eq!(made["sequence"], 3);
    assert_eq!(made["conditions"], json!({"senderContains": ["news@example.org"], "hasAttachments": true}));
    assert_eq!(made["actions"], json!({"assignCategories": ["Blue"], "markAsRead": true, "moveToFolder": "IMM-news", "stopProcessingRules": true}));
    // And it reads back as it was sent.
    let back = rule_of(&made).unwrap();
    assert!(news_rule().conditions.iter().all(|c| back.conditions.contains(c)));
    assert_eq!(back.conditions.len(), 2);
    assert_eq!(back.move_to, "IMM-news");
}

/// #1177 second review: a change sends the parts it names alone.
#[test]
fn a_change_sends_only_the_parts_it_names() {
    let s = state(vec![
        json!({"id": "A", "displayName": "One", "sequence": 1, "isEnabled": true, "conditions": {"subjectContains": ["web"]}, "actions": {}}),
    ]);
    let server = serve(&s);
    let op: RuleOp = serde_json::from_value(json!({"kind": "update", "rule": 1, "id": "A", "body": news_rule(), "parts": ["name"]})).unwrap();
    let done = push_rules_at(&server.url(""), TOKEN, &upload(vec![op]));
    assert_eq!(done.outcomes[0].result, RuleResult::Done, "{:?}", done.outcomes[0]);
    let there = s.lock().unwrap().rules[0].clone();
    assert_eq!(there["displayName"], "News");
    assert_eq!(there["conditions"], json!({"subjectContains": ["web"]}), "the conditions changed elsewhere stay");
}

/// Whether a change gives `null` or an empty list in a rule's conditions, exceptions or actions,
/// which Graph refuses.
fn refused_part(body: &Value) -> bool {
    ["conditions", "exceptions", "actions"]
        .iter()
        .filter_map(|part| body.get(part).and_then(Value::as_object))
        .any(|part| part.values().any(|v| v.is_null() || v.as_array().is_some_and(Vec::is_empty)))
}
