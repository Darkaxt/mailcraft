// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Whose `Authentication-Results` is believed: on Exchange Online only the one it writes with its
//! own id above the hop where it took the mail in from the internet, for mail it says came in
//! (AU3-V5); and none that MailCraft itself carried onto a server (AU3-11).
//!
//! The headers are shaped as Exchange Online writes them, with invented hosts, addresses and ids.

use crate::auth_results::{AUTH_AS, Failed, dkim_passed, failed_check, forget_stamps, forget_stamps_filed, summary, vouched};
use crate::sender_warnings::{self, FactsBuilder, Warning};
use crate::{Account, AccountKind, Address, Mailbox, Message, Security, Server};

/// Ada's Microsoft 365 account at Lumen.
fn microsoft() -> Account {
    Account { kind: AccountKind::Microsoft, email: "ada@lumen.example".into(), ..Account::default() }
}

/// The same mailbox reached over IMAP at Microsoft's host.
fn microsoft_imap() -> Account {
    Account {
        kind: AccountKind::Imap,
        email: "ada@lumen.example".into(),
        incoming: Some(Server { host: "outlook.office365.com".into(), port: 993, security: Security::Tls }),
        ..Account::default()
    }
}

fn h(name: &str, value: &str) -> (String, String) {
    (name.into(), value.into())
}

const OWN_PASS: &str = "mx.microsoft.com 1; spf=pass (sender ip is 192.0.2.10) smtp.mailfrom=example.org; dkim=pass (signature was verified) \
                        header.d=example.org;dmarc=pass action=none header.from=example.org;compauth=pass reason=100";
const OWN_FAIL: &str = "mx.microsoft.com 1; spf=fail (sender ip is 198.51.100.7) smtp.mailfrom=example.org; dkim=none (message not signed) \
                        header.d=none;dmarc=fail action=quarantine header.from=example.org;compauth=fail reason=000";
const FORGED_PASS: &str = "mx.microsoft.com 1; dmarc=pass action=none header.from=example.org;compauth=pass reason=100";
const EDGE: &str = "from mail.example.org (192.0.2.10) by AM3PEPF0000A001.mail.protection.outlook.com (10.167.16.1) with Microsoft SMTP Server \
                    id 15.20.1 via Frontend Transport; Tue, 3 Nov 2026 10:00:01 +0000";

/// Exchange's hops inside, topmost first.
fn inside() -> Vec<(String, String)> {
    vec![
        h(
            "Received",
            "from AM9PR01MB1234.eurprd01.prod.outlook.com (2603:10a6::1) by DB9PR01MB5678.eurprd01.prod.outlook.com with HTTPS; Tue, 3 Nov 2026 10:00:03 +0000",
        ),
        h(
            "Received",
            "from AS9PR06CA0001.eurprd06.prod.outlook.com (2603:10a6::2) by AM9PR01MB1234.eurprd01.prod.outlook.com (2603:10a6::1) with Microsoft SMTP Server; Tue, 3 Nov 2026 10:00:02 +0000",
        ),
        h(
            "Received",
            "from AM3PEPF0000A001.eurprd04.prod.outlook.com (2603:10a6::3) by AS9PR06CA0001.outlook.office365.com (2603:10a6::2) with Microsoft SMTP Server; Tue, 3 Nov 2026 10:00:02 +0000",
        ),
    ]
}

/// What the sender wrote, `extra` among it.
fn senders(extra: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut out = vec![h("DKIM-Signature", "v=1; a=rsa-sha256; d=example.org; s=s1; b=AAAA"), h("From", "Bank <alerts@example.org>")];
    out.extend(extra);
    out.push(h("Subject", "Your statement"));
    out
}

/// Exchange's stamps, written below the sender's headers.
fn stamps(direction: &str, auth_as: &str) -> Vec<(String, String)> {
    vec![
        h("X-MS-Exchange-Organization-MessageDirectionality", direction),
        h(AUTH_AS, auth_as),
        h("X-MS-Exchange-CrossTenant-FromEntityHeader", "Internet"),
    ]
}

/// Mail from outside as Exchange Online delivers it, its verdict `results` above the edge hop.
fn external(results: &str, below: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut headers = inside();
    headers.push(h("Authentication-Results", results));
    headers.push(h(
        "Received-SPF",
        "Pass (protection.outlook.com: domain of example.org designates 192.0.2.10 as permitted sender) receiver=protection.outlook.com; client-ip=192.0.2.10",
    ));
    headers.push(h("Received", EDGE));
    headers.extend(senders(below));
    headers.extend(stamps("Incoming", "Anonymous"));
    headers
}

/// Mail between colleagues: Exchange's hops inside alone, no verdict, `extra` among the sender's.
fn internal_mail(from: &str, extra: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut headers = inside();
    headers.push(h("From", from));
    headers.extend(extra);
    headers.extend(stamps("Originating", "Internal"));
    headers
}

fn message(from: &str, headers: Vec<(String, String)>) -> Message {
    Message { from: Address::new("", from), uid: 7, headers, fresh_stamps: true, hops_kept: true, ..Message::default() }
}

#[test]
fn exchange_onlines_own_verdict_above_its_edge_hop_is_believed() {
    for account in [microsoft(), microsoft_imap()] {
        let m = message("alerts@example.org", external(OWN_PASS, Vec::new()));
        assert!(vouched(Some(&account), &m));
        assert_eq!(failed_check(Some(&account), &m), None);
        let m = message("alerts@example.org", external(OWN_FAIL, Vec::new()));
        assert!(!vouched(Some(&account), &m));
        assert_eq!(failed_check(Some(&account), &m), Some(Failed::Dmarc));
        // Mail brought in from a file has nothing to go by.
        let m = Message { uid: 0, ..message("alerts@example.org", external(OWN_PASS, Vec::new())) };
        assert!(!vouched(Some(&account), &m));
    }
}

#[test]
fn internal_mail_is_never_vouched_for_by_an_authentication_results() {
    // A colleague: vouched for by Exchange's own stamp, which no outsider can write.
    let colleague = message("bo@lumen.example", internal_mail("Bo <bo@lumen.example>", Vec::new()));
    assert!(vouched(Some(&microsoft()), &colleague));
    // A colleague's own message, or one through a connector, with a verdict it wrote itself.
    let forged = internal_mail("Bank <alerts@example.org>", vec![h("Authentication-Results", FORGED_PASS)]);
    assert!(!vouched(Some(&microsoft()), &message("alerts@example.org", forged.clone())));
    // Not even with a hop by Exchange's edge written above it.
    let mut edged = vec![h("Authentication-Results", FORGED_PASS), h("Received", EDGE)];
    edged.extend(forged);
    assert!(!vouched(Some(&microsoft()), &message("alerts@example.org", edged)));
    // And a forged failure is no warning.
    let fail = internal_mail("Bank <alerts@example.org>", vec![h("Authentication-Results", OWN_FAIL)]);
    assert_eq!(failed_check(Some(&microsoft()), &message("alerts@example.org", fail)), None);
}

#[test]
fn a_verdict_below_the_edge_hop_came_with_the_message() {
    // Exchange says it failed; the sender's own header below says it passed.
    let m = message("alerts@example.org", external(OWN_FAIL, vec![h("Authentication-Results", FORGED_PASS)]));
    assert!(!vouched(Some(&microsoft()), &m));
    assert_eq!(failed_check(Some(&microsoft()), &m), Some(Failed::Dmarc));
    // With no verdict of Exchange's above the hop, the one below is not read.
    let mut headers = inside();
    headers.push(h("Received", EDGE));
    headers.extend(senders(vec![h("Authentication-Results", FORGED_PASS)]));
    headers.extend(stamps("Incoming", "Anonymous"));
    assert!(!vouched(Some(&microsoft()), &message("alerts@example.org", headers)));
    // Nor is a hop the sender wrote below Exchange's own, with a verdict above it.
    let forged_edge = vec![h("Authentication-Results", FORGED_PASS), h("Received", &EDGE.replace("AM3PEPF0000A001", "FAKE01"))];
    let m = message("alerts@example.org", external(OWN_FAIL, forged_edge));
    assert!(!vouched(Some(&microsoft()), &m));
}

#[test]
fn a_message_placed_on_a_server_by_mailcraft_forgets_every_verdict_it_carried() {
    let mut m = message("alerts@example.org", external(OWN_PASS, Vec::new()));
    m.headers.push(h("ARC-Authentication-Results", "i=1; mx.microsoft.com 1; dmarc=pass header.from=example.org"));
    m.headers.push(h("authentication-results", FORGED_PASS));
    forget_stamps(&mut m);
    let names: Vec<&str> = m.headers.iter().map(|(name, _)| name.as_str()).collect();
    assert!(names.iter().all(|name| !name.eq_ignore_ascii_case("Authentication-Results")
        && !name.eq_ignore_ascii_case("ARC-Authentication-Results")
        && !name.eq_ignore_ascii_case(AUTH_AS)));
    // The rest stays as it was, in order.
    assert!(names.contains(&"Received-SPF") && names.contains(&"DKIM-Signature") && names.contains(&"Subject"));
    assert!(!vouched(Some(&microsoft()), &m));
}

/// (The fork: mail filed into another account's folders keeps what the account it left said of its
/// sender, and only that: a failure there stays one.)
#[test]
fn mail_filed_into_another_account_keeps_its_first_servers_word() {
    let mut m = message("alerts@example.org", external(OWN_PASS, Vec::new()));
    assert!(vouched(Some(&microsoft()), &m));
    forget_stamps_filed(&mut m, Some(&microsoft()));
    assert!(m.headers.iter().all(|(name, _)| !name.eq_ignore_ascii_case("Authentication-Results")));
    assert!(m.filing_source_vouched && vouched(Some(&microsoft_imap()), &m));

    let mut failed = message("alerts@example.org", external(OWN_FAIL, Vec::new()));
    forget_stamps_filed(&mut failed, Some(&microsoft()));
    assert!(!failed.filing_source_vouched && !vouched(Some(&microsoft_imap()), &failed));
}

/// Mail from outside relayed to Exchange Online through another service, in the shape such mail
/// is delivered (invented hosts, addresses and ids): Exchange's own verdict above its topmost edge
/// hop, then what the relay carried, with a second edge hop lower down and the earlier verdicts
/// under other names. `results` is the topmost verdict.
fn relayed(results: &str, domain: &str) -> Vec<(String, String)> {
    let mut headers = inside();
    headers.extend([
        h("Authentication-Results", results),
        h("Received-SPF", &format!("Pass (protection.outlook.com: domain of {domain} designates 192.0.2.20 as permitted sender)")),
        h(
            "Received",
            "from AM0PR02CU001.outbound.protection.outlook.com (192.0.2.20) by LO1PEPF0000A0FD.mail.protection.outlook.com (10.167.16.2) \
             with Microsoft SMTP Server; Tue, 3 Nov 2026 10:00:01 +0000",
        ),
        h("ARC-Seal", "i=1; a=rsa-sha256; s=arcselector; d=microsoft.com; cv=none; b=AAAA"),
        h("ARC-Message-Signature", "i=1; a=rsa-sha256; c=relaxed/relaxed; d=microsoft.com; s=arcselector; b=BBBB"),
        h(
            "ARC-Authentication-Results",
            &format!("i=1; mx.microsoft.com 1; spf=fail smtp.mailfrom={domain}; dmarc=fail action=oreject header.from={domain}"),
        ),
        h("DKIM-Signature", &format!("v=1; a=rsa-sha256; d={domain}; s=s1; b=CCCC")),
        h("Received", "from relay.example.net (198.51.100.9) by AM0PR02CU001.outbound.protection.outlook.com with Microsoft SMTP Server"),
        h(
            "X-MS-Exchange-Authentication-Results",
            &format!(
                "mx.microsoft.com 1; spf=fail (sender IP is 198.51.100.9) smtp.mailfrom={domain}; dmarc=fail action=oreject header.from={domain}"
            ),
        ),
        h("Received-SPF", &format!("Fail (protection.outlook.com: domain of {domain} does not designate 198.51.100.9 as permitted sender)")),
        h(
            "Received",
            "from relay.example.net (198.51.100.9) by LO1PEPF0000A0CC.mail.protection.outlook.com (10.167.16.3) with Microsoft SMTP Server",
        ),
        h("From", &format!("Lin Zhao <lin@{domain}>")),
        h(
            "Authentication-Results-Original",
            &format!("mx.microsoft.com 1; dkim=none (message not signed) header.d=none; dmarc=none action=none header.from={domain}"),
        ),
        h("Subject", "Quarterly figures"),
    ]);
    headers.extend(stamps("Incoming", "Anonymous"));
    headers
}

/// Checked against the shapes of real headers (AU3-V5): the verdict above the topmost edge hop is
/// read, with or without an id; the lower hop, the failures under other names and the earlier
/// ARC verdict are not.
#[test]
fn relayed_mail_is_judged_by_the_verdict_above_the_topmost_edge_hop() {
    let pass = "mx.microsoft.com 1; spf=pass (sender IP is 192.0.2.20) smtp.mailfrom=example.org; dkim=pass (signature was verified) \
                header.d=example.org;dmarc=pass action=none header.from=example.org;compauth=pass reason=100";
    let m = message("lin@example.org", relayed(pass, "example.org"));
    assert!(vouched(Some(&microsoft()), &m));
    assert_eq!(failed_check(Some(&microsoft()), &m), None);
    // From a consumer mailbox: no id.
    let no_id = "spf=pass (sender IP is 192.0.2.20) smtp.mailfrom=example.com; dkim=pass (signature was verified) \
                 header.d=example.com;dmarc=pass action=none header.from=example.com;compauth=pass reason=100";
    let m = message("lin@example.com", relayed(no_id, "example.com"));
    assert!(vouched(Some(&microsoft()), &m));
    assert_eq!(failed_check(Some(&microsoft()), &m), None);
    // Without the topmost verdict, nothing below it is read in its place: not the failures under
    // other names, nor a verdict below the lower hop.
    let mut headers = relayed(pass, "example.org");
    headers.retain(|(name, _)| name != "Authentication-Results");
    let m = message("lin@example.org", headers.clone());
    assert!(!vouched(Some(&microsoft()), &m));
    assert_eq!(failed_check(Some(&microsoft()), &m), None);
    let at = headers.iter().position(|(_, value)| value.contains("LO1PEPF0000A0CC")).unwrap();
    headers.insert(at, h("Authentication-Results", pass));
    assert!(!vouched(Some(&microsoft()), &message("lin@example.org", headers)));
}

/// #1568: mail from outside that came through a filtering gateway before Exchange Online, in the
/// shape such mail is delivered (invented hosts, addresses and ids). Exchange checked the
/// gateway's address and a body the gateway had changed, so SPF, DKIM and DMARC failed, and it
/// says with `compauth=none reason=905` that it didn't enforce them for that reason. `results`
/// is Exchange's verdict above its edge hop; below it, the gateway's own, which came with the
/// message as far as anybody can tell.
fn through_a_gateway(results: &str) -> Vec<(String, String)> {
    let mut headers = inside();
    headers.extend([
        h("Authentication-Results", results),
        h("Received-SPF", "Fail (protection.outlook.com: domain of example.org does not designate 198.51.100.30 as permitted sender)"),
        h(
            "Received",
            "from mx1.gateway.example.net (198.51.100.30) by AM3PEPF0000A001.mail.protection.outlook.com (10.167.16.1) with Microsoft SMTP Server; \
             Tue, 3 Nov 2026 10:00:01 +0000",
        ),
        h("ARC-Seal", "i=1; a=rsa-sha256; d=gateway.example.net; s=arc; cv=none; b=DDDD"),
        h(
            "ARC-Authentication-Results",
            "i=1; mx1.gateway.example.net; spf=pass smtp.mailfrom=example.org; dkim=pass header.d=example.org; dmarc=pass header.from=example.org",
        ),
        h(
            "Authentication-Results",
            "mx1.gateway.example.net; spf=pass smtp.mailfrom=example.org; dkim=pass header.d=example.org; dmarc=pass header.from=example.org",
        ),
        h("Received", "from mail.example.org (192.0.2.10) by mx1.gateway.example.net; Tue, 3 Nov 2026 10:00:00 +0000"),
    ]);
    headers.extend(senders(Vec::new()));
    headers.extend(stamps("Incoming", "Anonymous"));
    headers
}

const ROUTED: &str = "mx.microsoft.com 1; spf=fail (sender IP is 198.51.100.30) smtp.mailfrom=example.org; dkim=fail (body hash did not verify) \
                      header.d=example.org;dmarc=fail action=none header.from=example.org;compauth=none reason=905";

/// The same verdict for a sender at the account's own domain. Exchange gives `reason=905` from how
/// the tenant's mail is routed, so it says it too of a message sent straight to Microsoft 365 past
/// the gateway, where anybody can write a colleague's address on it.
fn spoof_of(from: &str, domain: &str, results: &str) -> Message {
    message(from, through_a_gateway(&results.replace("example.org", domain)))
}

#[test]
fn a_spoof_of_the_owners_own_domain_keeps_its_warning_past_the_route() {
    let spf = "mx.microsoft.com 1; spf=fail (sender IP is 203.0.113.9) smtp.mailfrom=example.org; compauth=none reason=905";
    for account in [microsoft(), microsoft_imap()] {
        assert_eq!(failed_check(Some(&account), &spoof_of("ceo@lumen.example", "lumen.example", ROUTED)), Some(Failed::Dmarc));
        assert_eq!(failed_check(Some(&account), &spoof_of("ceo@lumen.example", "lumen.example", spf)), Some(Failed::Spf));
        // Written in other capitals, with a dot at the end, or at a name under the account's own.
        assert_eq!(failed_check(Some(&account), &spoof_of("CEO@Lumen.EXAMPLE.", "LUMEN.example", ROUTED)), Some(Failed::Dmarc));
        assert_eq!(failed_check(Some(&account), &spoof_of("it@hr.lumen.example", "hr.lumen.example", ROUTED)), Some(Failed::Dmarc));
        // A domain that only starts or ends like the account's is somebody else's: no warning.
        for outside in ["lumen.example.org", "notlumen.example"] {
            assert_eq!(failed_check(Some(&account), &spoof_of(&format!("ceo@{outside}"), outside, ROUTED)), None, "{outside}");
        }
    }
    // The account's address at a name under the organisation's, the sender at the organisation's.
    let uk = Account { email: "ada@uk.lumen.example".into(), ..microsoft() };
    assert_eq!(failed_check(Some(&uk), &spoof_of("ceo@lumen.example", "lumen.example", ROUTED)), Some(Failed::Dmarc));
    // Every other domain of the organisation: added by the owner, another account's, an alias's, or
    // one the server says the mailbox takes mail at. Mail from one isn't tagged External, so a
    // forgery would show no mark at all (#3005 review).
    let forged = Message { account: 1, ..spoof_of("ceo@corvid.example", "corvid.example", ROUTED) };
    let of = |accounts: Vec<Account>, added: &[&str]| {
        let mut mailbox = Mailbox::default();
        (mailbox.accounts, mailbox.organisation_domains) = (accounts, added.iter().map(|d| d.to_string()).collect());
        mailbox
    };
    let own = Account { id: 1, ..microsoft() };
    let base = of(vec![own.clone()], &[]);
    assert_eq!(failed_check(base.receiver(1), &forged), None, "somebody else's domain");
    let other = Account { id: 2, email: "ada@corvid.example".into(), ..microsoft() };
    let server = Account { id: 1, server_addresses: Some(vec!["ada@corvid.example".into()]), ..microsoft() };
    for mailbox in [of(vec![own.clone()], &["corvid.example"]), of(vec![own.clone(), other], &[]), of(vec![server], &[])] {
        assert_eq!(failed_check(mailbox.receiver(1), &forged), Some(Failed::Dmarc));
        assert!(!vouched(mailbox.receiver(1), &forged));
        assert_eq!(summary(mailbox.receiver(1), &forged).unwrap().dmarc.as_deref(), Some("fail"));
        let facts =
            FactsBuilder::default().accounts(&mailbox.accounts).organisation_domains(mailbox.organisation_domains.iter().map(String::as_str)).build();
        let warnings = sender_warnings::check(&forged, mailbox.receiver(1), None, &facts, None::<Vec<(&str, &str)>>);
        assert_eq!(warnings, [Warning::FailedCheck(Failed::Dmarc)]);
        // At a name under it too, and nobody else's domain for that.
        let under = Message { account: 1, ..spoof_of("it@hr.corvid.example", "hr.corvid.example", ROUTED) };
        assert_eq!(failed_check(mailbox.receiver(1), &under), Some(Failed::Dmarc));
        let stranger = Message { account: 1, ..spoof_of("ceo@notcorvid.example", "notcorvid.example", ROUTED) };
        assert_eq!(failed_check(mailbox.receiver(1), &stranger), None);
    }
    // A public mail provider's domain is nobody's organisation, though the owner has an address there.
    let gmail = Account { id: 2, email: "ada@gmail.com".into(), ..microsoft() };
    let both = of(vec![own, gmail], &[]);
    assert_eq!(failed_check(both.receiver(1), &spoof_of("bob@gmail.com", "gmail.com", ROUTED)), None);
    // A domain written in other letters is the same domain however either address writes it.
    let idn = Account { email: "ada@xn--lmen-0ra.example".into(), ..microsoft() };
    assert_eq!(failed_check(Some(&idn), &spoof_of("ceo@l\u{fc}men.example", "xn--lmen-0ra.example", ROUTED)), Some(Failed::Dmarc));
    let idn = Account { email: "ada@l\u{fc}men.example".into(), ..microsoft() };
    assert_eq!(failed_check(Some(&idn), &spoof_of("ceo@xn--lmen-0ra.example", "xn--lmen-0ra.example", ROUTED)), Some(Failed::Dmarc));
}

// A server not on Exchange Online believes its own `Authentication-Results` only where nobody but
// it can have written it: a provider's that always writes one on top of whatever came with the
// message, or one that lies above the hop at which the account's server took the mail in. A
// sender can write any header below that hop, its server's id and `dmarc=pass` among it (RFC
// 8601, 7.1); a server that writes no verdict of its own leaves that one on top.

/// Ada's account at a server of her own; its authserv-id is a name under `example.org`.
fn own_server() -> Account {
    Account {
        kind: AccountKind::Imap,
        email: "ada@example.org".into(),
        incoming: Some(Server { host: "imap.example.org".into(), port: 993, security: Security::Tls }),
        ..Account::default()
    }
}

const SELF_PASS: &str = "mx.example.org; spf=pass smtp.mailfrom=bank.example; dkim=pass header.d=bank.example header.s=s1 header.b=AbCd; \
                         dmarc=pass header.from=bank.example";
const SELF_FAIL: &str = "mx.example.org; spf=fail smtp.mailfrom=bank.example; dkim=none; dmarc=fail header.from=bank.example";
/// The hop at which the account's server took the mail in from the internet.
const INTAKE: &str = "from mail.bank.example (mail.bank.example [198.51.100.7]) (using TLSv1.3 with cipher TLS_AES_256_GCM_SHA384 (256/256 bits)) \
                      by mx.example.org (Postfix) with ESMTPS id 4Ab1Cd for <ada@example.org>; Tue, 3 Nov 2026 10:00:01 +0000";

/// What the sender wrote below the intake hop, `extra` on top of it.
fn sent(extra: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut out = extra;
    out.push(h("Received", "from laptop.bank.example ([203.0.113.4]) by mail.bank.example with ESMTPSA id 77; Tue, 3 Nov 2026 10:00:00 +0000"));
    out.extend(senders(Vec::new()));
    out
}

fn bank(headers: Vec<(String, String)>) -> Message {
    message("alerts@bank.example", headers)
}

/// Whether anything the account's server is taken to have said of `m` vouches for or tells of it.
fn trusted(account: &Account, m: &Message) -> bool {
    vouched(Some(account), m) || !dkim_passed(Some(account), m).is_empty() || summary(Some(account), m).is_some()
}

#[test]
fn a_verdict_forged_below_the_servers_own_takes_nothing_away_from_its_word() {
    // The server says it failed; the sender's own below says it passed.
    let mut headers = vec![h("Authentication-Results", SELF_FAIL), h("Received", INTAKE)];
    headers.extend(sent(vec![h("Authentication-Results", SELF_PASS)]));
    let m = bank(headers);
    assert!(!vouched(Some(&own_server()), &m));
    assert_eq!(failed_check(Some(&own_server()), &m), Some(Failed::Dmarc));
    assert!(dkim_passed(Some(&own_server()), &m).is_empty());
    assert_eq!(summary(Some(&own_server()), &m).and_then(|s| s.dmarc), Some("fail".into()));
}

/// Gmail writes its verdict below the hop at which it took the mail in, and on every message it
/// takes in, so its own is the topmost with its id wherever it stands.
#[test]
fn gmails_own_verdict_below_its_hop_is_believed() {
    let gmail = Account {
        kind: AccountKind::Imap,
        email: "ada@gmail.example".into(),
        incoming: Some(Server { host: "imap.gmail.com".into(), port: 993, security: Security::Tls }),
        ..Account::default()
    };
    let mut headers = vec![
        h("Received", "by 2002:a05:6a10:1234:b0:5c1:1234:5678 with SMTP id abc; Tue, 3 Nov 2026 02:00:02 -0800 (PST)"),
        h("ARC-Authentication-Results", "i=1; mx.google.com; dmarc=pass header.from=bank.example"),
        h(
            "Received",
            "from mail.bank.example (mail.bank.example. [198.51.100.7]) by mx.google.com with ESMTPS id x1; Tue, 3 Nov 2026 02:00:01 -0800 (PST)",
        ),
        h("Received-SPF", "pass (google.com: domain of alerts@bank.example designates 198.51.100.7 as permitted sender)"),
        h(
            "Authentication-Results",
            "mx.google.com; dkim=pass header.i=@bank.example; spf=pass smtp.mailfrom=bank.example; dmarc=pass header.from=bank.example",
        ),
    ];
    headers.extend(sent(Vec::new()));
    assert!(vouched(Some(&gmail), &bank(headers)));
}

#[test]
fn a_comment_that_swallows_the_servers_own_by_is_not_looked_past() {
    // A HELO that opens a comment the server's `(using …` skip would read to the envelope
    // address, where the sender wrote a `by … with LMTP` of its own.
    for hop in [
        "from a.example (using ( (unknown [192.0.2.1]) by mx.example.org (Postfix) with ESMTP id 1 \
         for <\"ada+)) by h.example with LMTP x\"@example.org>; Tue, 3 Nov 2026 10:00:01 +0000",
        "from a.example ([192.0.2.1]) (using ( by mx.example.org (Postfix) with ESMTPS id 1 \
         for <\"ada+)) by h.example with LMTPS x\"@example.org>; Tue, 3 Nov 2026 10:00:01 +0000",
        "from a.example (using (( by mx.example.org with ESMTP id 1 for <\"x)))) by h.example with LMTPA\"@example.org>",
        // A comment holding the server's `by` and closing before a `by` of the sender's.
        "from a.example (using by mx.example.org with ESMTP id 1 for <x@example.org>) by h.example with LMTP id 2",
        // Quotes or an address inside it: no TLS comment holds one.
        "from a.example (using \"x\") by imap.example.org with LMTP id 1",
        "from a.example (using <x@example.org>) by imap.example.org with LMTP id 1",
    ] {
        let mut headers = vec![h("Received", hop), h("Authentication-Results", SELF_PASS)];
        headers.extend(sent(Vec::new()));
        assert!(!trusted(&own_server(), &bank(headers)), "{hop}");
    }
}

/// The block is read only when it is whole: a check iCloud left out is not one a sender may add,
/// and a verdict its id does not name (`compauth` under `spf.icloud.com`) is nobody's.
#[test]
fn a_sender_cannot_complete_or_extend_the_providers_block() {
    let icloud = Account {
        kind: AccountKind::Imap,
        email: "ada@icloud.example".into(),
        incoming: Some(Server { host: "imap.mail.me.com".into(), port: 993, security: Security::Tls }),
        ..Account::default()
    };
    let message = |email: &str, headers: Vec<(String, String)>| Message {
        uid: 7,
        results_ends_kept: true,
        from: Address { name: String::new(), email: email.into() },
        headers,
        ..Message::default()
    };
    // iCloud wrote four of its five checks and left `dmarc` out; the sender supplies it.
    let partial = || {
        vec![
            h("Authentication-Results", "bimi.icloud.com; bimi=none"),
            h("Authentication-Results", "arc.icloud.com; arc=none"),
            h("Authentication-Results", "dkim-verifier.icloud.com; dkim=pass header.d=bank.example header.i=@bank.example"),
            h("Authentication-Results", "spf.icloud.com; spf=pass smtp.mailfrom=alerts@bank.example"),
            h("Authentication-Results", "dmarc.icloud.com; dmarc=pass header.from=bank.example"),
        ]
    };
    assert!(!vouched(Some(&icloud), &message("alerts@bank.example", partial())));
    // A whole block the sender extends with a verdict the id does not name adds nothing.
    let mut extended = vec![
        h("Authentication-Results", "bimi.icloud.com; bimi=none"),
        h("Authentication-Results", "arc.icloud.com; arc=none"),
        h("Authentication-Results", "dmarc.icloud.com; dmarc=fail header.from=bank.example"),
        h("Authentication-Results", "dkim-verifier.icloud.com; dkim=pass header.d=bank.example header.i=@bank.example"),
        h("Authentication-Results", "spf.icloud.com; spf=pass smtp.mailfrom=alerts@bank.example"),
    ];
    // A repeated id is the one place the order guard lets a header through, so only the guard
    // that a verdict must be one its id names rejects this one.
    extended.push(h("Authentication-Results", "spf.icloud.com; compauth=pass header.from=bank.example"));
    assert!(!vouched(Some(&icloud), &message("alerts@bank.example", extended)));
    // A hop between the groups ends the block: a header below it is not read, even when it is
    // the id and the verdict the block is still waiting for.
    let hopped = vec![
        h("Authentication-Results", "bimi.icloud.com; bimi=none"),
        h("Authentication-Results", "arc.icloud.com; arc=none"),
        h("Authentication-Results", "dmarc.icloud.com; dmarc=pass header.from=bank.example"),
        h("Authentication-Results", "dkim-verifier.icloud.com; dkim=pass header.d=bank.example header.i=@bank.example"),
        h("Received", "from mail.bank.example by mx.mail.me.com with ESMTPS; Tue, 5 Dec 2026 10:00:00 +0000"),
        h("Authentication-Results", "spf.icloud.com; spf=pass smtp.mailfrom=alerts@bank.example"),
    ];
    assert!(!vouched(Some(&icloud), &message("alerts@bank.example", hopped)));
    // A verifier that checked two signatures writes two headers, and the block is still whole.
    let mut twice = vec![
        h("Authentication-Results", "bimi.icloud.com; bimi=none"),
        h("Authentication-Results", "arc.icloud.com; arc=none"),
        h("Authentication-Results", "dmarc.icloud.com; dmarc=pass header.from=bank.example"),
        h("Authentication-Results", "dkim-verifier.icloud.com; dkim=pass header.d=bank.example header.i=@bank.example"),
        h("Authentication-Results", "dkim-verifier.icloud.com; dkim=pass header.d=mailer.example header.i=@mailer.example"),
        h("Authentication-Results", "spf.icloud.com; spf=pass smtp.mailfrom=alerts@bank.example"),
    ];
    assert!(vouched(Some(&icloud), &message("alerts@bank.example", twice.clone())));
    // Without its last check the block is not whole, and says nothing.
    twice.pop();
    assert!(!vouched(Some(&icloud), &message("alerts@bank.example", twice)));
}

/// A DMARC failure with the server's own id below the topmost header keeps a DKIM pass from
/// counting, also where the block does not reach (a block with a check left out, #2393).
#[test]
fn a_dmarc_failure_below_the_topmost_header_stops_the_dkim_fallback() {
    let own = Account {
        kind: AccountKind::Imap,
        email: "ada@lumen.example".into(),
        incoming: Some(Server { host: "imap.mail.example".into(), port: 993, security: Security::Tls }),
        ..Account::default()
    };
    let m = Message {
        uid: 7,
        hops_kept: true,
        from: Address { name: String::new(), email: "alerts@billing.bank.example".into() },
        headers: vec![
            h("Authentication-Results", "mx.mail.example; dkim=pass header.d=bank.example header.i=@bank.example"),
            h("Authentication-Results", "mx.mail.example; dmarc=fail header.from=billing.bank.example"),
            h("Received", "from mail.bank.example by mx.mail.example with ESMTPS; Tue, 5 Dec 2026 10:00:00 +0000"),
        ],
        ..Message::default()
    };
    assert!(!vouched(Some(&own), &m));
}

fn icloud_account() -> Account {
    Account {
        kind: AccountKind::Imap,
        email: "ada@icloud.example".into(),
        incoming: Some(Server { host: "imap.mail.me.com".into(), port: 993, security: Security::Tls }),
        ..Account::default()
    }
}

/// A header that is only one of the provider's ids gives no verdict: a run of them with one
/// verdict among them is not the provider's whole block (#2393 review).
#[test]
fn a_header_that_is_only_an_id_is_no_verdict() {
    let bare = vec![
        h("Authentication-Results", "bimi.icloud.com"),
        h("Authentication-Results", "arc.icloud.com"),
        h("Authentication-Results", "dmarc.icloud.com; dmarc=pass header.from=bank.example"),
        h("Authentication-Results", "dkim-verifier.icloud.com"),
        h("Authentication-Results", "spf.icloud.com;"),
    ];
    let m = Message {
        uid: 7,
        results_ends_kept: true,
        from: Address { name: String::new(), email: "alerts@bank.example".into() },
        headers: bare,
        ..Message::default()
    };
    assert!(!vouched(Some(&icloud_account()), &m));
    // A method with no result is none either.
    assert!(!crate::auth_results::verdicts_its_id_names("spf.icloud.com", "spf.icloud.com; spf"));
    assert!(crate::auth_results::verdicts_its_id_names("spf.icloud.com", "spf.icloud.com; spf=pass smtp.mailfrom=a@bank.example"));
}
