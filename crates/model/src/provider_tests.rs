// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Whose the Autodiscover a domain's DNS names is.

use proptest::prelude::*;

use super::*;

fn of(hosts: &[&str]) -> Autodiscover {
    by_autodiscover(&hosts.iter().map(|host| host.to_string()).collect::<Vec<_>>())
}

#[test]
fn microsoft_s_is_microsoft_365_whatever_else_is_named() {
    assert_eq!(of(&["autodiscover.outlook.com"]), Autodiscover::Microsoft);
    assert_eq!(of(&["autodiscover.example.org", "autodiscover.outlook.com."]), Autodiscover::Microsoft);
    // A look-alike is somebody else's.
    assert_eq!(of(&["autodiscover.evil-outlook.com"]), Autodiscover::Exchange);
}

proptest! {
    #[test]
    fn any_hosts_never_panic(hosts in proptest::collection::vec(".{0,80}", 0..40)) {
        let _ = by_autodiscover(&hosts);
    }
}

#[test]
fn a_provider_s_password_goes_to_its_own_dav_hosts_only() {
    let icloud = dav_by_domain("icloud.com").unwrap();
    for host in ["caldav.icloud.com", "contacts.icloud.com", "p07-caldav.icloud.com", "P123-contacts.icloud.com", "p7-caldav.icloud.com."] {
        assert!(icloud.trusts(host), "{host}");
    }
    for host in [
        "icloud.com",
        "www.icloud.com",
        "p-caldav.icloud.com",
        "pxx-caldav.icloud.com",
        "p07-caldav.icloud.com.evil.example",
        "caldav.fastmail.com",
        "p07-carddav.icloud.com",
        "evil-p07-caldav.icloud.com",
    ] {
        assert!(!icloud.trusts(host), "{host}");
    }
    let fastmail = dav_by_domain("fastmail.com").unwrap();
    assert!(fastmail.trusts("caldav.fastmail.com") && fastmail.trusts("carddav.fastmail.com"));
    assert!(!fastmail.trusts("p07-caldav.fastmail.com") && !fastmail.trusts("caldav.icloud.com") && !fastmail.trusts("imap.fastmail.com"));
}

#[test]
fn an_infomaniak_password_goes_to_sync_infomaniak_com_only() {
    let infomaniak = dav_by_imap_host("mail.infomaniak.com").unwrap();
    assert!(infomaniak.trusts("sync.infomaniak.com") && infomaniak.trusts("SYNC.infomaniak.com."));
    for host in [
        "infomaniak.com",
        "mail.infomaniak.com",
        "p07-sync.infomaniak.com",
        "sync.infomaniak.com.evil.example",
        "evil-sync.infomaniak.com",
        "sync.infomaniak.ch",
        "caldav.icloud.com",
    ] {
        assert!(!infomaniak.trusts(host), "{host}");
    }
    // And no other provider's preset sends a password there.
    for other in [dav_by_domain("icloud.com").unwrap(), dav_by_domain("fastmail.com").unwrap()] {
        assert!(!other.trusts("sync.infomaniak.com"), "{}", other.service);
    }
}
