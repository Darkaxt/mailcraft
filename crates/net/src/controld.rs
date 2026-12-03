// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The questions MailCraft asks ControlD about a domain (fork, `mailcraft_model::controld`):
//! whether each of its free resolvers blocks it, and what its Dragonfly classifier says it is.
//!
//! Only a registrable domain is ever sent, never an address, a link's path or anything of the
//! owner's. The resolvers are asked in DNS's own wire format over HTTPS (RFC 8484), as ControlD
//! documents them (docs.controld.com/docs/free-dns); a blocked domain is answered with `0.0.0.0`.
//! Dragonfly is the endpoint ControlD's own web tool uses: no account, and it may go away or
//! refuse at any time, which the host takes quietly. All of it blocks; a host calls it on a
//! background thread.

use std::time::Duration;

use crate::NetError;
use crate::dns::domain_name;
use crate::http::{self, Request, Url};

/// ControlD's free resolvers, in the order `mailcraft_model::controld::ladder` takes them.
pub const RESOLVERS: [&str; 4] =
    ["https://freedns.controld.com/p1", "https://freedns.controld.com/p2", "https://freedns.controld.com/p3", "https://freedns.controld.com/family"];
/// Dragonfly's API.
pub const DRAGONFLY: &str = "https://api.dragonfly.controld.com/api/v1";

/// How long one question may take, connecting included.
const PATIENCE: Duration = Duration::from_secs(10);
/// Largest answer read: a DNS answer is small, Dragonfly's a few kilobytes.
const MAX_ANSWER: usize = 256 * 1024;
/// Most records of an answer looked at.
const MAX_RECORDS: usize = 64;
/// The record type and class asked for and read: an IPv4 address (A), on the Internet (IN).
const A: u16 = 1;
const IN: u16 = 1;

/// Whether each of `RESOLVERS` blocks `domain`: `[p1, p2, p3, family]`. When `p1` blocks it, the
/// others aren't asked (it is malware whatever they say) and are said to block it too.
pub fn resolvers(domain: &str) -> Result<[bool; 4], NetError> {
    resolvers_at(&RESOLVERS, domain)
}

/// [`resolvers`], asking the four at `endpoints` (`https://`, or `http://` on this machine).
pub fn resolvers_at(endpoints: &[&str; 4], domain: &str) -> Result<[bool; 4], NetError> {
    let mut blocked = [false; 4];
    for (n, endpoint) in endpoints.iter().enumerate() {
        let is = blocks(endpoint, domain)?;
        if n == 0 && is {
            return Ok([true; 4]);
        }
        if let Some(slot) = blocked.get_mut(n) {
            *slot = is;
        }
    }
    Ok(blocked)
}

/// Whether the resolver at `endpoint` blocks `domain`: answers it with `0.0.0.0`.
pub fn blocks(endpoint: &str, domain: &str) -> Result<bool, NetError> {
    let domain = checked(domain)?;
    let question = mailcraft_charset::base64::URL_SAFE_NO_PAD.encode(query(&domain));
    let endpoint = endpoint.trim();
    let url = Url::parse(&format!("{endpoint}{}dns={question}", if endpoint.contains('?') { '&' } else { '?' }))?;
    let reply = http::request(
        &url,
        &Request { method: "GET", headers: &[("Accept", "application/dns-message")], body: None, patience: PATIENCE, max_body: MAX_ANSWER },
    )?;
    if reply.status != 200 {
        return Err(nonsense(format!("the resolver answered with status {}", reply.status)));
    }
    answer_blocks(&reply.body).ok_or_else(|| nonsense("the resolver's answer isn't a DNS message".into()))
}

/// Dragonfly's answer for `domain`: its status and body, whatever the status (a 429 says when to
/// ask again).
pub fn dragonfly(domain: &str) -> Result<(u16, Vec<u8>), NetError> {
    dragonfly_at(DRAGONFLY, domain)
}

/// [`dragonfly`], of the API at `base`.
pub fn dragonfly_at(base: &str, domain: &str) -> Result<(u16, Vec<u8>), NetError> {
    let domain = checked(domain)?;
    get(&format!("{}/domains/{domain}", base.trim().trim_end_matches('/')))
}

/// Dragonfly's groupings of its categories (`/category-groupings`): status and body.
pub fn groupings() -> Result<(u16, Vec<u8>), NetError> {
    groupings_at(DRAGONFLY)
}

/// [`groupings`], of the API at `base`.
pub fn groupings_at(base: &str) -> Result<(u16, Vec<u8>), NetError> {
    get(&format!("{}/category-groupings", base.trim().trim_end_matches('/')))
}

fn get(address: &str) -> Result<(u16, Vec<u8>), NetError> {
    let url = Url::parse(address)?;
    let reply = http::request(
        &url,
        &Request { method: "GET", headers: &[("Accept", "application/json")], body: None, patience: PATIENCE, max_body: MAX_ANSWER },
    )?;
    Ok((reply.status, reply.body))
}

/// `domain` as it is asked about; nothing goes out for anything that isn't a domain.
fn checked(domain: &str) -> Result<String, NetError> {
    domain_name(domain).ok_or_else(|| {
        let shown: String = domain.chars().filter(|c| !c.is_control()).take(80).collect();
        NetError::Config(format!("\"{shown}\" isn't a domain").into())
    })
}

fn nonsense(text: String) -> NetError {
    NetError::Proto(mailcraft_proto::ProtoError::Protocol(text.into()))
}

/// The DNS question for `domain`'s address (A, IN), recursion desired, with id 0 as RFC 8484
/// asks of a question sent with GET. `domain` has been checked: labels of at most 63 octets.
pub(crate) fn query(domain: &str) -> Vec<u8> {
    let mut out = vec![0, 0, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in domain.split('.').filter(|l| !l.is_empty()) {
        out.push(u8::try_from(label.len()).unwrap_or(63).min(63));
        out.extend(label.bytes().take(63));
    }
    out.push(0);
    out.extend(A.to_be_bytes());
    out.extend(IN.to_be_bytes());
    out
}

/// Whether a DNS answer says the name is blocked: one of its address records is `0.0.0.0`. A name
/// that doesn't exist, or has other addresses, isn't blocked. `None` for no DNS answer, or one that
/// says the server failed.
pub(crate) fn answer_blocks(message: &[u8]) -> Option<bool> {
    let byte = |at: usize| message.get(at).copied();
    let word = |at: usize| Some(u16::from_be_bytes([byte(at)?, byte(at + 1)?]));
    let flags = word(2)?;
    // An answer (QR), and the server neither failed nor refused (NOERROR, NXDOMAIN).
    if flags & 0x8000 == 0 || !matches!(flags & 0x000f, 0 | 3) {
        return None;
    }
    let (questions, answers) = (word(4)?, word(6)?);
    let mut at = 12;
    for _ in 0..questions.min(4) {
        at = skip_name(message, at)? + 4;
    }
    let mut blocked = false;
    for _ in 0..usize::from(answers).min(MAX_RECORDS) {
        at = skip_name(message, at)?;
        let (kind, class, length) = (word(at)?, word(at + 2)?, usize::from(word(at + 8)?));
        let data = message.get(at + 10..at + 10 + length)?;
        if class == IN && kind == A && data == [0, 0, 0, 0] {
            blocked = true;
        }
        // Anything else (a CNAME before the address, another type) is passed over.
        at += 10 + length;
    }
    Some(blocked)
}

/// Where the name at `at` ends: its labels, up to the empty one or a pointer to another name.
fn skip_name(message: &[u8], mut at: usize) -> Option<usize> {
    for _ in 0..128 {
        let length = *message.get(at)?;
        match length {
            0 => return Some(at + 1),
            // A pointer: two octets, and the name goes on elsewhere.
            l if l & 0xc0 == 0xc0 => return message.get(at + 1).map(|_| at + 2),
            l if l & 0xc0 == 0 => at += 1 + usize::from(l),
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
#[path = "controld_tests.rs"]
mod tests;
