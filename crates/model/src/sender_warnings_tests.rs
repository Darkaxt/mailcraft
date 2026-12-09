// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sender warnings: each rule, when it says something and, as much, when it says nothing.
//!
//! The people, hosts and addresses are invented.

use proptest::prelude::*;

use crate::auth_results::{Failed, failed_check};
use crate::confusables::skeleton;
use crate::sender_warnings::{Facts, FactsBuilder, Level, NameReason, Warning, banner_level, check, link_mismatches, link_targets, sender_domain};
use crate::{Account, AccountKind, Address, FolderKind, Message, Security, Server};

fn imap(email: &str, name: &str) -> Account {
    Account {
        kind: AccountKind::Imap,
        email: email.into(),
        display_name: name.into(),
        incoming: Some(Server { host: "imap.lumen.example".into(), port: 993, security: Security::Tls }),
        ..Account::default()
    }
}

/// Avery at Lumen, who knows Maya (a contact), Dev at example.org and Lin at Harbor Works (both
/// written to).
fn facts() -> Facts {
    let me = imap("avery@lumen.example", "Avery Quinn");
    let mut b = FactsBuilder::default().accounts([&me]);
    b.known("maya@lumen.example", "Maya Okafor");
    b.known("dev.patel@example.org", "Dev Patel");
    b.known("lin.zhao@harborworks.example", "Lin Zhao");
    b.known("friend@gmail.com", "Sam Friend");
    b.build()
}

fn from(name: &str, email: &str) -> Message {
    Message { from: Address::new(name, email), uid: 3, ..Message::default() }
}

fn with_results(mut m: Message, value: &str) -> Message {
    // Above the hop at which the server took the message in, where it writes its own.
    let intake = "from mail.sender.example (mail.sender.example [198.51.100.7]) by mx.lumen.example with ESMTPS id 1";
    m.headers = vec![("Authentication-Results".into(), value.into()), ("Received".into(), intake.into())];
    m.hops_kept = true;
    m
}

fn warnings(m: &Message) -> Vec<Warning> {
    check(m, Some(&imap("avery@lumen.example", "Avery Quinn")), Some(FolderKind::Inbox), &facts(), None::<Vec<(&str, &str)>>)
}

fn kinds(m: &Message) -> Vec<&'static str> {
    warnings(m).iter().map(Warning::kind).collect()
}

// ---- failed check ----

#[test]
fn a_dmarc_fail_from_the_own_server_is_a_warning() {
    let account = imap("avery@lumen.example", "Avery Quinn");
    let m =
        with_results(from("Shop", "news@shop.example"), "mx.lumen.example; spf=pass smtp.mailfrom=shop.example; dmarc=fail header.from=shop.example");
    assert_eq!(failed_check(Some(&account), &m), Some(Failed::Dmarc));
    // A clause that names no header.from judged the From: it had.
    let m = with_results(from("Shop", "news@shop.example"), "mx.lumen.example; dmarc=fail action=quarantine");
    assert_eq!(failed_check(Some(&account), &m), Some(Failed::Dmarc));
    assert_eq!(kinds(&m), ["failedCheck", "external"]);
    // Exchange Online's, with its id above the hop where it took the mail in (AU3-V5).
    let microsoft = Account { kind: AccountKind::Microsoft, ..account.clone() };
    let mut m = with_results(
        from("Shop", "news@shop.example"),
        "mx.microsoft.com 1; spf=fail smtp.mailfrom=shop.example; dmarc=fail action=oreject header.from=shop.example",
    );
    m.headers.push(("Received".into(), "from mail.shop.example (192.0.2.1) by A1.mail.protection.outlook.com (10.0.0.1)".into()));
    m.headers.push(("X-MS-Exchange-Organization-MessageDirectionality".into(), "Incoming".into()));
    assert_eq!(failed_check(Some(&microsoft), &m), Some(Failed::Dmarc));
    // Without an id, as Exchange writes it for consumer mailboxes, it is Exchange's too.
    m.headers[0].1 = "spf=fail smtp.mailfrom=shop.example; dmarc=fail action=oreject header.from=shop.example".into();
    assert_eq!(failed_check(Some(&microsoft), &m), Some(Failed::Dmarc));
    // Another id, or not above that hop, it is not.
    m.headers[0].1 = "mx.shop.example; dmarc=fail action=oreject header.from=shop.example".into();
    assert_eq!(failed_check(Some(&microsoft), &m), None);
    m.headers[0].1 = "spf=fail smtp.mailfrom=shop.example; dmarc=fail action=oreject header.from=shop.example".into();
    let below = m.headers.remove(0);
    m.headers.push(below);
    assert_eq!(failed_check(Some(&microsoft), &m), None);
}

#[test]
fn a_failed_check_never_comes_from_what_the_sender_could_write() {
    let account = imap("avery@lumen.example", "Avery Quinn");
    let says = |values: &[&str], uid: u32| {
        let mut m = from("Shop", "news@shop.example");
        m.uid = uid;
        m.headers = values.iter().map(|v| ("Authentication-Results".to_string(), v.to_string())).collect();
        failed_check(Some(&account), &m)
    };
    let fail = "dmarc=fail header.from=shop.example";
    // Nothing said: nothing.
    assert_eq!(says(&[], 3), None);
    // Another server's header on top, or the own server's below another.
    assert_eq!(says(&[&format!("mx.other.example; {fail}")], 3), None);
    assert_eq!(says(&["forged.example; dmarc=pass", &format!("mx.lumen.example; {fail}")], 3), None);
    // A message from a file is nobody's word.
    assert_eq!(says(&[&format!("mx.lumen.example; {fail}")], 0), None);
    // The verdict in a comment or quoted string.
    assert_eq!(says(&["mx.lumen.example; dkim=pass (dmarc=fail header.from=shop.example)"], 3), None);
    assert_eq!(says(&["mx.lumen.example; dkim=pass reason=\"dmarc=fail\""], 3), None);
    // Of another domain.
    assert_eq!(says(&["mx.lumen.example; dmarc=fail header.from=elsewhere.example"], 3), None);
    // A pass, or no account.
    assert_eq!(says(&["mx.lumen.example; dmarc=pass header.from=shop.example"], 3), None);
    let m = with_results(from("Shop", "news@shop.example"), &format!("mx.lumen.example; {fail}"));
    assert_eq!(failed_check(None, &m), None);
}

// ---- a name that hides another address ----

#[test]
fn a_name_that_carries_another_address() {
    let m = from("billing@cloudline.example", "x@billing-desk.example");
    assert!(
        matches!(&warnings(&m)[..], [Warning::NameHidesAddress { reason: NameReason::AddressInName(a), .. }, ..] if a == "billing@cloudline.example")
    );
    let m = from("Cloudline (billing@cloudline.example) team", "x@billing-desk.example");
    assert!(kinds(&m).contains(&"nameHidesAddress"));
    // A full-width at sign reads as one.
    let m = from("billing\u{ff20}cloudline.example", "x@billing-desk.example");
    assert!(
        matches!(&warnings(&m)[..], [Warning::NameHidesAddress { reason: NameReason::AddressInName(a), .. }, ..] if a == "billing@cloudline.example")
    );
    assert!(!kinds(&from("dev.patel\u{ff20}example\u{ff0e}org", "dev.patel@example.org")).contains(&"nameHidesAddress"));
    // The sender's own address in the name says nothing new.
    for name in ["dev.patel@example.org", "Dev Patel <Dev.Patel@example.org>", "Dev Patel", "", "@", "a@b", "x@.example"] {
        assert!(!kinds(&from(name, "dev.patel@example.org")).contains(&"nameHidesAddress"), "{name}");
    }
}

#[test]
fn a_known_name_or_the_owners_on_another_address() {
    let m = from("Maya Okafor", "maya.okafor@freemail.example");
    assert!(matches!(&warnings(&m)[..], [Warning::NameHidesAddress { reason: NameReason::KnownName, .. }, ..]));
    // Case, quotes and spaces don't hide it.
    let m = from("  \"maya   OKAFOR\" ", "maya.okafor@freemail.example");
    assert!(kinds(&m).contains(&"nameHidesAddress"));
    let m = from("Avery Quinn", "avery.quinn@freemail.example");
    assert!(matches!(&warnings(&m)[..], [Warning::NameHidesAddress { reason: NameReason::OwnName, .. }, ..]));
    // On the person's own address: nothing.
    assert!(kinds(&from("Maya Okafor", "MAYA@lumen.example")).is_empty());
    // One word is nobody's name in particular; a stranger's name is nobody the owner knows.
    assert!(!kinds(&from("Maya", "maya@freemail.example")).contains(&"nameHidesAddress"));
    assert!(!kinds(&from("Robin Hale", "robin@freemail.example")).contains(&"nameHidesAddress"));
}

// ---- external ----

// ---- lookalike ----

#[test]
fn one_character_from_a_known_domain_is_a_lookalike() {
    for (sender, like) in [
        ("x@harborwork.example", "harborworks.example"),
        ("x@harborworkss.example", "harborworks.example"),
        // Two letters swapped side by side are one edit.
        ("x@harborwokrs.example", "harborworks.example"),
        ("x@harborw0rks.example", "harborworks.example"),
        ("x@lumen-example.example", ""),
        ("x@lunen.example", "lumen.example"),
        ("x@billing.lumem.example", "lumen.example"),
    ] {
        let found = warnings(&from("Someone", sender)).into_iter().find_map(|w| match w {
            Warning::LookalikeSender { like, .. } => Some(like),
            _ => None,
        });
        assert_eq!(found.as_deref(), Some(like).filter(|like| !like.is_empty()), "{sender}");
    }
}

#[test]
fn letters_drawn_alike_make_a_lookalike() {
    // A Cyrillic "о" for the Latin one, as it comes over the wire and as it is written.
    let m = from("Lin", "lin@harb\u{43e}rworks.example");
    let found = warnings(&m);
    assert!(
        matches!(&found[..], [Warning::LookalikeSender { domain, like }, ..] if domain.starts_with("xn--") && like == "harborworks.example"),
        "{found:?}"
    );
    let wire = mailcraft_link::WebLink::parse("http://harb\u{43e}rworks.example/").map(|l| l.host().to_string()).unwrap_or_default();
    assert!(kinds(&from("Lin", &format!("lin@{wire}"))).contains(&"lookalikeSender"));
    // "rn" for "m".
    assert!(kinds(&from("Lumen", "it@lurnen.example")).contains(&"lookalikeSender"));
    assert_eq!(skeleton("rnicrosoft"), skeleton("microsoft"));
    assert_eq!(skeleton("p\u{430}yp\u{430}l"), "paypal");
    assert_eq!(skeleton("\u{ff50}\u{ff41}ypal"), "paypal");
    assert_eq!(skeleton("pay\u{200b}pal"), "paypal");
}

#[test]
fn a_lookalike_never_fires_for_what_the_owner_knows_or_short_names() {
    // Known domains themselves, and names under them.
    for sender in ["x@harborworks.example", "x@mail.harborworks.example", "x@example.org", "x@lumen.example"] {
        assert!(!kinds(&from("Someone", sender)).contains(&"lookalikeSender"), "{sender}");
    }
    // Short names are a letter from many others.
    let short = FactsBuilder::default().accounts([&imap("avery@acme.example", "Avery Quinn")]).build();
    let m = from("Someone", "x@acne.example");
    assert!(check(&m, None, Some(FolderKind::Inbox), &short, None::<Vec<(&str, &str)>>).iter().all(|w| w.kind() != "lookalikeSender"));
    // A public mail provider is nobody's lookalike: gmail.com is known, gmx.com is a provider.
    assert!(!kinds(&from("Someone", "x@gmx.com")).contains(&"lookalikeSender"));
    // Far from everything.
    assert!(!kinds(&from("Someone", "x@cloudline.example")).contains(&"lookalikeSender"));
}

// ---- links ----

#[test]
fn a_link_that_names_one_place_and_goes_to_another() {
    let found = link_mismatches([
        ("https://lumen.example/pay", "https://lumen-pay.example/login"),
        ("www.cloudline.example", "http://cloudline.example.evil.example/"),
        ("cloudline.example/billing", "https://203.0.113.9/billing"),
    ]);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(matches!(&found[0], Warning::LinkMismatch { text_host, host, .. } if text_host == "lumen.example" && host == "lumen-pay.example"));
    assert!(found.iter().all(|w| w.level() == Level::Caution));
}

#[test]
fn a_link_rewritten_by_safe_links_is_compared_as_the_link_it_stands_for() {
    let safe = |target: &str| format!("https://eur01.safelinks.protection.outlook.com/?url={target}&data=05%7C02&reserved=0");
    let agrees = safe("https%3A%2F%2Fpay.lumen.example%2Finvoice%3Fn%3D4");
    assert!(link_mismatches([("lumen.example", agrees.as_str())]).is_empty());
    let disagrees = safe("https%3A%2F%2Flumen-pay.example%2Flogin");
    let found = link_mismatches([("https://lumen.example/pay", disagrees.as_str())]);
    assert_eq!(found.len(), 1);
    let Some(Warning::LinkMismatch { host, url, .. }) = found.first() else { panic!("{found:?}") };
    assert_eq!(host, "lumen-pay.example");
    assert_eq!(url, "https://lumen-pay.example/login");
    assert_eq!(link_targets(&disagrees).iter().map(|link| link.host()).collect::<Vec<_>>(), ["lumen-pay.example"]);
}

#[test]
fn a_host_that_only_looks_like_safe_links_is_not_unwrapped() {
    for href in [
        "https://safelinks.protection.outlook.com.evil.example/?url=https%3A%2F%2Flumen.example",
        "https://eur01-safelinks-protection-outlook.example/?url=https%3A%2F%2Flumen.example",
        "https://urldefense.com.evil.example/?url=https%3A%2F%2Flumen.example",
    ] {
        let found = link_mismatches([("lumen.example", href)]);
        assert_eq!(found.len(), 1, "{href}");
        assert!(matches!(found.first(), Some(Warning::LinkMismatch { text_host, .. }) if text_host == "lumen.example"));
    }
}

#[test]
fn many_links_are_bounded() {
    let links: Vec<(String, String)> = (0..5_000).map(|i| (format!("site{i}.example"), format!("https://other{i}.example/"))).collect();
    let found = link_mismatches(links.iter().map(|(a, b)| (a.as_str(), b.as_str())));
    assert_eq!(found.len(), 20);
}

// ---- never checked ----

#[test]
fn own_mail_and_outgoing_folders_are_never_checked() {
    let facts = facts();
    let account = imap("avery@lumen.example", "Avery Quinn");
    let bad = with_results(from("maya@lumen.example", "x@lumem.example"), "mx.lumen.example; dmarc=fail");
    for kind in [FolderKind::Sent, FolderKind::Drafts, FolderKind::Outbox] {
        assert!(check(&bad, Some(&account), Some(kind), &facts, Some([("lumen.example", "https://evil.example/")])).is_empty());
    }
    // Junk E-mail is checked.
    assert!(!check(&bad, Some(&account), Some(FolderKind::Junk), &facts, None::<Vec<(&str, &str)>>).is_empty());
    let own = from("Someone Else", "Avery@Lumen.example");
    assert!(check(&own, Some(&account), Some(FolderKind::Inbox), &facts, Some([("lumen.example", "https://evil.example/")])).is_empty());
}

#[test]
fn mail_in_the_owners_name_that_failed_its_check_is_still_warned_of() {
    let facts =
        FactsBuilder::default().accounts_by([("avery@lumen.example", "Avery Quinn", false), ("help@lumen.example", "Help Desk", true)]).build();
    let account = imap("avery@lumen.example", "Avery Quinn");
    for address in ["Avery@Lumen.example", "help@lumen.example"] {
        let forged = with_results(from("Someone Else", address), "mx.lumen.example; dmarc=fail header.from=lumen.example");
        // Only the failed check: the other rules still leave the owner's own mail alone.
        let found = check(&forged, Some(&account), Some(FolderKind::Inbox), &facts, Some([("lumen.example", "https://evil.example/")]));
        assert_eq!(found, [Warning::FailedCheck(Failed::Dmarc)], "{address}");
        let fine = with_results(from("Someone Else", address), "mx.lumen.example; dmarc=pass header.from=lumen.example");
        assert!(check(&fine, Some(&account), Some(FolderKind::Inbox), &facts, None::<Vec<(&str, &str)>>).is_empty());
    }
}

#[test]
fn exchanges_composite_pass_overrides_a_dmarc_failure() {
    let m = with_results(
        from("Lin", "lin@harborworks.example"),
        "mx.lumen.example; dmarc=fail action=oreject header.from=harborworks.example; compauth=pass reason=105",
    );
    assert!(!warnings(&m).iter().any(|w| matches!(w, Warning::FailedCheck(_))));
    let m = with_results(
        from("Lin", "lin@harborworks.example"),
        "mx.lumen.example; dmarc=fail action=oreject header.from=harborworks.example; compauth=fail reason=000",
    );
    assert!(warnings(&m).contains(&Warning::FailedCheck(Failed::Dmarc)));
}

#[test]
fn the_banner_takes_the_heaviest() {
    let m = with_results(from("Lin", "lin@harborwork.example"), "mx.lumen.example; dmarc=fail");
    let found = warnings(&m);
    assert_eq!(found.iter().map(Warning::kind).collect::<Vec<_>>(), ["failedCheck", "lookalikeSender", "external"]);
    assert_eq!(banner_level(&found), Some(Level::Warning));
    assert_eq!(banner_level(&found[1..]), Some(Level::Caution));
    let json = found[1].json();
    assert_eq!(json["kind"], "lookalikeSender");
    assert_eq!(json["level"], "caution");
    assert_eq!(json["like"], "harborworks.example");
}

// ---- what draws nothing, and letters drawn like others ----

#[test]
fn a_known_name_with_an_invisible_or_lookalike_letter_is_still_known() {
    // Maya Okafor is a contact at maya@lumen.example.
    for name in ["Maya\u{200b} Okafor", "Maya\u{200d} Okafor", "M\u{430}ya Okafor", "Maya Okafor."] {
        let m = from(name, "maya.okafor@freemail.example");
        assert!(matches!(&warnings(&m)[..], [Warning::NameHidesAddress { reason: NameReason::KnownName, .. }, ..]), "{name:?}: {:?}", kinds(&m));
    }
}

// ---- a domain that asks for nothing to be done ----

#[test]
fn a_dmarc_failure_with_policy_none_is_a_caution() {
    let account = imap("avery@lumen.example", "Avery Quinn");
    let says = |value: &str| failed_check(Some(&account), &with_results(from("Shop", "news@shop.example"), &format!("mx.lumen.example; {value}")));
    assert_eq!(says("dmarc=fail (p=NONE sp=NONE dis=NONE) header.from=shop.example"), Some(Failed::DmarcPolicyNone));
    assert_eq!(says("dmarc=fail policy.dmarc=none header.from=shop.example"), Some(Failed::DmarcPolicyNone));
    // Red for any other policy, or none said.
    assert_eq!(says("dmarc=fail (p=QUARANTINE sp=NONE dis=QUARANTINE) header.from=shop.example"), Some(Failed::Dmarc));
    assert_eq!(says("dmarc=fail (p=REJECT) header.from=shop.example"), Some(Failed::Dmarc));
    assert_eq!(says("dmarc=fail header.from=shop.example"), Some(Failed::Dmarc));
    assert_eq!(says("spf=fail smtp.mailfrom=shop.example"), Some(Failed::Spf));
    // A comment never gives a property: its `header.from=` is not the judged domain.
    assert_eq!(says("dmarc=fail (header.from=shop.example) header.from=other.example"), None);
    let m = with_results(from("Shop", "news@shop.example"), "mx.lumen.example; dmarc=fail (p=NONE sp=NONE dis=NONE) header.from=shop.example");
    let found = warnings(&m);
    assert_eq!(found.first(), Some(&Warning::FailedCheck(Failed::DmarcPolicyNone)));
    assert_eq!(banner_level(&found), Some(Level::Caution));
    let json = found.first().map(Warning::json).unwrap_or_default();
    assert_eq!((json["kind"].as_str(), json["level"].as_str(), json["policy"].as_str()), (Some("failedCheck"), Some("caution"), Some("none")));
}

// ---- names that are not compared ----

// ---- rewritten links ----

// ---- padding, capitals, blank fillers, links wrapped twice ----

// ---- a brand's name on another address ----

#[test]
fn a_brands_name_on_another_domain_is_a_warning() {
    let found = warnings(&from("PayPal Service", "service@pay-secure.example"));
    assert!(found.contains(&Warning::BrandName { brand: "PayPal".into(), domain: "pay-secure.example".into() }));
    assert_eq!(banner_level(&found), Some(Level::Warning));
    // Drawn like it: a Cyrillic a.
    assert!(kinds(&from("P\u{430}yPal", "x@account-check.example")).contains(&"brandName"));
    // From a public mail provider too.
    assert!(kinds(&from("Amazon", "orders.amazon@gmail.com")).contains(&"brandName"));
    assert!(kinds(&from("Microsoft Account Team", "security@account-alerts.example")).contains(&"brandName"));
    // A brand whose name is also a word: alone, or with one more word.
    assert!(kinds(&from("Apple", "id@verify-now.example")).contains(&"brandName"));
    assert!(kinds(&from("Apple Support", "id@verify-now.example")).contains(&"brandName"));
    assert!(kinds(&from("Tesla", "orders@delivery-desk.example")).contains(&"brandName"));
    // Followed by a run of service words.
    for name in ["Amazon Customer Service", "Apple ID Support Team", "Adobe Account Security Alert"] {
        assert!(kinds(&from(name, "help@delivery-desk.example")).contains(&"brandName"), "{name}");
    }
}

#[test]
fn a_brands_own_mail_gives_no_warning() {
    for (name, sender) in [
        ("PayPal", "service@paypal.com"),
        ("PayPal", "service@paypal.de"),
        ("Amazon.co.jp", "order-update@amazon.co.jp"),
        ("Amazon", "shipment-tracking@amazon.fr"),
        ("Prime Video", "no-reply@primevideo.com"),
        // Its subdomains, as the mailing services sending for it use them.
        ("Microsoft account team", "account-security-noreply@accountprotection.microsoft.com"),
        ("Microsoft", "msa@communication.microsoft.com"),
        ("Microsoft 365", "no-reply@microsoft365.com"),
        // Under a top-level domain of its own.
        ("Microsoft", "news@mail.microsoft"),
        ("Google", "no-reply@accounts.google.com"),
        ("Google Calendar", "calendar-notification@google.com"),
        ("Apple", "no_reply@email.apple.com"),
        ("Apple", "appleid@id.apple.com"),
        ("PayPal", "service@paypal.it"),
        ("Amazon.com.tr", "siparis@amazon.com.tr"),
        ("LinkedIn", "messages-noreply@linkedin.com"),
        ("Dropbox", "no-reply@dropboxmail.com"),
        ("Dropbox Sign", "noreply@mail.hellosign.com"),
        ("Dropbox", "no-reply@dropbox.com"),
        ("Facebook", "notification@facebook.com"),
        ("WhatsApp", "no-reply@facebookmail.com"),
        ("YouTube", "noreply@google.com"),
        ("Adobe", "message@adobe.com"),
        ("Adobe Acrobat Sign", "echosign@echosign.com"),
        ("Microsoft Office", "no-reply@office.com"),
        ("Microsoft Office 365", "no-reply@office365.com"),
        ("Microsoft Online Services", "msonlineservicesteam@microsoftonline.com"),
        ("PayPal", "service@paypal.co.uk"),
        ("PayPal", "service@paypal.com.au"),
        ("Facebook", "security@facebookmail.com"),
        ("WhatsApp", "no-reply@whatsapp.com"),
        ("Tesla", "noreply@tesla.com"),
        ("YouTube", "no-reply@youtube.com"),
        ("Adobe Acrobat Sign", "adobesign@adobesign.com"),
        ("ChatGPT", "noreply@tm.openai.com"),
        ("OpenAI", "noreply@email.openai.com"),
    ] {
        let found = kinds(&from(name, sender));
        assert!(!found.iter().any(|k| ["brandName", "brandLookalike", "madeUpDomain", "domainInName"].contains(k)), "{name} <{sender}>: {found:?}");
    }
}

// ---- a domain made to look like a brand's ----

// ---- a domain as the name ----

// ---- a made-up domain ----

// ---- the brands ----

#[test]
fn new_warnings_as_data() {
    let json = Warning::BrandName { brand: "PayPal".into(), domain: "pay-secure.example".into() }.json();
    assert_eq!(json["kind"], "brandName");
    assert_eq!(json["level"], "warning");
    assert_eq!(json["brand"], "PayPal");
    let json = Warning::BrandLookalike { domain: "paypa1.example".into(), brand: "PayPal".into() }.json();
    assert_eq!(
        (json["kind"].as_str(), json["level"].as_str(), json["domain"].as_str()),
        (Some("brandLookalike"), Some("caution"), Some("paypa1.example"))
    );
    let json = Warning::DomainInName { shown: "LumenShop.com".into(), domain: "mailer.example".into() }.json();
    assert_eq!((json["kind"].as_str(), json["shown"].as_str()), (Some("domainInName"), Some("LumenShop.com")));
    let json = Warning::MadeUpDomain { domain: "k7x9q2w8.example".into() }.json();
    assert_eq!((json["kind"].as_str(), json["level"].as_str()), (Some("madeUpDomain"), Some("caution")));
}

proptest! {
    #[test]
    fn hostile_names_addresses_and_headers_never_panic(
        name in ".{0,300}",
        email in ".{0,300}",
        header in ".{0,600}",
        text in ".{0,200}",
        href in ".{0,200}",
    ) {
        let facts = facts();
        let account = imap("avery@lumen.example", "Avery Quinn");
        let mut m = from(&name, &email);
        m.headers = vec![("Authentication-Results".into(), header.clone())];
        let _ = check(&m, Some(&account), Some(FolderKind::Inbox), &facts, Some([(text.as_str(), href.as_str())]));
        let _ = skeleton(&name);
        let _ = sender_domain(&email);
        let mut b = FactsBuilder::default();
        b.known(&email, &name);
        let _ = b.build();
    }
}
