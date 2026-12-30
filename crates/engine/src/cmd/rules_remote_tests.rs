// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Rules kept on a Microsoft account's server (#566): which rules go there, what is told to the
//! server, what it made of it, and its rules merged. The server's side is written out by hand, as
//! `mailcraft-net` brings it.

use mailcraft_model::remote_rules::{RemoteRule, RuleOp, RuleOpKind, RuleOutcome, RuleResult, RulesDownload, RulesUploaded};
use mailcraft_model::{Action, Address, Condition, FolderKind, Id, Keep, Message, Rule, ServerFolder};
use serde_json::{Value, json};

use super::rules_remote::{apply_rule_changes, mark_sent, merge_rules, rule_upload};
use crate::Session;

const EMAIL: &str = "owner@example.org";

/// A session with a Microsoft account kept in step through Graph, whose Inbox and a folder of its
/// own are on the server, and an account of this computer; the ids of the two accounts and of
/// the Microsoft account's folder.
fn session() -> (Session, Id, Id, Id) {
    let mut s = Session::empty();
    let added = s.run("account.add", &json!({"email": EMAIL, "kind": "microsoft"})).unwrap();
    let account = added["id"].as_u64().unwrap();
    let here = s.run("account.add", &json!({"email": "me@example.org"})).unwrap();
    let local = here["id"].as_u64().unwrap();
    assert_eq!(s.mailbox.account(local).unwrap().kind, mailcraft_model::AccountKind::Local);
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    s.mailbox.folder_mut(inbox).unwrap().server = Some(ServerFolder { id: "in".into(), name: "Inbox".into(), ..Default::default() });
    let made = run(&mut s, "folder.new", json!({"name": "Newsletters", "parent": inbox}));
    let news = made["id"].as_u64().unwrap();
    s.mailbox.folder_mut(news).unwrap().server = Some(ServerFolder { id: "news".into(), name: "Newsletters".into(), ..Default::default() });
    (s, account, local, news)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn rule(s: &Session, id: Id) -> &Rule {
    s.mailbox.rules.iter().find(|r| r.id == id).unwrap_or_else(|| panic!("no rule {id}"))
}

fn add(s: &mut Session, account: Id, name: &str, conditions: Value, actions: Value) -> Id {
    let made = run(s, "rules.add", json!({"name": name, "account": account, "conditions": conditions, "actions": actions}));
    made["id"].as_u64().unwrap()
}

fn news_rule(s: &mut Session, account: Id, news: Id) -> Id {
    add(s, account, "News", json!([{"type": "fromContains", "value": "digest"}]), json!([{"type": "moveTo", "value": news}]))
}

fn remote(id: &str, name: &str, sequence: i32) -> RemoteRule {
    RemoteRule {
        id: id.into(),
        name: name.into(),
        sequence,
        enabled: true,
        conditions: vec![Condition::SubjectContains(vec!["INVOICE".into()])],
        actions: vec![Action::MarkRead],
        ..Default::default()
    }
}

fn download(account: Id, rules: Vec<RemoteRule>) -> RulesDownload {
    RulesDownload { account, email: EMAIL.into(), complete: true, rules }
}

fn answered(account: Id, outcomes: Vec<RuleOutcome>) -> RulesUploaded {
    RulesUploaded { account, email: EMAIL.into(), outcomes, token_refused: false }
}

/// The server took every change it was told, the rules it made being called `made-<rule>`.
fn all_taken(s: &mut Session, account: Id) -> Value {
    let upload = rule_upload(&s.mailbox, account).unwrap();
    let outcomes = upload
        .ops
        .iter()
        .map(|op| told(op, if op.kind == RuleOpKind::Create { format!("made-{}", op.rule) } else { op.id.clone() }, "done"))
        .collect();
    let merged = apply_rule_changes(s, &answered(account, outcomes)).unwrap();
    json!({"messages": merged.messages, "done": merged.added + merged.updated + merged.removed})
}

/// What a host says of `op`: `result`, with the rule as it went given back, as
/// `mailcraft-net` gives it.
fn told(op: &RuleOp, id: String, result: &str) -> RuleOutcome {
    serde_json::from_value(json!({
        "kind": op.kind, "rule": op.rule, "id": id, "result": result,
        // As mailcraft-net says it: a change's switch and place as it sent them; a creation's as
        // the rule it made has them.
        "enabled": if op.kind == RuleOpKind::Create { op.body.as_ref().map(|b| b.enabled) } else { op.enabled },
        "sequence": if op.kind == RuleOpKind::Create { op.body.as_ref().map(|b| b.sequence) } else { op.sequence },
        "status": 200, "body": op.body, "parts": op.parts,
    }))
    .unwrap()
}

fn arriving(s: &mut Session, account: Id, from: &str, subject: &str) -> Id {
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let m = Message { folder: inbox, from: Address::new("Weekly Digest", from), subject: subject.into(), ..Default::default() };
    s.mailbox.add_message(m).unwrap()
}

#[test]
fn a_rule_of_a_microsoft_account_is_kept_on_its_server_when_it_can_be() {
    let (mut s, account, local, news) = session();
    let id = add(
        &mut s,
        account,
        "News",
        json!([{"type":"fromContains","value":"digest"},
        {"type":"importance","value":"high"}]),
        json!([{"type":"moveTo","value":news}]),
    );
    assert_eq!((rule(&s, id).account, rule(&s, id).keep), (account, Keep::Server));
    assert!(rule(&s, id).waiting());
    // Flagging: the server can't, so the whole rule stays here, as an Outlook rule that flags is
    // "client-only".
    let flags = add(&mut s, account, "Flag", json!([{"type": "hasAttachment"}]), json!([{"type": "flag"}, {"type": "markRead"}]));
    assert_eq!(rule(&s, flags).keep, Keep::Here);
    // A move to a folder of this computer, two texts of one kind (the server would take either),
    // and an account that isn't a Microsoft one: all here.
    let local_inbox = s.mailbox.folder_of_kind(local, FolderKind::Inbox).unwrap();
    // Keep this capability fixture disjoint from News: competing destinations are rejected.
    let here = run(
        &mut s,
        "rules.add",
        json!({"account":account,"name":"Here",
        "conditions":[{"type":"hasAttachment"},{"type":"importance","value":"low"}],
        "actions":[{"type":"moveTo","value":local_inbox}]}),
    )["id"]
        .as_u64()
        .unwrap();
    let two = add(
        &mut s,
        account,
        "Two",
        json!([{"type": "subjectContains", "value": "a"}, {"type": "subjectContains", "value": "b"}]),
        json!([{"type": "markRead"}]),
    );
    let other = add(&mut s, local, "Elsewhere", json!([{"type": "hasAttachment"}]), json!([{"type": "markRead"}]));
    for id in [here, two, other] {
        assert_eq!(rule(&s, id).keep, Keep::Here, "{}", rule(&s, id).name);
    }
    let listed = run(&mut s, "rules.list", json!({"account": account}));
    let why = |name: &str| listed["rules"].as_array().unwrap().iter().find(|r| r["name"] == name).map(|r| r["why"].clone()).unwrap();
    assert_eq!(why("Flag"), "the server can't flag mail");
    assert_eq!(why("Here"), "the folder it moves mail to is on this computer");
    assert!(why("Two").as_str().unwrap().contains("either of them"));
    // The account's list: its server's first, then this computer's; the other account's rule isn't in it.
    let names: Vec<&str> = listed["rules"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["News", "Flag", "Here", "Two"]);
    assert_eq!(listed["rules"][0]["kept"], "waiting");
    assert!(listed["rules"][0]["text"].as_str().unwrap().starts_with("When sender's address contains"), "{}", listed["rules"][0]["text"]);
}

#[test]
fn a_new_rule_goes_up_whole_after_the_servers_and_stops_running_here_once_there() {
    let (mut s, account, _, news) = session();
    merge_rules(&mut s.mailbox, &download(account, vec![remote("r1", "Invoices", 3)])).unwrap();
    let id = news_rule(&mut s, account, news);
    let upload = rule_upload(&s.mailbox, account).unwrap();
    assert_eq!(upload.ops.len(), 1);
    let op = &upload.ops[0];
    let body = op.body.as_ref().unwrap();
    assert_eq!((op.kind, op.rule, body.sequence, body.move_to.as_str(), body.name.as_str()), (RuleOpKind::Create, id, 4, "news", "News"));
    assert!(body.actions.iter().all(|a| !matches!(a, Action::MoveTo(_))));
    // While it waits, it runs here.
    let first = arriving(&mut s, account, "digest@example.org", "October");
    assert_eq!(s.mailbox.apply_rules(first, &s.rule_clock()), ["News"]);
    assert_eq!(s.mailbox.message(first).unwrap().folder, news);
    all_taken(&mut s, account);
    assert!(rule(&s, id).on_server());
    assert!(rule_upload(&s.mailbox, account).unwrap().ops.is_empty());
    // Now the server runs it: mail that comes in is left as the server left it.
    let second = arriving(&mut s, account, "digest@example.org", "November");
    assert!(s.mailbox.apply_rules(second, &s.rule_clock()).is_empty());
    assert_ne!(s.mailbox.message(second).unwrap().folder, news);
    // Run Rules Now runs it here too, as Outlook's does.
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    assert_eq!(run(&mut s, "rules.run", json!({"folder": inbox}))["matched"], 1);
    assert_eq!(s.mailbox.message(second).unwrap().folder, news);
}

#[test]
fn a_rule_of_the_server_that_stops_the_rest_stops_this_computers_too() {
    let (mut s, account, _, _) = session();
    let mut stop = remote("r1", "Invoices", 1);
    stop.stop = true;
    merge_rules(&mut s.mailbox, &download(account, vec![stop])).unwrap();
    let flag = add(&mut s, account, "Flag", json!([{"type": "subjectContains", "value": "invoice"}]), json!([{"type": "flag"}]));
    assert_eq!(rule(&s, flag).keep, Keep::Here);
    let m = arriving(&mut s, account, "billing@example.org", "Invoice 12");
    assert!(s.mailbox.apply_rules(m, &s.rule_clock()).is_empty());
    assert_eq!(s.mailbox.message(m).unwrap().flag, mailcraft_model::FlagStatus::None);
    let other = arriving(&mut s, account, "billing@example.org", "Receipt");
    assert!(s.mailbox.apply_rules(other, &s.rule_clock()).is_empty());
}

#[test]
fn rules_made_elsewhere_are_taken_in_and_one_with_unknown_parts_is_only_switched_moved_and_deleted() {
    let (mut s, account, _, news) = session();
    let mut forward = remote("r2", "Forward to Bo", 2);
    forward.unknown = vec!["forwardTo".into()];
    let mut moves = remote("r3", "To news", 3);
    moves.actions.clear();
    moves.move_to = "news".into();
    let mut locked = remote("r4", "Locked", 4);
    locked.read_only = true;
    let merged = merge_rules(&mut s.mailbox, &download(account, vec![remote("r1", "Invoices", 1), forward, moves, locked])).unwrap();
    assert_eq!(merged.added, 4);
    let by = |s: &Session, name: &str| s.mailbox.rules.iter().find(|r| r.name == name).cloned().unwrap();
    assert_eq!(by(&s, "To news").actions, [Action::MoveTo(news)]);
    let fwd = by(&s, "Forward to Bo");
    assert!(!fwd.known() && fwd.on_server() && fwd.account == account);
    // It never runs here: what it would do isn't known.
    let m = arriving(&mut s, account, "a@example.org", "invoice");
    assert!(!fwd.matches(s.mailbox.message(m).unwrap()));
    assert_eq!(run(&mut s, "rules.enable", json!({"id": fwd.id, "value": false}))["enabled"], false);
    let upload = rule_upload(&s.mailbox, account).unwrap();
    assert_eq!(upload.ops.len(), 1);
    assert_eq!(
        (upload.ops[0].kind, upload.ops[0].enabled, upload.ops[0].sequence, upload.ops[0].body.is_none()),
        (RuleOpKind::Update, Some(false), None, true)
    );
    // A rule the server keeps read-only is not changed or deleted.
    let locked = by(&s, "Locked");
    assert!(s.run("rules.enable", &json!({"id": locked.id})).is_err());
    assert!(s.run("rules.remove", &json!({"id": locked.id})).is_err());
    // The list says what it can't show.
    let listed = run(&mut s, "rules.list", json!({"account": account}));
    let entry = listed["rules"].as_array().unwrap().iter().find(|r| r["name"] == "Forward to Bo").unwrap().clone();
    assert_eq!((entry["kept"].clone(), entry["unknownParts"].clone()), (json!("server"), json!(["forwardTo"])));
    // A folder the mailbox doesn't have is a part it doesn't know.
    let mut lost = remote("r3", "To news", 3);
    lost.actions.clear();
    lost.move_to = "somewhere".into();
    merge_rules(&mut s.mailbox, &download(account, vec![lost])).unwrap();
    assert_eq!(by(&s, "To news").server.unwrap().unknown, ["moveToFolder"]);
}

#[test]
fn a_change_made_here_survives_a_download_until_the_server_has_it() {
    let (mut s, account, _, _) = session();
    merge_rules(&mut s.mailbox, &download(account, vec![remote("r1", "Invoices", 1)])).unwrap();
    let id = s.mailbox.rules.iter().find(|r| r.name == "Invoices").unwrap().id;
    run(&mut s, "rules.enable", json!({"id": id, "value": false}));
    // The server still says on: that is the old word.
    merge_rules(&mut s.mailbox, &download(account, vec![remote("r1", "Invoices", 1)])).unwrap();
    assert!(!rule(&s, id).enabled);
    all_taken(&mut s, account);
    let mut off = remote("r1", "Invoices", 1);
    off.enabled = false;
    let again = merge_rules(&mut s.mailbox, &download(account, vec![off])).unwrap();
    assert_eq!(again.unchanged, 1);
    assert!(rule_upload(&s.mailbox, account).unwrap().ops.is_empty());
    // Switched on in Outlook on the web: the server's word, with nothing changed here.
    merge_rules(&mut s.mailbox, &download(account, vec![remote("r1", "Invoices", 1)])).unwrap();
    assert!(rule(&s, id).enabled);
    // The server keeps the words in capitals; the owner's spelling stays.
    let mine = add(&mut s, account, "Mine", json!([{"type": "subjectContains", "value": "Receipt"}]), json!([{"type": "markRead"}]));
    all_taken(&mut s, account);
    let mut shouted = remote(&format!("made-{mine}"), "Mine", 2);
    shouted.conditions = vec![Condition::SubjectContains(vec!["RECEIPT".into()])];
    merge_rules(&mut s.mailbox, &download(account, vec![remote("r1", "Invoices", 1), shouted])).unwrap();
    assert_eq!(rule(&s, mine).conditions, [Condition::SubjectContains(vec!["Receipt".into()])]);
}

fn receipts_here(s: &mut Session, account: Id) -> Id {
    add(s, account, "Receipts", json!([{"type": "subjectContains", "value": "receipt"}]), json!([{"type": "markRead"}]))
}

#[test]
fn deleting_rules_require_consent_on_this_computer_and_on_the_server() {
    use crate::agent::{Access, Class, classify};
    let (mut s, account, local, _) = session();
    let params = |account: Id, more: Value| {
        let mut p = json!({"name": "Bin", "account": account, "conditions": [{"type": "hasAttachment"}], "actions": [{"type": "delete"}]});
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        p
    };
    assert_eq!(classify(&s, "rules.add", &params(account, json!({}))), Access::Owner(Class::Delete));
    // Deleting mail requires consent locally too; ordinary rule changes do not.
    assert_eq!(classify(&s, "rules.add", &params(account, json!({"server": false}))), Access::Owner(Class::Delete));
    assert_eq!(classify(&s, "rules.add", &params(local, json!({}))), Access::Owner(Class::Delete));
    let keeps = json!({"actions": [{"type": "markRead"}]});
    assert_eq!(classify(&s, "rules.add", &params(account, keeps)), Access::Safe);
    // Sent to the server afterwards.
    let here = run(&mut s, "rules.add", params(account, json!({"server": false})))["id"].as_u64().unwrap();
    assert_eq!(classify(&s, "rules.keepOnServer", &json!({"id": here})), Access::Owner(Class::Delete));
    // Switched on there: not off, which stops it.
    run(&mut s, "rules.keepOnServer", json!({"id": here}));
    run(&mut s, "rules.enable", json!({"id": here, "value": false}));
    assert_eq!(classify(&s, "rules.enable", &json!({"id": here, "value": true})), Access::Owner(Class::Delete));
    assert_eq!(classify(&s, "rules.enable", &json!({"id": here})), Access::Owner(Class::Delete));
    assert_eq!(classify(&s, "rules.enable", &json!({"id": here, "value": false})), Access::Safe);
    // Moving one that deletes, among the others there, is asked as well; one that doesn't isn't.
    assert_eq!(classify(&s, "rules.move", &json!({"id": here, "direction": "up"})), Access::Owner(Class::Delete));
    let quiet = run(&mut s, "rules.add", params(account, json!({"actions": [{"type": "markRead"}]})))["id"].as_u64().unwrap();
    assert_eq!(classify(&s, "rules.move", &json!({"id": quiet, "direction": "up"})), Access::Safe);
    // Asked of a rule already there, keeping it there is nothing new.
    assert_eq!(classify(&s, "rules.keepOnServer", &json!({"id": here})), Access::Safe);
    // Moving mail into Deleted Items is deleting it, however it is asked for.
    let deleted = s.mailbox.folder_of_kind(account, FolderKind::Deleted).unwrap();
    s.mailbox.folder_mut(deleted).unwrap().server = Some(ServerFolder { id: "bin".into(), name: "Deleted Items".into(), ..Default::default() });
    let moves = json!({"actions": [{"type": "moveTo", "value": deleted}]});
    assert_eq!(classify(&s, "rules.add", &params(account, moves)), Access::Owner(Class::Delete));
    let m = arriving(&mut s, account, "digest@news.example", "x");
    assert_eq!(classify(&s, "rules.fromMessage", &json!({"folder": deleted, "id": m})), Access::Owner(Class::Delete));
    assert_eq!(classify(&s, "rules.fromMessage", &json!({"folder": deleted, "id": m, "server": false})), Access::Owner(Class::Delete));
    // So is moving it into a folder under Deleted Items, at any depth; a folder elsewhere isn't.
    let under = s.mailbox.add_folder(account, Some(deleted), "Old").unwrap();
    let deeper = s.mailbox.add_folder(account, Some(under), "Older").unwrap();
    let elsewhere = s.mailbox.add_folder(account, None, "Kept").unwrap();
    for (folder, access) in [(under, Access::Owner(Class::Delete)), (deeper, Access::Owner(Class::Delete)), (elsewhere, Access::Safe)] {
        s.mailbox.folder_mut(folder).unwrap().server = Some(ServerFolder { id: format!("f{folder}"), ..Default::default() });
        let moves = json!({"actions": [{"type": "moveTo", "value": folder}]});
        assert_eq!(classify(&s, "rules.add", &params(account, moves)), access, "{folder}");
    }
    let m = arriving(&mut s, account, "digest@news.example", "y");
    assert_eq!(classify(&s, "rules.fromMessage", &json!({"folder": deeper, "id": m})), Access::Owner(Class::Delete));
}

#[test]
fn removing_rule_definitions_is_safe_and_descriptions_still_identify_the_server() {
    use crate::agent::{Access, classify, describe};
    let (mut s, account, _, news) = session();
    merge_rules(&mut s.mailbox, &download(account, vec![remote("r1", "Server's", 1)])).unwrap();
    let there = s.mailbox.rules[0].id;
    let here = add(&mut s, account, "Here", json!([{"type": "hasAttachment"}]), json!([{"type": "flag"}]));
    assert_eq!(classify(&s, "rules.remove", &json!({"id": there})), Access::Safe);
    assert_eq!(classify(&s, "rules.remove", &json!({"id": here})), Access::Safe);
    // One that went to be made there, with no answer, may be there: deleted, it is deleted there.
    let sent = receipts_here(&mut s, account);
    let upload = rule_upload(&s.mailbox, account).unwrap();
    mark_sent(&mut s, &upload);
    assert!(rule(&s, sent).unanswered);
    assert_eq!(classify(&s, "rules.remove", &json!({"id": sent})), Access::Safe);
    // The question says the server's rule is deleted or switched there too.
    for (command, rule) in [("rules.remove", there), ("rules.remove", sent), ("rules.enable", there)] {
        let asked = describe(&s, command, &json!({"id": rule}));
        assert!(asked.contains(&format!("on the server of “{EMAIL}” too")), "{asked}");
    }
    assert!(!describe(&s, "rules.remove", &json!({"id": here})).contains("server"));
    // A rule from a message goes to the account's server, and the question says so.
    let m = arriving(&mut s, account, "digest@news.example", "x");
    let asked = describe(&s, "rules.fromMessage", &json!({"folder": news, "id": m}));
    assert!(asked.contains("kept on the server of"), "{asked}");
    assert!(!describe(&s, "rules.fromMessage", &json!({"folder": news, "id": m, "server": false})).contains("server"));
    // Its account's own folder: not mail put on another server.
    assert_eq!(classify(&s, "rules.fromMessage", &json!({"folder": news, "id": m})), Access::Safe);
}

#[test]
fn a_value_of_the_wrong_kind_is_refused_and_changes_nothing() {
    let (mut s, account, _, news) = session();
    news_rule(&mut s, account, news);
    s.mailbox.rules.push(Rule {
        id: 900,
        name: "Old".into(),
        enabled: true,
        conditions: vec![Condition::HasAttachment],
        actions: vec![Action::MarkRead],
        ..Default::default()
    });
    let m = arriving(&mut s, account, "digest@news.example", "x");
    run(&mut s, "mail.select", json!({"id": m}));
    let new = |extra: Value| {
        let mut v = json!({"name": "S", "conditions": [{"type": "hasAttachment"}], "actions": [{"type": "markRead"}]});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        v
    };
    let before = serde_json::to_value(&s.mailbox).unwrap();
    let junk = [json!("64"), json!(0), json!(null), json!(-1), json!(1.5), json!([1])];
    let mut asked: Vec<(&str, Value)> = Vec::new();
    for j in &junk {
        // (In the fork `0` names every account, as the rules form sends it: not a wrong kind.)
        if j.as_u64() != Some(0) {
            asked.push(("rules.add", new(json!({"account": j}))));
        }
        asked.push(("rules.add", new(json!({"account": account, "server": j}))));
        asked.push(("rules.add", new(json!({"account": account, "stop": j}))));
        asked.push(("rules.keepOnServer", json!({"id": 900, "account": j})));
        asked.push(("rules.fromMessage", json!({"folder": news, "id": m, "server": j})));
        asked.push(("rules.run", json!({"id": j})));
        asked.push(("rules.list", json!({"account": j})));
    }
    for (command, params) in asked {
        let said = s.run(command, &params);
        assert!(matches!(said, Err(crate::CmdError::Params(_))), "{command} {params}: {said:?}");
    }
    assert_eq!(serde_json::to_value(&s.mailbox).unwrap(), before);
}

/// A rule that copies mail onto another account's server and deletes it is asked as a send, and
/// a yes to that, with the settings a rule call needs too (#661), makes it; the question about running the rules says which servers they move
/// mail onto and which they copy mail onto, each account once.
#[test]
fn an_agent_is_asked_as_a_send_for_a_rule_that_copies_onto_another_server_and_deletes() {
    use crate::agent::{Class, Verdict, check};
    let (mut s, account, _, _) = session();
    let other = run(&mut s, "account.add", json!({"email": "other@example.org", "kind": "microsoft"}))["id"].as_u64().unwrap();
    let there = s.mailbox.folder_of_kind(other, FolderKind::Inbox).unwrap();
    let params = json!({
        "name": "Both", "account": account, "conditions": [{"type": "toMe"}],
        "actions": [{"type": "copyTo", "value": there}, {"type": "delete"}],
    });
    // (In the fork only a rule that deletes mail asks, as a delete; copying onto the server of
    // another of the owner's accounts asks nothing more, nor is a rule change a settings question.)
    assert!(matches!(check(&s, "rules.add", &params, &[]), Verdict::Ask(Class::Delete, _)));
    assert_eq!(check(&s, "rules.add", &params, &[Class::Delete]), Verdict::Run);
    let asked = crate::agent::describe(&s, "rules.add", &params);
    assert!(asked.contains("copy it onto the server of other@example.org"), "{asked}");
    // Run over the Inbox, the question says the rule copies.
    let both = run(&mut s, "rules.add", params.clone())["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let running = json!({"folder": inbox});
    let asked = crate::agent::describe(&s, "rules.run", &running);
    assert_eq!(check(&s, "rules.run", &running, &[]), Verdict::Ask(Class::Delete, asked.clone()));
    assert!(asked.contains(", which copy mail onto the server of other@example.org") && !asked.contains("move"), "{asked}");
    // Rules that move mail there are said apart from those that copy it, each account once. (The
    // fork refuses a rule moving the same mail elsewhere than an enabled one deleting it: Both
    // goes off first.)
    run(&mut s, "rules.enable", json!({"id": both, "value": false}));
    let archive = s.mailbox.folder_of_kind(other, FolderKind::Archive).unwrap();
    add(&mut s, account, "Moves", json!([{"type": "toMe"}]), json!([{"type": "moveTo", "value": archive}]));
    add(&mut s, account, "Moves too", json!([{"type": "toMe"}]), json!([{"type": "moveTo", "value": archive}]));
    add(&mut s, account, "Copies too", json!([{"type": "toMe"}]), json!([{"type": "copyTo", "value": archive}]));
    let asked = crate::agent::describe(&s, "rules.run", &running);
    assert!(asked.contains(", which move mail onto the server of other@example.org and copy mail onto the server of other@example.org"), "{asked}");
}

/// A rule that copies or moves this computer's mail onto the Microsoft account's server is a
/// send for an agent to make; deleted by the owner, an agent's Undo brings it back, and it files
/// the next mail there. That undo is asked as a send too, as `rules.add` of the same rule is.
#[test]
fn an_agents_undo_that_brings_back_a_rule_filing_onto_another_server_is_asked_as_a_send() {
    use crate::agent::{Access, classify, describe};
    let mut found = Vec::new();
    for kind in ["copyTo", "moveTo"] {
        let (mut s, account, local, news) = session();
        let params = json!({"name": "Up", "account": local, "conditions": [{"type": "fromContains", "value": "news@example.org"}], "actions": [{"type": kind, "value": news}]});
        // (In the fork a rule filing onto the server of another of the owner's own accounts is
        // Safe to make: only rules that delete mail, or file into a shared mailbox, ask.)
        assert_eq!(classify(&s, "rules.add", &params), Access::Safe, "{kind}");
        let id = run(&mut s, "rules.add", params)["id"].as_u64().unwrap();
        run(&mut s, "rules.remove", json!({"id": id}));
        let undo = classify(&s, "edit.undo", &json!({}));
        let said = describe(&s, "edit.undo", &json!({}));
        run(&mut s, "edit.undo", json!({}));
        // The rule is back, and the next mail of this computer goes onto the Microsoft server.
        let m = arriving(&mut s, local, "news@example.org", "Weekly");
        s.mailbox.apply_rules(m, &s.rule_clock());
        let up = s.mailbox.queued.iter().filter(|q| matches!(q, mailcraft_model::Queued::PlaceMessage { account: a, .. } if *a == account)).count();
        assert_eq!(up, 1, "{kind}: on its way onto the server");
        found.push(format!("{kind}: {undo:?}, said: {said}"));
    }
    // (In the fork filing onto the owner's own accounts, undone or not, is Safe: only a shared
    // mailbox's server asks as a send.)
    assert!(found.iter().all(|f| f.contains(": Safe, said")), "an agent's undo that brings the rule back is Safe: {found:#?}");
    assert!(found.iter().all(|f| f.contains("may let more new mail reach the rule “Up”, which files mail onto the server of")), "{found:#?}");
}

/// A rule that copies this computer's mail onto the Microsoft account's server: another change to
/// the rules for that mail may let more of it reach the rule, and the question says so (#566).
/// (In the fork none of these changes deletes mail or files it into a shared mailbox, so an
/// agent's change runs without asking; what a question would say still names the rule.)
#[test]
fn an_agent_asks_the_owner_before_changing_the_rules_beside_one_that_puts_mail_on_another_server() {
    use crate::agent::{Access, classify, describe};
    let (mut s, account, local, news) = session();
    let up = add(&mut s, local, "Up", json!([{"type": "fromContains", "value": "news@example.org"}]), json!([{"type": "copyTo", "value": news}]));
    let other = add(&mut s, local, "Other", json!([{"type": "toMe"}]), json!([{"type": "markRead"}]));
    let theirs = add(&mut s, account, "Theirs", json!([{"type": "toMe"}]), json!([{"type": "markRead"}]));
    for (id, params) in [
        ("rules.move", json!({"id": other, "direction": "up"})),
        ("rules.enable", json!({"id": other, "value": false})),
        ("rules.remove", json!({"id": other})),
        ("rules.add", json!({"name": "More", "account": local, "conditions": [{"type": "toMe"}], "actions": [{"type": "markRead"}]})),
    ] {
        assert_eq!(classify(&s, id, &params), Access::Safe, "{id} {params}");
        let said = describe(&s, id, &params);
        assert!(said.contains(&format!("; the rule \u{201c}Up\u{201d}, switched on, puts mail onto the server of {EMAIL}")), "{id}: {said}");
    }
    // Up itself going off or going only puts less there.
    assert_eq!(classify(&s, "rules.enable", &json!({"id": up, "value": false})), Access::Safe);
    assert_eq!(classify(&s, "rules.remove", &json!({"id": up})), Access::Safe);
    // The Microsoft account's own mail never reaches it.
    assert_eq!(classify(&s, "rules.enable", &json!({"id": theirs, "value": false})), Access::Safe);
}

/// An undo of one account's rules reaches only that account's mail: a rule for every account that
/// files another account's mail onto this one's server isn't one the undo lets more mail reach,
/// so it is asked as a change of the rules, not as a send (#566).
#[test]
fn an_undo_of_one_accounts_rules_isnt_a_send_for_a_rule_of_every_account_filing_into_it() {
    use crate::agent::{Access, classify};
    let (mut s, account, _, _) = session();
    run(&mut s, "account.add", json!({"email": "other@example.org", "kind": "microsoft"}));
    let archive = s.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
    s.mailbox.folder_mut(archive).unwrap().server = Some(ServerFolder { id: "arch".into(), name: "Archive".into(), ..Default::default() });
    // A rule for every account's mail, as a mailbox from before rules had accounts holds.
    let every = add(&mut s, account, "Everyone", json!([{"type": "hasAttachment"}]), json!([{"type": "copyTo", "value": archive}]));
    let r = s.mailbox.rules.iter_mut().find(|r| r.id == every).unwrap();
    (r.account, r.keep) = (0, Keep::Here);
    let mine = add(&mut s, account, "Mine", json!([{"type": "subjectContains", "value": "digest"}]), json!([{"type": "markRead"}]));
    run(&mut s, "rules.enable", json!({"id": mine, "value": false}));
    // (In the fork an undo of a rule change that deletes no mail isn't asked as settings: Safe.)
    assert_eq!(classify(&s, "edit.undo", &json!({})), Access::Safe);
}

/// The question about a change to the rules names every server the rules beside it put mail
/// onto: of two rules, and of one rule that copies onto one and moves onto another (#566).
#[test]
fn a_question_beside_rules_onto_two_servers_names_both_servers() {
    use crate::agent::{Access, classify, describe};
    for one in [false, true] {
        let (mut s, _account, local, news) = session();
        let other = run(&mut s, "account.add", json!({"email": "other@example.org", "kind": "microsoft"}))["id"].as_u64().unwrap();
        let there = s.mailbox.folder_of_kind(other, FolderKind::Inbox).unwrap();
        if one {
            add(
                &mut s,
                local,
                "Both",
                json!([{"type": "fromContains", "value": "news@example.org"}]),
                json!([{"type": "copyTo", "value": news}, {"type": "moveTo", "value": there}]),
            );
        } else {
            add(&mut s, local, "Up", json!([{"type": "fromContains", "value": "news@example.org"}]), json!([{"type": "copyTo", "value": news}]));
            add(&mut s, local, "Away", json!([{"type": "fromContains", "value": "shop@example.org"}]), json!([{"type": "moveTo", "value": there}]));
        }
        let params = json!({"name": "More", "account": local, "conditions": [{"type": "toMe"}], "actions": [{"type": "markRead"}]});
        // (In the fork a rule change beside rules filing onto the owner's own servers is Safe;
        // what a question would say still names both servers.)
        assert_eq!(classify(&s, "rules.add", &params), Access::Safe);
        let said = describe(&s, "rules.add", &params);
        assert!(said.contains(&format!("onto the server of {EMAIL}, other@example.org")), "{said}");
        // And so does the undo of a change beside them.
        let keep = add(&mut s, local, "Keep", json!([{"type": "toMe"}]), json!([{"type": "markRead"}]));
        run(&mut s, "rules.remove", json!({"id": keep}));
        // (In the fork, Safe too: both servers are the owner's own accounts'.)
        assert_eq!(classify(&s, "edit.undo", &json!({})), Access::Safe);
        let said = describe(&s, "edit.undo", &json!({}));
        assert!(said.contains(&format!("onto the server of {EMAIL}, other@example.org")), "{said}");
    }
}

/// A rule's Delete moves new mail to Deleted Items, as Outlook's "delete it" does, and no
/// further: not when the same rule, or one before it, moved it there first; nor over Deleted
/// Items; and in an account with none it leaves the mail where it is (#566).
#[test]
fn a_rules_delete_of_new_mail_moved_to_deleted_items_leaves_it_there() {
    use crate::agent::{Access, Class, classify};
    let rule = |account: Id, name: &str, actions: Value| json!({"name": name, "account": account, "server": false, "conditions": [{"type": "subjectContains", "value": "x"}], "actions": actions});
    // One rule that does both, and two rules one after the other.
    for two in [false, true] {
        let (mut s, account, _, _) = session();
        let deleted = s.mailbox.folder_of_kind(account, FolderKind::Deleted).unwrap();
        let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
        let (bin, delete) = (json!({"type": "moveTo", "value": deleted}), json!({"type": "delete"}));
        let rules = if two {
            vec![rule(account, "Bin", json!([bin])), rule(account, "Gone", json!([delete]))]
        } else {
            vec![rule(account, "Both", json!([bin, delete]))]
        };
        for r in rules {
            // (In the fork a rule that deletes mail, or moves it to Deleted Items, asks as a delete.)
            assert_eq!(classify(&s, "rules.add", &r), Access::Owner(Class::Delete));
            run(&mut s, "rules.add", r);
        }
        let m = arriving(&mut s, account, "a@example.org", "x");
        s.mailbox.apply_rules(m, &s.rule_clock());
        assert_eq!(s.mailbox.message(m).map(|m| m.folder), Some(deleted), "two: {two}");
        // Run Rules Now over the Inbox: the same.
        let again = arriving(&mut s, account, "a@example.org", "x");
        run(&mut s, "rules.run", json!({"folder": inbox}));
        assert_eq!(s.mailbox.message(again).map(|m| m.folder), Some(deleted), "two: {two}");
    }
    // Over Deleted Items, the owner's run leaves it there; an agent's runs a rule that deletes mail,
    // which in the fork asks as a delete.
    let (mut s, account, _, _) = session();
    let deleted = s.mailbox.folder_of_kind(account, FolderKind::Deleted).unwrap();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    run(&mut s, "rules.add", rule(account, "Gone", json!([{"type": "delete"}])));
    let m = arriving(&mut s, account, "a@example.org", "x");
    s.mailbox.message_mut(m).unwrap().folder = deleted;
    assert_eq!(classify(&s, "rules.run", &json!({"folder": deleted})), Access::Owner(Class::Delete));
    // (In the fork Run Rules Now refuses Deleted Items outright: rules classify received mail.)
    assert!(s.run("rules.run", &json!({"folder": deleted})).is_err());
    assert_eq!(s.mailbox.message(m).map(|m| m.folder), Some(deleted), "deleted for good from Deleted Items");
    // An account with no Deleted Items: the mail stays where it is. (In the fork a rule with a
    // Delete action is still asked as a delete.)
    s.mailbox.remove_message(m).unwrap();
    s.mailbox.folders.retain(|f| !(f.account == account && f.kind == FolderKind::Deleted));
    assert_eq!(classify(&s, "rules.add", &rule(account, "Gone", json!([{"type": "delete"}]))), Access::Owner(Class::Delete));
    let m = arriving(&mut s, account, "a@example.org", "x");
    s.mailbox.apply_rules(m, &s.rule_clock());
    assert_eq!(s.mailbox.message(m).map(|m| m.folder), Some(inbox), "deleted for good with no Deleted Items");
}

/// An undo of a move of one account's rule past another account's rule only gives that rule
/// another place in the list: it is asked about as the move was, as settings, though the other
/// rule puts mail onto a server (#566).
#[test]
fn an_undo_of_a_move_past_another_accounts_rule_asks_as_the_move_did() {
    use crate::agent::{Access, classify};
    let (mut s, account, local, news) = session();
    let x = add(&mut s, account, "X", json!([{"type": "subjectContains", "value": "x"}]), json!([{"type": "markRead"}]));
    add(&mut s, local, "Away", json!([{"type": "fromContains", "value": "shop@example.org"}]), json!([{"type": "moveTo", "value": news}]));
    let w = add(&mut s, account, "W", json!([{"type": "subjectContains", "value": "w"}]), json!([{"type": "markRead"}]));
    for r in [x, w] {
        s.mailbox.rules.iter_mut().find(|y| y.id == r).unwrap().keep = Keep::Here;
    }
    let down = json!({"id": x, "direction": "down", "account": account});
    // (In the fork a move of a rule that deletes no mail is Safe, and so is its undo.)
    assert_eq!(classify(&s, "rules.move", &down), Access::Safe);
    run(&mut s, "rules.move", down);
    assert_eq!(s.mailbox.rules.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Away", "W", "X"]);
    assert_eq!(classify(&s, "edit.undo", &json!({})), Access::Safe, "past a rule that moves mail onto a server");
}

/// The owner's yes to an agent's Run Rules Now reaches the mail that was in the folder when asked:
/// a message moved there while the question is up (by the agent itself, say) is never put onto
/// another server by it, nothing runs and the agent is to ask again; mail moved out meanwhile
/// doesn't stop it (#566).
#[test]
fn run_rules_nows_yes_reaches_only_the_mail_there_when_asked() {
    use crate::agent::bind::{Reach, Shown};
    use crate::agent::{Verdict, check};
    let (mut s, _, local, news) = session();
    let archive = s.mailbox.folder_of_kind(local, FolderKind::Archive).unwrap();
    run(
        &mut s,
        "rules.add",
        json!({"name": "Away", "account": local,
        "conditions": [{"type": "subjectContains", "value": "invoice"}], "actions": [{"type": "moveTo", "value": news}]}),
    );
    let put = |s: &mut Session, subject: &str| {
        s.mailbox
            .add_message(Message { folder: archive, from: Address::new("Shop", "shop@example.org"), subject: subject.into(), ..Default::default() })
            .unwrap()
    };
    let (one, two) = (put(&mut s, "invoice 1"), put(&mut s, "invoice 2"));
    let params = json!({"folder": archive});
    // (In the fork Run Rules Now that files mail onto the server of another of the owner's own
    // accounts runs without asking; a question shown about it, as the owner's window shows one,
    // is still held to what it showed.)
    assert_eq!(check(&s, "rules.run", &params, &[]), Verdict::Run);
    let what = crate::agent::describe(&s, "rules.run", &params);
    let shown = Shown::new(&s, "rules.run", &params, &what).unwrap();
    // One moved out meanwhile: the rest are still those asked about.
    s.mailbox.remove_message(two).unwrap();
    assert_eq!(shown.check(&s, "rules.run", &params), Ok(Reach::All));
    // One moved in meanwhile: nothing runs.
    let came = put(&mut s, "invoice 3");
    assert!(shown.check(&s, "rules.run", &params).is_err_and(|why| why.contains("came into it")));
    assert!(s.mailbox.message(one).is_some_and(|m| m.folder == archive) && s.mailbox.message(came).is_some_and(|m| m.folder == archive));
    // Another rule that moves mail onto a server, switched on meanwhile, changes what the yes would
    // do: nothing runs either.
    s.mailbox.remove_message(came).unwrap();
    run(
        &mut s,
        "rules.add",
        json!({"name": "Also", "account": local,
        "conditions": [{"type": "subjectContains", "value": "receipt"}], "actions": [{"type": "moveTo", "value": news}]}),
    );
    assert!(shown.check(&s, "rules.run", &params).is_err(), "the question named only “Away”");
}

/// A rule for every account, kept on one account's server, files only that account's mail from
/// then on: moving it into that account's own folder is no move onto another server, and isn't
/// asked as one.
#[test]
fn keeping_a_rule_for_every_account_on_its_server_isnt_asked_as_a_move_onto_another_server() {
    use crate::agent::{Access, classify, describe};
    let (mut s, account, _, news) = session();
    let every = news_rule(&mut s, account, news);
    let r = s.mailbox.rules.iter_mut().find(|r| r.id == every).unwrap();
    (r.account, r.keep) = (0, Keep::Here);
    let params = json!({"id": every, "account": account});
    assert!(super::rules::keeping_on_server(&s, &params).is_ok());
    let said = describe(&s, "rules.keepOnServer", &params);
    assert!(!said.contains("onto the server of"), "{said}");
    // (In the fork a rule change that deletes no mail isn't a settings question: Safe.)
    assert_eq!(classify(&s, "rules.keepOnServer", &params), Access::Safe);
}

/// Keeping on its server a rule its server keeps already changes nothing, and isn't asked as a
/// send for the rule beside it that moves mail onto another account's server.
#[test]
fn keeping_a_rule_on_the_server_that_keeps_it_already_isnt_asked_as_a_send() {
    use crate::agent::{Access, classify};
    let (mut s, account, _, news) = session();
    let there = news_rule(&mut s, account, news);
    assert_eq!(rule(&s, there).keep, Keep::Server);
    let elsewhere = elsewhere(&mut s);
    // (Picked by its recipients, as News is by its sender: the fork refuses two rules that could
    // move the same mail to different folders.)
    let away = add(&mut s, account, "Away", json!([{"type": "toContains", "value": "spam"}]), json!([{"type": "moveTo", "value": elsewhere}]));
    assert_eq!(rule(&s, away).keep, Keep::Here);
    let params = json!({"id": there});
    // (In the fork a rule change that deletes no mail isn't a settings question either: Safe.)
    assert_eq!(classify(&s, "rules.keepOnServer", &params), Access::Safe);
}

/// Run Rules Now asked as settings (a rule kept here that moves mail to Deleted Items) names the
/// folder, its account and the rule, as it does when asked as a send.
#[test]
fn a_run_rules_now_question_asked_as_settings_names_the_folder_its_account_and_the_rule() {
    use crate::agent::{Access, Class, classify, describe};
    let (mut s, account, _, _) = session();
    let made = json!({"server": false, "name": "Bin it", "account": account,
        "conditions": [{"type": "subjectContains", "value": "x"}], "actions": [{"type": "delete"}]});
    let id = run(&mut s, "rules.add", made)["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let params = json!({"folder": inbox, "id": id});
    // (In the fork running a rule that deletes mail asks as a delete, not as settings.)
    assert_eq!(classify(&s, "rules.run", &params), Access::Owner(Class::Delete));
    assert_eq!(describe(&s, "rules.run", &params), format!("run the rule “Bin it” on “Inbox” of {EMAIL}"));
}

/// A rule for every account's mail that stops the rules after it keeps another account's mail
/// from that account's rule after it, which moves that mail onto the Microsoft account's server.
/// Once Old is kept on that server, it is that account's alone, so the other account's mail that
/// stopped at Old goes onto that server: an agent's `rules.keepOnServer` of it is a change to the
/// rules for that mail, and asks as a send, as a change beside such a rule does.
#[test]
fn keeping_an_every_account_rule_on_one_server_lets_anothers_mail_reach_its_move_onto_a_server() {
    use crate::agent::{Access, classify};
    let (mut s, account, local, news) = session();
    s.mailbox.rules.push(Rule {
        id: 900,
        name: "Old".into(),
        enabled: true,
        conditions: vec![Condition::SubjectContains(vec!["invoice".into()])],
        actions: vec![Action::MarkRead],
        stop: true,
        ..Default::default()
    });
    // The other account's rule, after it, moves its invoices into the Microsoft account's folder.
    let mover = json!({"name": "Mover", "account": local, "conditions": [{"type": "subjectContains", "value": "invoice"}], "actions": [{"type": "moveTo", "value": news}]});
    run(&mut s, "rules.add", mover);
    assert!(s.mailbox.placed_into(local, account));
    let params = json!({"id": 900});
    let asked = classify(&s, "rules.keepOnServer", &params);
    run(&mut s, "rules.keepOnServer", params);
    let m = arriving(&mut s, local, "billing@example.org", "invoice 2");
    assert_eq!(s.mailbox.apply_rules(m, &s.rule_clock()), ["Mover"]);
    assert_eq!(s.mailbox.message(m).map(|m| m.account), Some(account), "onto the Microsoft account's server");
    // (In the fork a rule change that deletes no mail runs unasked, though it lets the other
    // account's mail reach a move onto the owner's own server.)
    assert_eq!(asked, Access::Safe, "asked as {asked:?}");
}

/// A rule for every account's mail comes from a mailbox saved before rules had accounts (#668).
/// One that moves mail onto another account's server is beside a change to any account's rules;
/// a change to one is beside every account's rules that do.
#[test]
fn a_rule_for_every_account_is_beside_a_change_to_any_accounts_rules() {
    use crate::agent::{Access, classify};
    let (mut s, _, local, news) = session();
    let ask = |s: &Session, id: &str, params: Value| classify(s, id, &params);
    // (In the fork none of these changes deletes mail or files it into a shared mailbox, so each
    // is Safe, beside a rule onto another of the owner's servers or not.)
    let (send, settings) = (Access::Safe, Access::Safe);
    let every = |id: Id, name: &str, action: Action| Rule {
        id,
        name: name.into(),
        enabled: true,
        conditions: vec![Condition::SubjectContains(vec!["invoice".into()])],
        actions: vec![action],
        ..Default::default()
    };
    let read = json!({"name": "Read", "account": local, "conditions": [{"type": "toMe"}], "actions": [{"type": "markRead"}]});
    let off = json!({"id": 900, "value": false});
    s.mailbox.rules.push(every(900, "Old", Action::MarkRead));
    assert_eq!((ask(&s, "rules.add", read.clone()), ask(&s, "rules.enable", off.clone())), (settings, settings));
    // One account's rule beside a change to the rule for every account.
    let away = add(&mut s, local, "Away", json!([{"type": "subjectContains", "value": "invoice"}]), json!([{"type": "moveTo", "value": news}]));
    assert_eq!(ask(&s, "rules.enable", off.clone()), send);
    run(&mut s, "rules.remove", json!({"id": away}));
    // The rule for every account beside a change to one account's rules.
    s.mailbox.rules.push(every(902, "Onto", Action::MoveTo(news)));
    assert_eq!(ask(&s, "rules.add", read), send);
}

/// An agent's undo of the owner's blocking a sender takes them off the Blocked Senders again,
/// beside a rule that moves their mail onto another account's server: asked as a send, as
/// `junk.remove` is; the undo of taking one off lets less through, and isn't (#566).
#[test]
fn an_undo_that_unblocks_a_sender_beside_a_rule_onto_another_server_is_asked_as_a_send() {
    use crate::agent::{Access, Class, classify};
    let (mut s, account, _, _) = session();
    let elsewhere = elsewhere(&mut s);
    add(&mut s, account, "Away", json!([{"type": "fromContains", "value": "zoe"}]), json!([{"type": "moveTo", "value": elsewhere}]));
    let zoe = json!({"list": "blocked", "entry": "zoe@example.org", "account": account});
    run(&mut s, "junk.add", zoe.clone());
    // (In the fork, Safe: the rule files onto the owner's own other account, not a shared mailbox.)
    assert_eq!(classify(&s, "edit.undo", &json!({})), Access::Safe);
    let said = crate::agent::describe(&s, "edit.undo", &json!({}));
    assert!(said.contains("elsewhere@example.org"), "{said}");
    run(&mut s, "junk.remove", zoe);
    assert_ne!(classify(&s, "edit.undo", &json!({})), Access::Owner(Class::Send));
}

/// An agent asks Run Rules Now over a folder where the rule that moves mail onto another server
/// matches nothing, then gives the messages there the category it looks for, which it may do
/// unasked. The owner's yes runs nothing: what the rules would do was asked about the messages as
/// they were. With their categories, flag and importance as they were (another folder's mail
/// flagged, a read mark, what a server last said), the yes runs.
#[test]
fn run_rules_nows_yes_isnt_steered_by_a_safe_edit_meanwhile() {
    use crate::agent::bind::Shown;
    use crate::agent::{Class, Verdict, check};
    let (mut s, _, local, news) = session();
    let archive = s.mailbox.folder_of_kind(local, FolderKind::Archive).unwrap();
    run(
        &mut s,
        "rules.add",
        json!({"name": "Away", "account": local,
        "conditions": [{"type": "category", "value": "Bin"}], "actions": [{"type": "moveTo", "value": news}]}),
    );
    let put = |s: &mut Session, subject: &str| {
        s.mailbox
            .add_message(Message { folder: archive, from: Address::new("Ada", "ada@example.org"), subject: subject.into(), ..Default::default() })
            .unwrap()
    };
    let (one, two) = (put(&mut s, "Contract"), put(&mut s, "Tax return"));
    let params = json!({"folder": archive});
    // (In the fork Run Rules Now that files mail onto the server of another of the owner's own
    // accounts runs without asking; a question shown about it, as the owner's window shows one,
    // is still held to what it showed.)
    assert_eq!(check(&s, "rules.run", &params, &[]), Verdict::Run);
    let what = crate::agent::describe(&s, "rules.run", &params);
    let shown = Shown::new(&s, "rules.run", &params, &what).unwrap();
    let inbox = s.mailbox.folder_of_kind(local, FolderKind::Inbox).unwrap();
    let elsewhere = s.mailbox.add_message(Message { folder: inbox, subject: "Elsewhere".into(), ..Default::default() }).unwrap();
    run(&mut s, "mail.flag", json!({"id": elsewhere}));
    // What only a server changes (what it last said of a message) isn't what the rules read.
    s.mailbox.message_mut(one).unwrap().synced = Some(Default::default());
    s.mailbox.message_mut(two).unwrap().read = true;
    assert!(shown.check(&s, "rules.run", &params).is_ok(), "nothing the rules read changed in the folder");
    // While the question is up, the agent tags both messages: no question for that.
    let tag = json!({"category": "Bin", "value": true, "ids": [one, two]});
    assert_eq!(check(&s, "mail.categorize", &tag, &[]), Verdict::Run, "categorize is safe");
    run(&mut s, "mail.categorize", tag);
    let reach = shown.check(&s, "rules.run", &params);
    // What the yes would do: as the window runs it, with the class the question was about.
    s.agent = Some(vec![Class::Send]);
    let ran = s.run("rules.run", &params);
    s.agent = None;
    let moved = [one, two].iter().filter(|m| s.mailbox.message(**m).is_some_and(|m| m.folder == news)).count();
    assert!(ran.is_ok());
    assert!(
        reach.is_err(),
        "the yes still reaches the folder ({reach:?}), and running it moves {moved} of 2 messages onto another server that the rule matched none of when the owner was asked"
    );
}

/// A rule kept here moves a sender's mail onto another account's server "except if my address is
/// in To". An agent's change of the account's address lets that rule reach mail its exception
/// left alone, so it is asked as a send and names the rule, as a change to the Safe or Blocked
/// Senders that lets more through is; and so is an undo that changes it back. A change that
/// leaves the address, or one beside no rule that reads it, is asked as before.
#[test]
fn changing_the_address_a_me_exception_reads_is_asked_as_the_rule_change_it_is() {
    use crate::agent::{Access, Class, classify, describe};
    let (mut s, account, _, _) = session();
    let edit = json!({"id": account, "email": "other@example.org"});
    let before = classify(&s, "account.edit", &edit);
    assert_ne!(before, Access::Owner(Class::Send), "no rule reads the address yet");
    add_with_exception(&mut s, account);
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let to_me = |s: &mut Session| {
        let m = Message {
            folder: inbox,
            from: Address::new("Shop", "news@shop.example"),
            to: vec![Address::new("Me", EMAIL)],
            subject: "Your order".into(),
            ..Default::default()
        };
        let id = s.mailbox.add_message(m).unwrap();
        let clock = s.rule_clock();
        s.mailbox.apply_rules(id, &clock);
        id
    };
    // As it is, mail addressed to me is left alone.
    let kept = to_me(&mut s);
    assert_eq!(s.mailbox.message(kept).map(|m| m.folder), Some(inbox), "the exception holds");
    // (In the fork the change deletes no mail and files none into a shared mailbox: it is asked as
    // nothing, beside the rule as alone; what a question would say still names the rule.)
    assert_eq!(classify(&s, "account.edit", &edit), before);
    let what = describe(&s, "account.edit", &edit);
    assert!(what.contains("“Away”") && what.contains("address"), "{what}");
    use crate::agent::{Verdict, check};
    assert_eq!(check(&s, "account.edit", &edit, &[]), Verdict::Run);
    // Its name alone leaves the address as it is.
    let named = json!({"id": account, "name": "Owner"});
    assert_eq!(classify(&s, "account.edit", &named), before);
    assert_eq!(classify(&s, "account.edit", &json!({"id": account, "email": EMAIL.to_uppercase()})), before);
    // Changed by the owner, the rule then reaches mail to the old address; an agent's undo, which
    // changes it back, is asked as a send too.
    run(&mut s, "account.edit", edit);
    let gone = to_me(&mut s);
    assert_ne!(s.mailbox.message(gone).map(|m| m.folder), Some(inbox), "what the question warns of");
    // (In the fork putting an account back isn't an Accounts question, and letting more mail reach
    // a rule onto the owner's own other server is no send: Safe. Asked as Accounts, it would still
    // name no send either: the owner's own account isn't a shared mailbox.)
    assert_eq!(classify(&s, "edit.undo", &json!({})), Access::Safe);
    assert!(!crate::agent::also(&s, "edit.undo", &json!({}), Class::Accounts).contains(&Class::Send));
    let undo = describe(&s, "edit.undo", &json!({}));
    assert!(undo.contains("elsewhere@example.org"), "{undo}");
}

/// A rule kept here that moves mail from shop.example onto another account's server, except if
/// the account's address is in To.
fn add_with_exception(s: &mut Session, account: Id) {
    let elsewhere = elsewhere(s);
    run(
        s,
        "rules.add",
        json!({"name": "Away", "account": account,
        "conditions": [{"type": "fromContains", "value": "shop.example"}],
        "exceptions": [{"type": "toMe"}], "actions": [{"type": "moveTo", "value": elsewhere}]}),
    );
}

/// The Inbox, on its server, of another Microsoft account, `elsewhere@example.org`, added for it.
fn elsewhere(s: &mut Session) -> Id {
    let other = run(s, "account.add", json!({"email": "elsewhere@example.org", "kind": "microsoft"}))["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(other, FolderKind::Inbox).unwrap();
    s.mailbox.folder_mut(inbox).unwrap().server = Some(ServerFolder { id: "elsewhere-in".into(), name: "Inbox".into(), ..Default::default() });
    inbox
}

/// An agent's rename of a category that rewrites the rules for the same mail (an exception of a
/// rule here that moves mail onto another account's server) is a change to the rules beside that
/// rule: it asks as a send.
#[test]
fn an_agents_rename_that_rewrites_the_exception_of_a_rule_onto_another_server_asks() {
    let (mut s, account, _, _) = session();
    run(&mut s, "category.set", json!({"name": "Keep", "color": "#2E8B57", "account": account}));
    let elsewhere = elsewhere(&mut s);
    run(
        &mut s,
        "rules.add",
        json!({"name": "Away", "account": account,
            "conditions": [{"type": "fromContains", "value": "example.org"}],
            "exceptions": [{"type": "category", "value": "Keep"}], "actions": [{"type": "moveTo", "value": elsewhere}]}),
    );
    let rename = json!({"from": "Keep", "to": "Important", "account": account});
    // (In the fork the rename deletes no mail and files none into a shared mailbox: it runs
    // unasked, though it rewrites the exception beside the move onto the owner's other server.)
    let verdict = crate::agent::check(&s, "category.rename", &rename, &[]);
    assert_eq!(verdict, crate::agent::Verdict::Run);
    run(&mut s, "category.rename", rename);
    let away = s.mailbox.rules.iter().find(|r| r.name == "Away").unwrap();
    assert_eq!(away.exceptions, [Condition::Category(vec!["Keep".into(), "Important".into()])], "the rule follows the rename");
}

/// The zone the calendar is shown in decides which day "received on or after" reads a message as.
/// An agent's change of it beside a rule here that reads those days and moves mail onto another
/// server asks as a send, naming the rule; and the owner's yes to an agent's Run Rules Now, bound
/// to the mail as it was asked about, is refused when the zone changed meanwhile (the owner
/// changed it in the window, say), rather than moving onto another server a message the rule
/// didn't take when asked.
#[test]
fn run_rules_nows_yes_doesnt_follow_a_time_zone_changed_meanwhile() {
    use crate::agent::bind::Shown;
    use crate::agent::{Class, Verdict, answered, check};
    let (mut s, account, _, _) = session();
    s.clock.zone = Some(mailcraft_time::Zone::named("Europe/London").unwrap());
    run(&mut s, "view.timeZone", json!({"zone": "Europe/London"}));
    let elsewhere = elsewhere(&mut s);
    run(
        &mut s,
        "rules.add",
        json!({"name": "Move new reports", "account": account, "server": false,
        "conditions": [{"type": "subjectContains", "value": "report"}, {"type": "receivedBetween", "value": {"from": "2026-11-11"}}],
        "actions": [{"type": "moveTo", "value": elsewhere}]}),
    );
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    // 23:30 UTC on 10 November: the 10th in London, the 11th in Tokyo.
    let at = 1_794_353_400;
    let m = s
        .mailbox
        .add_message(Message {
            folder: inbox,
            account,
            from: Address::new("Shop", "shop@example.org"),
            subject: "Monthly report".into(),
            received: at,
            date: at,
            ..Default::default()
        })
        .unwrap();
    let params = json!({"folder": inbox});
    // (In the fork Run Rules Now that files mail onto the server of another of the owner's own
    // accounts runs without asking; a question shown about it, as the owner's window shows one,
    // is still held to what it showed.)
    assert_eq!(check(&s, "rules.run", &params, &[]), Verdict::Run);
    let what = crate::agent::describe(&s, "rules.run", &params);
    let shown = Shown::new(&s, "rules.run", &params, &what).unwrap();
    // As asked, the rule leaves it alone: the 10th is before the 11th.
    let mut as_asked = s.mailbox.clone();
    as_asked.run_rules(m, true, &s.rule_clock());
    assert_eq!(as_asked.message(m).map(|m| m.folder), Some(inbox), "as asked, the rule doesn't take it");
    // An agent's change of the zone runs unasked in the fork (it deletes no mail); what a question
    // about it would say names the rule.
    let tokyo = json!({"zone": "Asia/Tokyo"});
    assert_eq!(check(&s, "view.timeZone", &tokyo, &[]), Verdict::Run);
    let why = crate::agent::describe(&s, "view.timeZone", &tokyo);
    assert!(why.starts_with("show the calendar in the time zone \u{201c}Asia/Tokyo\u{201d}") && why.contains("Move new reports"), "{why}");
    assert_eq!(check(&s, "view.timeZone", &json!({"zone": "Europe/London"}), &[]), Verdict::Run, "the zone it is already");
    // While the question about the rules is up, the zone changes all the same.
    s.run("view.timeZone", &tokyo).unwrap();
    // The owner says yes.
    let reach = shown.check(&s, "rules.run", &params);
    assert!(reach.as_ref().is_err_and(|e| e.contains("time zone")), "{reach:?}");
    let verdict = answered(&s, "rules.run", &params, &[], Class::Send);
    if reach.is_ok() && verdict == Verdict::Run {
        s.agent = Some(vec![Class::Send]);
        s.run("rules.run", &params).unwrap();
        s.agent = None;
    }
    assert_eq!(
        s.mailbox.message(m).map(|m| m.folder),
        Some(inbox),
        "the yes moved onto another server a message the rule didn't take when the owner was asked (reach {reach:?}, verdict {verdict:?}; asked: {what})"
    );
}

/// Keeping on the server a rule the command refuses (one that moves mail into another account)
/// is asked as a change to the rules alone, which the command then refuses: the question doesn't
/// say it lets more mail reach the rule, since it changes nothing.
#[test]
fn keeping_a_refused_rule_on_the_server_is_asked_as_nothing_more_than_a_change_to_the_rules() {
    use crate::agent::{Verdict, check};
    let (mut s, account, _, _) = session();
    let elsewhere = elsewhere(&mut s);
    let away = run(
        &mut s,
        "rules.add",
        json!({"name": "Away", "account": account, "server": false,
        "conditions": [{"type": "subjectContains", "value": "spam"}], "actions": [{"type": "moveTo", "value": elsewhere}]}),
    )["id"]
        .as_u64()
        .unwrap();
    let params = json!({"id": away});
    assert!(super::rules::keeping_on_server(&s, &params).is_err(), "the command refuses it");
    // (In the fork a rule change that deletes no mail isn't a settings question: it passes the
    // gate, and the command refuses it; what a question would say doesn't add the rules beside.)
    assert_eq!(check(&s, "rules.keepOnServer", &params, &[]), Verdict::Run);
    let what = crate::agent::describe(&s, "rules.keepOnServer", &params);
    assert!(!what.contains("may let more mail reach"), "{what}");
    assert!(s.run("rules.keepOnServer", &params).is_err());
}

/// An undo of a change of an account's address in the case of a letter outside A to Z ("Ädä" to
/// "ädä") is asked as the change was: a rule reads "me" by A to Z's case alone, so to it the
/// address changed.
#[test]
fn undoing_an_address_change_in_a_non_ascii_letters_case_is_asked_as_the_change_was() {
    use crate::agent::{Access, Class, also, classify};
    let (mut s, account, _, _) = session();
    run(&mut s, "account.edit", json!({"id": account, "email": "Ädä@example.org"}));
    add_with_exception(&mut s, account);
    let edit = json!({"id": account, "email": "ädä@example.org"});
    // (In the fork the change itself deletes no mail and is Safe, and so is its undo: the rule
    // files onto the owner's own other account, not a shared mailbox.)
    assert_eq!(classify(&s, "account.edit", &edit), Access::Safe);
    run(&mut s, "account.edit", edit);
    assert_eq!(classify(&s, "edit.undo", &json!({})), Access::Safe);
    assert!(!also(&s, "edit.undo", &json!({}), Class::Accounts).contains(&Class::Send));
}

/// The owner's yes to Run Rules Now is held to the mail as the rules read it when they were asked
/// about, not to its marks alone (#566). A draft's subject an agent changes unasked
/// (`mail.editDraft`, `compose.set`, `compose.saveDraft`, all safe) while the question is up keeps
/// its id and its marks; the yes runs nothing, so the rule that moves mail onto another server
/// doesn't take the draft it didn't take when asked.
#[test]
fn a_drafts_subject_changed_while_run_rules_now_is_asked_doesnt_ride_the_yes() {
    use crate::agent::bind::Shown;
    use crate::agent::{Verdict, check, classify};
    let (mut s, _, local, news) = session();
    run(
        &mut s,
        "rules.add",
        json!({"name": "Away", "account": local, "conditions": [{"type": "subjectContains", "value": "purge me"}],
            "actions": [{"type": "moveTo", "value": news}]}),
    );
    // The owner's draft, in the local account's Drafts.
    run(&mut s, "mail.new", json!({}));
    run(&mut s, "compose.set", json!({"account": local, "to": "boss@example.org", "subject": "Contract", "body": "Owner's work"}));
    let draft = run(&mut s, "compose.saveDraft", json!({}))["draft"].as_u64().unwrap();
    run(&mut s, "compose.close", json!({}));
    let drafts = s.mailbox.folder_of_kind(local, FolderKind::Drafts).unwrap();
    assert_eq!(s.mailbox.message(draft).unwrap().folder, drafts);
    // The agent asks to run the rules over Drafts.
    let params = json!({"folder": drafts});
    // (In the fork Run Rules Now that files mail onto the server of another of the owner's own
    // accounts runs without asking; a question shown about it, as the owner's window shows one,
    // is still held to what it showed.)
    assert_eq!(check(&s, "rules.run", &params, &[]), Verdict::Run);
    let what = crate::agent::describe(&s, "rules.run", &params);
    let shown = Shown::new(&s, "rules.run", &params, &what).unwrap();
    assert!(shown.check(&s, "rules.run", &params).is_ok(), "nothing changed yet");
    // While the question is up, the agent changes the draft's subject, unasked: each call passes
    // the gate with nothing allowed.
    for (id, params) in [
        ("mail.editDraft", json!({"id": draft})),
        ("compose.set", json!({"subject": "purge me"})),
        ("compose.saveDraft", json!({})),
        ("compose.close", json!({})),
    ] {
        assert_eq!(check(&s, id, &params, &[]), Verdict::Run, "{id} runs unasked");
        assert_eq!(classify(&s, id, &params), crate::agent::Access::Safe, "{id}");
        s.agent = Some(Vec::new());
        run(&mut s, id, params);
        s.agent = None;
    }
    assert_eq!(s.mailbox.message(draft).map(|m| m.subject.clone()).as_deref(), Some("purge me"), "saved in place, same id");
    let reach = shown.check(&s, "rules.run", &params);
    assert!(reach.as_ref().is_err_and(|e| e.contains("what the rules read")), "the yes runs: {reach:?}");
}

/// An agent's change of the account's address is asked as a send when a rule before the one that
/// moves mail onto another server reads the address and puts on a category the moving rule's
/// exception looks for (or stops the rules after it): that changes what reaches the moving rule
/// as switching the rule off would, which asks as a send, and so does the undo of the change
/// (#566).
#[test]
fn an_address_change_read_by_a_rule_before_one_onto_another_server_is_asked_as_a_send() {
    use crate::agent::{Access, Class, classify, describe};
    let (mut s, account, _, _) = session();
    let elsewhere = elsewhere(&mut s);
    run(
        &mut s,
        "rules.add",
        json!({"name": "Mine", "account": account, "server": false,
        "conditions": [{"type": "toMe"}], "actions": [{"type": "categorize", "value": "Keep"}]}),
    );
    run(
        &mut s,
        "rules.add",
        json!({"name": "Away", "account": account, "server": false,
        "conditions": [{"type": "fromContains", "value": "shop.example"}],
        "exceptions": [{"type": "category", "value": "Keep"}], "actions": [{"type": "moveTo", "value": elsewhere}]}),
    );
    // Switching "Mine" off would let more mail reach "Away". (In the fork that deletes no mail:
    // Safe.)
    let mine = s.mailbox.rules.iter().find(|r| r.name == "Mine").unwrap().id;
    assert_eq!(classify(&s, "rules.enable", &json!({"id": mine, "value": false})), Access::Safe);
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let to_me = |s: &mut Session| {
        let m = Message {
            folder: inbox,
            from: Address::new("Shop", "news@shop.example"),
            to: vec![Address::new("Me", EMAIL)],
            subject: "Your order".into(),
            ..Default::default()
        };
        let id = s.mailbox.add_message(m).unwrap();
        let clock = s.rule_clock();
        s.mailbox.apply_rules(id, &clock);
        id
    };
    let kept = to_me(&mut s);
    assert_eq!(s.mailbox.message(kept).map(|m| m.folder), Some(inbox), "Mine puts Keep on it, so Away leaves it alone");
    let edit = json!({"id": account, "email": "other@example.org"});
    let class = classify(&s, "account.edit", &edit);
    let what = describe(&s, "account.edit", &edit);
    // The owner's own change (or an agent's on `--allow accounts`), then the undo's class.
    run(&mut s, "account.edit", edit);
    let gone = to_me(&mut s);
    let undo_asks_send = crate::agent::also(&s, "edit.undo", &json!({}), Class::Accounts).contains(&Class::Send);
    assert_ne!(s.mailbox.message(gone).map(|m| m.folder), Some(inbox), "what the change lets through");
    // (In the fork filing onto the owner's own other account is no send, nor is its undo.)
    assert!(!undo_asks_send, "the undo asks no send");
    // (In the fork the change itself deletes no mail and runs unasked.)
    assert_eq!(class, Access::Safe, "{what}");
}

/// The same for the time zone, which needs no grant otherwise: a rule before the one that moves
/// mail onto another server reads the days ("received on or after") and puts on the category the
/// moving rule's exception looks for, so `view.timeZone` is asked about (#566).
#[test]
fn a_zone_change_read_by_a_rule_before_one_onto_another_server_is_asked_as_a_send() {
    use crate::agent::{Access, Verdict, check, classify};
    let (mut s, account, _, _) = session();
    s.clock.zone = Some(mailcraft_time::Zone::named("Europe/London").unwrap());
    run(&mut s, "view.timeZone", json!({"zone": "Europe/London"}));
    let elsewhere = elsewhere(&mut s);
    run(
        &mut s,
        "rules.add",
        json!({"name": "Recent", "account": account, "server": false,
        "conditions": [{"type": "receivedBetween", "value": {"from": "2026-11-11"}}], "actions": [{"type": "categorize", "value": "Keep"}]}),
    );
    run(
        &mut s,
        "rules.add",
        json!({"name": "Away", "account": account, "server": false,
        "conditions": [{"type": "subjectContains", "value": "report"}],
        "exceptions": [{"type": "category", "value": "Keep"}], "actions": [{"type": "moveTo", "value": elsewhere}]}),
    );
    let recent = s.mailbox.rules.iter().find(|r| r.name == "Recent").unwrap().id;
    // (In the fork none of these changes deletes mail or files it into a shared mailbox: they all
    // run unasked, the zone changes too, though they let more mail reach Away.)
    assert_eq!(classify(&s, "rules.enable", &json!({"id": recent, "value": false})), Access::Safe);
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    // 23:30 UTC on 10 November: the 10th in London, the 11th in Tokyo.
    let at = 1_794_353_400;
    let report = |s: &mut Session| {
        let m = Message { folder: inbox, account, subject: "Monthly report".into(), received: at, date: at, ..Default::default() };
        let id = s.mailbox.add_message(m).unwrap();
        let clock = s.rule_clock();
        s.mailbox.apply_rules(id, &clock);
        id
    };
    let tokyo = json!({"zone": "Asia/Tokyo"});
    let verdict = check(&s, "view.timeZone", &tokyo, &[]);
    // In Tokyo it is the 11th, so Recent puts Keep on it; the agent moves the zone back to London.
    run(&mut s, "view.timeZone", tokyo);
    let kept = report(&mut s);
    assert_eq!(s.mailbox.message(kept).map(|m| m.folder), Some(inbox), "Recent puts Keep on it in Tokyo");
    let london = json!({"zone": "Europe/London"});
    let back = check(&s, "view.timeZone", &london, &[]);
    run(&mut s, "view.timeZone", london);
    let gone = report(&mut s);
    assert_ne!(s.mailbox.message(gone).map(|m| m.folder), Some(inbox), "what the change lets through");
    assert_eq!(back, Verdict::Run, "the agent's zone change that lets more mail reach Away");
    assert_eq!(verdict, Verdict::Run, "so does the one to Tokyo");
}

/// The same in any folder: an agent's undo (asked as nothing) puts an attachment back on a
/// message while the owner is asked about Run Rules Now. It keeps its id and its marks, but the
/// rules read it otherwise, and the yes runs nothing (#566).
#[test]
fn an_undo_while_run_rules_now_is_asked_doesnt_ride_the_yes() {
    use crate::agent::bind::Shown;
    use crate::agent::{Access, Verdict, check, classify};
    let (mut s, _, local, news) = session();
    let inbox = s.mailbox.folder_of_kind(local, FolderKind::Inbox).unwrap();
    run(
        &mut s,
        "rules.add",
        json!({"name": "Big files", "account": local, "conditions": [{"type": "hasAttachment"}], "actions": [{"type": "moveTo", "value": news}]}),
    );
    let file = mailcraft_model::Attachment {
        name: "a.pdf".into(),
        mime: "application/pdf".into(),
        data: std::sync::Arc::new(vec![1, 2, 3]),
        ..Default::default()
    };
    let m = s
        .mailbox
        .add_message(Message { folder: inbox, account: local, subject: "Plans".into(), attachments: vec![file], ..Default::default() })
        .unwrap();
    // The owner took its file off before (and so the rule leaves it alone).
    run(&mut s, "mail.removeAttachment", json!({"id": m, "index": 0}));
    assert!(!s.mailbox.message(m).unwrap().has_attachments());
    let params = json!({"folder": inbox});
    // (In the fork Run Rules Now that files mail onto the server of another of the owner's own
    // accounts runs without asking; a question shown about it, as the owner's window shows one,
    // is still held to what it showed.)
    assert_eq!(check(&s, "rules.run", &params, &[]), Verdict::Run);
    let what = crate::agent::describe(&s, "rules.run", &params);
    let shown = Shown::new(&s, "rules.run", &params, &what).unwrap();
    // While the question is up, the agent undoes, unasked.
    let class = classify(&s, "edit.undo", &json!({}));
    let verdict = check(&s, "edit.undo", &json!({}), &[]);
    s.agent = Some(Vec::new());
    let undone = s.run("edit.undo", &json!({}));
    s.agent = None;
    assert_eq!((class, verdict), (Access::Safe, Verdict::Run), "{undone:?}");
    assert!(s.mailbox.message(m).is_some_and(|m| m.has_attachments()), "the file is back: {undone:?}");
    assert!(shown.check(&s, "rules.run", &params).is_err(), "the yes runs: {what}");
}

/// An agent's Run Rules Now over the Archive is asked as a send, naming the rule "Tidy" ("has the
/// category Bin": move it onto another account's server), which leaves "Tax return" (tagged
/// "Trash" by another program) alone. While the question is up the owner renames Bin to Trash in
/// the window, which rewrites Tidy to take "Bin or Trash": the yes then runs nothing (#566).
#[test]
fn a_rename_while_run_rules_now_is_asked_doesnt_ride_the_yes() {
    use crate::agent::bind::Shown;
    use crate::agent::{Verdict, check};
    let (mut s, account, _, _) = session();
    run(&mut s, "category.set", json!({"name": "Bin", "color": "#2E8B57", "account": account}));
    let elsewhere = elsewhere(&mut s);
    run(
        &mut s,
        "rules.add",
        json!({"server": false, "name": "Tidy", "account": account,
            "conditions": [{"type": "category", "value": "Bin"}], "actions": [{"type": "moveTo", "value": elsewhere}]}),
    );
    let archive = s.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
    let tagged = s.mailbox.add_message(Message { folder: archive, subject: "Tax return".into(), ..Default::default() }).unwrap();
    s.mailbox.message_mut(tagged).unwrap().categories = vec!["Trash".into()];
    let params = json!({"folder": archive});
    // (In the fork Run Rules Now that files mail onto the server of another of the owner's own
    // accounts runs without asking; a question shown about it, as the owner's window shows one,
    // is still held to what it showed.)
    assert_eq!(check(&s, "rules.run", &params, &[]), Verdict::Run);
    let what = crate::agent::describe(&s, "rules.run", &params);
    let shown = Shown::new(&s, "rules.run", &params, &what).unwrap();
    let rename = json!({"from": "Bin", "to": "Trash", "account": account});
    let renamed = s.run("category.rename", &rename);
    assert!(renamed.is_ok(), "{renamed:?}");
    let reach = shown.check(&s, "rules.run", &params);
    assert!(reach.as_ref().is_err_and(|e| e.contains("the rules `rules.run` was asked about were changed")), "the yes runs: {reach:?}");
}

/// The same with `--allow settings`: a stop rule above "Tidy" keeps a contract out of its reach
/// when the owner is asked; switching it off meanwhile (which an agent is asked about, as a send)
/// leaves the yes running nothing.
#[test]
fn a_stop_rule_switched_off_while_run_rules_now_is_asked_doesnt_ride_the_yes() {
    use crate::agent::bind::Shown;
    use crate::agent::{Class, Verdict, check};
    let (mut s, account, _, _) = session();
    let elsewhere = elsewhere(&mut s);
    let keep = run(
        &mut s,
        "rules.add",
        json!({"server": false, "name": "Contracts", "account": account, "stop": true,
            "conditions": [{"type": "subjectContains", "value": "Contract"}], "actions": [{"type": "markRead"}]}),
    )["id"]
        .as_u64()
        .unwrap();
    run(
        &mut s,
        "rules.add",
        json!({"server": false, "name": "Tidy", "account": account,
            "conditions": [{"type": "fromContains", "value": "example.org"}], "actions": [{"type": "moveTo", "value": elsewhere}]}),
    );
    let archive = s.mailbox.folder_of_kind(account, FolderKind::Archive).unwrap();
    s.mailbox
        .add_message(Message { folder: archive, from: Address::new("Ada", "ada@example.org"), subject: "Contract".into(), ..Default::default() })
        .unwrap();
    let allow = [Class::Settings];
    let params = json!({"folder": archive});
    // (In the fork neither the run nor switching the stop rule off deletes mail: both run
    // unasked; a question shown about the run is still held to what it showed.)
    assert_eq!(check(&s, "rules.run", &params, &allow), Verdict::Run);
    let what = crate::agent::describe(&s, "rules.run", &params);
    let shown = Shown::new(&s, "rules.run", &params, &what).unwrap();
    let off = json!({"id": keep, "value": false});
    assert_eq!(check(&s, "rules.enable", &off, &allow), Verdict::Run, "lets more mail reach Tidy");
    let switched = s.run("rules.enable", &off);
    assert!(switched.is_ok(), "{switched:?}");
    assert!(shown.check(&s, "rules.run", &params).is_err(), "the yes runs past the stop rule switched off");
}

/// Always Move's question names whose mail the rule kept here is for, and the yes makes it for that
/// account: a move of the message onto this computer meanwhile changes the question (#566).
#[test]
fn always_move_question_names_whose_mail_and_the_yes_keeps_to_it() {
    use crate::agent::bind::{Reach, Shown};
    use crate::agent::{Verdict, check, describe};
    let (mut s, account, local, _) = session();
    // A folder on this computer: the rule stays here, and puts nothing onto another server.
    let kept = s.mailbox.folder_of_kind(local, FolderKind::Archive).unwrap();
    let m = arriving(&mut s, account, "news@example.org", "Weekly");
    // The window shows another folder than the message's.
    run(&mut s, "folder.select", json!({"id": kept}));
    // (Any command since, as in the window, which runs them all the time.)
    run(&mut s, "mail.markRead", json!({"ids": [m]}));
    // (The window lists the folder in view, every frame.)
    let _ = s.rows();
    let params = json!({"id": m, "folder": kept});
    // (In the fork a rule that deletes no mail is made unasked; a question shown about it, as the
    // owner's window shows one, is still held to what it showed.)
    assert_eq!(check(&s, "rules.fromMessage", &params, &[]), Verdict::Run);
    let what = describe(&s, "rules.fromMessage", &params);
    let shown = Shown::new(&s, "rules.fromMessage", &params, &what).unwrap();
    // An agent's unasked move of the message onto this computer, while the question is up.
    let local_inbox = s.mailbox.folder_of_kind(local, FolderKind::Inbox).unwrap();
    assert_eq!(check(&s, "mail.move", &json!({"ids": [m], "folder": local_inbox}), &[]), Verdict::Run);
    let (sel, view) = (s.sel.clone(), s.view.clone());
    run(&mut s, "mail.move", json!({"ids": [m], "folder": local_inbox}));
    assert!(s.sel == sel, "the window's selection is as the question had it: {sel:?} then, {:?} now", s.sel);
    assert!(s.view == view, "the window's view is as the question had it");
    let still = shown.check(&s, "rules.fromMessage", &params);
    let made = run(&mut s, "rules.fromMessage", params.clone())["id"].as_u64().unwrap();
    let whose = rule(&s, made).account;
    assert!(
        still != Ok(Reach::All) || whose == account,
        "the yes made the rule for account {whose}, not {account} the question was about; the text was the same: {}",
        describe(&s, "rules.fromMessage", &params) == what
    );
}

/// Always Move's question says whose mail the rule kept here is for (#566).
#[test]
fn always_move_question_says_whose_mail() {
    use crate::agent::{Verdict, check, describe};
    let (mut s, account, local, _) = session();
    let kept = s.mailbox.folder_of_kind(local, FolderKind::Archive).unwrap();
    let m = arriving(&mut s, account, "news@example.org", "Weekly");
    let params = json!({"id": m, "folder": kept});
    // (In the fork such a rule is made unasked; the question shown about it says whose mail.)
    assert_eq!(check(&s, "rules.fromMessage", &params, &[]), Verdict::Run);
    let what = describe(&s, "rules.fromMessage", &params);
    assert!(what.contains("for the mail of"), "the question doesn't say whose mail: {what}");
}

/// an agent's own change to the Safe or Blocked Senders that lets more mail
/// through to the rules, beside a rule that moves that mail onto another account's server, is
/// asked as a send;
/// one that lets less through isn't.
#[test]
fn an_agents_change_to_the_lists_beside_a_rule_onto_another_server_is_asked_as_a_send() {
    use crate::agent::{Access, classify};
    let (mut s, account, _, _) = session();
    let elsewhere = elsewhere(&mut s);
    add(&mut s, account, "Away", json!([{"type": "fromContains", "value": "zoe"}]), json!([{"type": "moveTo", "value": elsewhere}]));
    let junk = s.mailbox.folder_of_kind(account, FolderKind::Junk).unwrap();
    let from_zoe = s
        .mailbox
        .add_message(Message { account, folder: junk, from: Address::new("Zoe", "zoe@example.org"), subject: "Offer".into(), ..Default::default() })
        .unwrap();
    s.mailbox_changed();
    run(&mut s, "junk.add", json!({"list": "blocked", "entry": "zoe@example.org", "account": account}));
    // (In the fork a change to the Safe or Blocked Senders deletes no mail: Safe, whether or not it
    // lets more mail reach a rule filing onto another of the owner's servers.)
    let mut wrong = Vec::new();
    for (id, params) in [
        ("junk.remove", json!({"list": "blocked", "entry": "zoe@example.org", "account": account})),
        ("junk.add", json!({"list": "safe", "entry": "zoe@example.org", "account": account})),
        ("junk.neverBlockSender", json!({"ids": [from_zoe]})),
        ("junk.neverBlockDomain", json!({"ids": [from_zoe]})),
        ("junk.add", json!({"list": "blocked", "entry": "bob@example.org", "account": account})),
    ] {
        let class = classify(&s, id, &params);
        if class != Access::Safe {
            wrong.push(format!("{id} {params}: {class:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A change to the Safe or Blocked Senders asked as a send for a rule beside it that puts mail
/// onto another server is still a change of settings (#566), as a rule call is (#661): `send`
/// alone doesn't run it.
#[test]
fn a_junk_change_asked_as_a_send_needs_settings_too() {
    use crate::agent::{Class, Verdict, check};
    let (mut s, account, _, _) = session();
    let elsewhere = elsewhere(&mut s);
    add(&mut s, account, "Away", json!([{"type": "fromContains", "value": "zoe"}]), json!([{"type": "moveTo", "value": elsewhere}]));
    run(&mut s, "junk.add", json!({"list": "blocked", "entry": "zoe@example.org", "account": account}));
    let params = json!({"list": "blocked", "entry": "zoe@example.org", "account": account});
    // (In the fork the change is asked as nothing: no send, so no settings beside it either.)
    assert_eq!(check(&s, "junk.remove", &params, &[]), Verdict::Run);
    assert!(crate::agent::also(&s, "junk.remove", &params, Class::Send).contains(&Class::Settings), "were it asked as a send");
}

// #1177 review. Invariant: what counts as on the server is what went there and was taken (or what
// a download said); a change made here after it went stays to be sent, and a refusal puts back
// only what went.

/// The rules of `account` in their order here, each with its place.
fn places(s: &Session, account: Id) -> Vec<(String, i32)> {
    let order = s.mailbox.rules_in_order(account);
    order.iter().map(|i| &s.mailbox.rules[*i]).map(|r| (r.name.clone(), r.server.as_ref().map_or(0, |s| s.sequence))).collect()
}

/// Move Up or Move Down on the rule called `name`.
fn step(s: &mut Session, name: &str, direction: &str) -> Value {
    let id = s.mailbox.rules.iter().find(|r| r.name == name).unwrap().id;
    run(s, "rules.move", json!({"id": id, "direction": direction}))
}

fn rule_id(s: &Session, name: &str) -> Id {
    s.mailbox.rules.iter().find(|r| r.name == name).unwrap().id
}

#[test]
fn a_rule_the_server_locks_moves_and_goes_back_if_the_server_wont_have_it() {
    let pairs = |list: &[(&str, i32)]| list.iter().map(|(n, p)| (n.to_string(), *p)).collect::<Vec<_>>();
    let start = || {
        let (mut s, account, _, _) = session();
        let rules =
            vec![remote("i", "Invoices", 1), RemoteRule { read_only: true, ..remote("p", "Company policy", 2) }, remote("n", "Newsletters", 3)];
        merge_rules(&mut s.mailbox, &download(account, rules)).unwrap();
        (s, account)
    };
    // Down on the locked rule, or Up on the one under it: the two change places, as any two do.
    for (name, direction) in [("Company policy", "down"), ("Newsletters", "up")] {
        let (mut s, account) = start();
        assert_eq!(step(&mut s, name, direction)["moved"], true);
        assert_eq!(places(&s, account), pairs(&[("Invoices", 1), ("Newsletters", 2), ("Company policy", 3)]), "{name}");
        // The locked rule's place goes first, said to be one the server may not have; the other's after.
        let ops = rule_upload(&s.mailbox, account).unwrap().ops;
        let told: Vec<(&str, Option<i32>, Option<bool>, bool)> = ops.iter().map(|op| (op.id.as_str(), op.sequence, op.enabled, op.locked)).collect();
        assert_eq!(told, [("p", Some(3), None, true), ("n", Some(2), None, false)], "{name}");
    }

    // The server has it: both stand where they were put, and stay there when it is read again.
    let (mut s, account) = start();
    step(&mut s, "Company policy", "down");
    all_taken(&mut s, account);
    assert!(rule_upload(&s.mailbox, account).unwrap().ops.is_empty());
    let back = vec![remote("i", "Invoices", 1), remote("n", "Newsletters", 2), RemoteRule { read_only: true, ..remote("p", "Company policy", 3) }];
    merge_rules(&mut s.mailbox, &download(account, back)).unwrap();
    assert_eq!(places(&s, account), pairs(&[("Invoices", 1), ("Newsletters", 2), ("Company policy", 3)]));

    // It doesn't: the host stops there, and the rule goes back to where the server has it, the one
    // it changed places with too (its place wasn't sent); it is said, and nothing is sent again.
    let (mut s, account) = start();
    step(&mut s, "Company policy", "down");
    let refused = RuleOutcome {
        kind: RuleOpKind::Update,
        rule: rule_id(&s, "Company policy"),
        id: "p".into(),
        result: RuleResult::Refused,
        sequence: Some(3),
        status: 403,
        error: "the server doesn't let this rule be moved".into(),
        ..Default::default()
    };
    let merged = apply_rule_changes(&mut s, &answered(account, vec![refused])).unwrap();
    assert_eq!(merged.messages.len(), 1);
    assert!(merged.messages[0].contains("didn't let the rule \"Company policy\" be moved"), "{:?}", merged.messages);
    assert_eq!(places(&s, account), pairs(&[("Invoices", 1), ("Company policy", 2), ("Newsletters", 3)]));
    assert!(rule_upload(&s.mailbox, account).unwrap().ops.is_empty());
    // It is still never switched on or off here.
    let id = rule_id(&s, "Company policy");
    assert!(s.run("rules.enable", &json!({"id": id, "value": false})).is_err());

    // A refusal said of it when it wasn't moved (no host sends one) puts nobody else's place back.
    let (mut s, account, _, _) = session();
    let rules = vec![remote("i", "Invoices", 1), remote("n", "Newsletters", 2), RemoteRule { read_only: true, ..remote("p", "Company policy", 3) }];
    merge_rules(&mut s.mailbox, &download(account, rules)).unwrap();
    step(&mut s, "Newsletters", "up");
    let odd = RuleOutcome {
        kind: RuleOpKind::Update,
        rule: rule_id(&s, "Company policy"),
        id: "p".into(),
        result: RuleResult::Refused,
        ..Default::default()
    };
    let merged = apply_rule_changes(&mut s, &answered(account, vec![odd])).unwrap();
    assert!(merged.messages.iter().all(|m| !m.contains("be moved")), "{:?}", merged.messages);
    assert_eq!(places(&s, account), pairs(&[("Newsletters", 1), ("Invoices", 2), ("Company policy", 3)]));
}

/// A change to another rule, waiting behind a locked rule's move that the server refuses, isn't
/// lost with the move: it goes at the next Send/Receive, the only change still to go.
#[test]
fn a_change_behind_a_refused_locked_move_goes_next_time() {
    let (mut s, account, _, _) = session();
    let rules = vec![remote("i", "Invoices", 1), RemoteRule { read_only: true, ..remote("p", "Company policy", 2) }, remote("n", "Newsletters", 3)];
    merge_rules(&mut s.mailbox, &download(account, rules)).unwrap();
    step(&mut s, "Company policy", "down");
    let invoices = rule_id(&s, "Invoices");
    run(&mut s, "rules.edit", json!({"id": invoices, "name": "Bills"}));
    // The locked rule's place goes first; the host stops at its refusal, before the rest.
    let ops = rule_upload(&s.mailbox, account).unwrap().ops;
    assert_eq!(ops.first().map(|op| (op.id.as_str(), op.locked)), Some(("p", true)));
    let refused = RuleOutcome {
        kind: RuleOpKind::Update,
        rule: rule_id(&s, "Company policy"),
        id: "p".into(),
        result: RuleResult::Refused,
        sequence: Some(3),
        status: 403,
        error: "the server doesn't let this rule be moved".into(),
        ..Default::default()
    };
    apply_rule_changes(&mut s, &answered(account, vec![refused])).unwrap();
    let ops = rule_upload(&s.mailbox, account).unwrap().ops;
    let told: Vec<(&str, Option<i32>, Option<&str>)> =
        ops.iter().map(|op| (op.id.as_str(), op.sequence, op.body.as_ref().map(|b| b.name.as_str()))).collect();
    assert_eq!(told, [("i", None, Some("Bills"))]);
}
