// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! ControlD: the resolvers' ladder, Dragonfly's answers, a link's icon and a row's label.

use crate::controld::*;

fn category(id: u32, name: &str, label: &str, dangerous: bool, sensitive: bool) -> Category {
    Category {
        id,
        name: name.into(),
        confidence: 0.9,
        confidence_label: label.into(),
        dangerous,
        sensitive,
        reasoning: String::new(),
        group: Some("commerce".into()),
    }
}

fn dragonfly(categories: Vec<Category>) -> Verdict {
    Verdict { blocked: None, categories, pending: false }
}

fn blocked(security: Security) -> Verdict {
    Verdict { blocked: Some(security), categories: Vec::new(), pending: false }
}

fn named(label: Option<Label>) -> Option<(String, Severity)> {
    label.map(|l| (if l.name.is_empty() { format!("{:?}", l.security) } else { l.name }, l.severity))
}

#[test]
fn the_first_resolver_that_blocks_names_the_category() {
    assert_eq!(ladder([false, false, false, false]), None);
    // doubleclick.net, as probed: resolved on p1, blocked from p2 on, and by family (ads).
    assert_eq!(ladder([false, true, true, true]), Some(Security::Ads));
    assert_eq!(ladder([true, true, true, true]), Some(Security::Malware));
    assert_eq!(ladder([false, false, true, false]), Some(Security::Social));
    // Only family: adult.
    assert_eq!(ladder([false, false, false, true]), Some(Security::Adult));
    // An adult social network: adult matters more.
    assert_eq!(ladder([false, false, true, true]), Some(Security::Adult));
    assert_eq!(RESOLVERS.map(Security::resolver), ["p1", "p2", "p3", "family"]);
}

#[test]
fn severities_are_ordered_as_the_spec_says() {
    assert!(Severity::Dangerous > Severity::Sensitive);
    assert!(Severity::Sensitive > Severity::Ads);
    assert!(Severity::Ads > Severity::Social);
    assert!(Severity::Social > Severity::Neutral);
}

#[test]
fn dragonfly_complete_pending_failed_and_limited() {
    let complete = br#"{"body":{"features":{"classification":{"categories":[
        {"confidence":0.99,"confidenceLabel":"high","dangerous":false,"id":1003,"name":"Computers and Internet","reasoning":"Official GitHub platform.","sensitive":false},
        {"confidence":0.94,"confidenceLabel":"high","dangerous":false,"id":"1080","name":"SaaS and B2B","reasoning":"Hosted\nsoftware.","sensitive":false},
        {"confidence":0.5,"name":"no id"}],"collectedAt":"2026-12-03T17:23:10Z"}},"status":"complete"},"success":true}"#;
    let Dragonfly::Complete(list) = parse_dragonfly(200, complete) else { panic!("complete") };
    assert_eq!(list.len(), 2);
    assert_eq!((list[0].id, list[0].name.as_str(), list[0].confidence_label.as_str()), (1003, "Computers and Internet", "high"));
    assert_eq!(list[1].id, 1080);
    assert_eq!(list[1].reasoning, "Hosted software.");

    assert_eq!(parse_dragonfly(200, br#"{"body":{"features":{},"status":"in_progress"},"success":true}"#), Dragonfly::Pending);
    assert_eq!(parse_dragonfly(200, br#"{"body":{"status":"error"},"success":false}"#), Dragonfly::Failed);
    // Another check failed (the screenshot), the classification stands.
    let errored = br#"{"body":{"features":{"classification":{"categories":[
        {"confidence":0.97,"confidenceLabel":"high","id":1100,"name":"Shopping"}]},"screenshot":{"collectedAt":"2026-12-04T12:00:05Z"}},"status":"error"},"success":true}"#;
    let Dragonfly::Complete(list) = parse_dragonfly(200, errored) else { panic!("error with a classification") };
    assert_eq!((list.len(), list[0].name.as_str()), (1, "Shopping"));
    assert_eq!(parse_dragonfly(200, br#"{"body":{"features":{"classification":{"categories":[]}},"status":"error"}}"#), Dragonfly::Failed);
    assert_eq!(parse_dragonfly(500, complete), Dragonfly::Failed);
    assert_eq!(parse_dragonfly(200, b"<html>"), Dragonfly::Failed);

    assert_eq!(parse_dragonfly(429, br#"{"error":{"resetAt":1796000000}}"#), Dragonfly::Limited(Some(1_796_000_000)));
    assert_eq!(parse_dragonfly(429, br#"{"error":{"resetAt":1796000000000}}"#), Dragonfly::Limited(Some(1_796_000_000)));
    assert_eq!(parse_dragonfly(429, br#"{"error":{"resetAt":"2026-12-03T18:00:00.123Z"}}"#), Dragonfly::Limited(Some(1_796_320_800)));
    assert_eq!(parse_dragonfly(429, br#"{"error":{"resetAt":"soon"}}"#), Dragonfly::Limited(None));
    assert_eq!(parse_dragonfly(429, b""), Dragonfly::Limited(None));
}

#[test]
fn groupings_give_each_category_its_group() {
    let body = br#"{"body":{"groupings":[{"categoryIds":[1002,1007],"id":"media","name":"Arts"},{"categoryIds":[1005],"id":"commerce"},{"categoryIds":[1]}]},"success":true}"#;
    let groups = parse_groupings(body);
    assert_eq!(groups.get(&1007).map(String::as_str), Some("media"));
    assert_eq!(groups.get(&1005).map(String::as_str), Some("commerce"));
    assert_eq!(groups.len(), 3);
    assert!(parse_groupings(b"nonsense").is_empty());
}

#[test]
fn a_domain_is_labelled_by_its_block_else_its_surest_category() {
    // Dragonfly's top category; one it isn't sure of, or "Unclassified", says nothing.
    let shop = dragonfly(vec![category(1005, "Shopping", "high", false, false)]);
    assert_eq!(named(shop.label()), Some(("Shopping".into(), Severity::Neutral)));
    assert_eq!(dragonfly(vec![category(1005, "Shopping", "low", false, false)]).label(), None);
    assert_eq!(dragonfly(vec![category(0, "Unclassified", "high", false, false)]).label(), None);
    // A dangerous category below a harmless top one still counts.
    let mixed = dragonfly(vec![category(1019, "Business", "high", false, false), category(2001, "Phishing", "medium", true, false)]);
    assert_eq!(named(mixed.label()), Some(("Phishing".into(), Severity::Dangerous)));
    // A block is named by Dragonfly when it says as much, else by the resolver.
    let mut phishing = mixed.clone();
    phishing.blocked = Some(Security::Malware);
    assert_eq!(named(phishing.label()), Some(("Phishing".into(), Severity::Dangerous)));
    assert_eq!(named(blocked(Security::Social).label()), Some(("Some(Social)".into(), Severity::Social)));
    let mut facebook = dragonfly(vec![category(1085, "Social Networking", "high", false, false)]);
    facebook.blocked = Some(Security::Social);
    assert_eq!(facebook.label().map(|l| (l.name, l.security)), Some((String::new(), Some(Security::Social))));
    assert_eq!(Verdict::default().label(), None);
}

#[test]
fn a_links_icon_is_its_security_category_else_its_group() {
    assert_eq!(blocked(Security::Malware).icon(), Some(Icon::Danger));
    assert_eq!(blocked(Security::Adult).icon(), Some(Icon::Adult));
    assert_eq!(blocked(Security::Ads).icon(), Some(Icon::Ads));
    assert_eq!(blocked(Security::Social).icon(), Some(Icon::Social));
    assert_eq!(dragonfly(vec![category(1006, "Adult", "high", false, true)]).icon(), Some(Icon::Adult));
    assert_eq!(dragonfly(vec![category(1005, "Shopping", "high", false, false)]).icon(), Some(Icon::Group("commerce".into())));
    assert_eq!(Verdict { pending: true, ..Default::default() }.icon(), None);
}

#[test]
fn a_rows_label_is_raised_only_by_links_that_matter() {
    let shop = dragonfly(vec![category(1005, "Shopping", "high", false, false)]);
    let facebook = blocked(Security::Social);
    let tracker = blocked(Security::Ads);
    let phishing = dragonfly(vec![category(2001, "Phishing", "high", true, false)]);
    let adult = blocked(Security::Adult);

    // A shop's newsletter with a Facebook button by its signature and a tracking redirector: Shopping.
    assert_eq!(named(row_label(Some(&shop), [&facebook, &tracker])), Some(("Shopping".into(), Severity::Neutral)));
    // Mail from facebook.com itself: Social.
    assert_eq!(named(row_label(Some(&facebook), [&shop])).map(|(_, s)| s), Some(Severity::Social));
    // Any mail with a phishing link: Phishing.
    assert_eq!(named(row_label(Some(&shop), [&facebook, &phishing])), Some(("Phishing".into(), Severity::Dangerous)));
    assert_eq!(named(row_label(None, [&phishing])), Some(("Phishing".into(), Severity::Dangerous)));
    // An adult link raises a neutral sender, but not a dangerous one.
    assert_eq!(row_label(Some(&shop), [&adult]).map(|l| l.severity), Some(Severity::Sensitive));
    assert_eq!(named(row_label(Some(&phishing), [&adult])), Some(("Phishing".into(), Severity::Dangerous)));
    // Social or ads links alone, with no sender verdict: nothing.
    assert_eq!(row_label(None, [&facebook, &tracker, &shop]), None);
    assert_eq!(row_label(None, []), None);
}

#[test]
fn links_are_asked_about_by_their_registrable_domain() {
    assert_eq!(link_sites("https://news.bbc.co.uk/path?q=1"), ["bbc.co.uk"]);
    assert_eq!(link_sites("https://WWW.Facebook.com/shop"), ["facebook.com"]);
    // A tracking redirector is itself, not where it leads.
    assert_eq!(link_sites("https://click.mailer.example/r?u=https%3A%2F%2Fevil.example%2F"), ["mailer.example"]);
    assert!(link_sites("mailto:someone@example.org").is_empty());
    assert!(link_sites("https://192.0.2.1/login").is_empty());
    assert!(link_sites("not a link").is_empty());
}

#[test]
fn answers_are_kept_for_as_long_as_the_spec_says() {
    let now = 1_796_000_000;
    let groups = std::collections::HashMap::from([(1005, "commerce".to_string())]);
    let mut kept = Kept::default();
    assert!(kept.resolvers_due(now) && kept.dragonfly_due(now));

    // The resolvers: a day; a failure is asked again after half an hour.
    kept.resolved(now, Some([false, true, true, true]));
    assert_eq!(kept.blocked, Some(Security::Ads));
    assert!(!kept.resolvers_due(now + RESOLVERS_KEPT - 1) && kept.resolvers_due(now + RESOLVERS_KEPT));
    kept.resolved(now + RESOLVERS_KEPT, None);
    assert_eq!(kept.blocked, Some(Security::Ads), "an old answer still counts");
    assert!(!kept.resolvers_due(now + RESOLVERS_KEPT + 60) && kept.resolvers_due(now + RESOLVERS_KEPT + FAILED_AGAIN));

    // Dragonfly still classifying: asked again in a few minutes, and shown as pending meanwhile.
    assert_eq!(kept.classified(now, Dragonfly::Pending, &groups), None);
    assert!(kept.verdict(now + 60).pending);
    assert!(!kept.dragonfly_due(now + 60) && kept.dragonfly_due(now + PENDING_AGAIN));
    // Classified: kept 30 days, with each category's grouping.
    let shop = Category {
        id: 1005,
        name: "Shopping".into(),
        confidence: 0.9,
        confidence_label: "high".into(),
        dangerous: false,
        sensitive: false,
        reasoning: String::new(),
        group: None,
    };
    kept.classified(now + PENDING_AGAIN, Dragonfly::Complete(vec![shop]), &groups);
    let verdict = kept.verdict(now + PENDING_AGAIN);
    assert!(!verdict.pending);
    assert_eq!(verdict.categories[0].group.as_deref(), Some("commerce"));
    assert!(!kept.dragonfly_due(now + DRAGONFLY_KEPT) && kept.dragonfly_due(now + PENDING_AGAIN + DRAGONFLY_KEPT));

    // A 429: Dragonfly isn't asked until the time it gave, or for a while when it gave none.
    assert_eq!(kept.classified(now, Dragonfly::Limited(Some(now + 600)), &groups), Some(now + 600));
    assert_eq!(kept.classified(now, Dragonfly::Limited(None), &groups), Some(now + LIMITED_FOR));
    assert_eq!(kept.classified(now, Dragonfly::Limited(Some(now - 5)), &groups), Some(now + LIMITED_FOR));

    // Still classifying after an hour: given up on, and asked again as a failure would be.
    let mut slow = Kept::default();
    slow.classified(now, Dragonfly::Pending, &groups);
    slow.classified(now + PENDING_GIVEN_UP, Dragonfly::Pending, &groups);
    assert!(!slow.verdict(now + PENDING_GIVEN_UP).pending);
    assert!(!slow.dragonfly_due(now + PENDING_GIVEN_UP + PENDING_AGAIN));
    assert!(slow.dragonfly_due(now + PENDING_GIVEN_UP + FAILED_AGAIN));
    // A failure: asked again after half an hour.
    let mut failed = Kept::default();
    failed.classified(now, Dragonfly::Failed, &groups);
    assert!(!failed.dragonfly_due(now + 60) && failed.dragonfly_due(now + FAILED_AGAIN));
}

#[test]
fn the_least_used_domains_go_first() {
    let mut file = KeptFile::default();
    for n in 0..MAX_KEPT + 3 {
        file.domains.insert(format!("d{n}"), Kept { used_at: i64::try_from(n).unwrap(), ..Default::default() });
    }
    file.trim();
    assert_eq!(file.domains.len(), MAX_KEPT);
    assert!(!file.domains.contains_key("d0") && !file.domains.contains_key("d2") && file.domains.contains_key("d3"));
    let json = serde_json::to_string(&file).unwrap();
    assert_eq!(serde_json::from_str::<KeptFile>(&json).unwrap(), file);
}
