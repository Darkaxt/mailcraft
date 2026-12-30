// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pictures from the web, for a message whose owner asked to see its pictures.
//!
//! A message names these addresses, so whoever wrote the message chose them. Asking for one must
//! not become a way for a stranger to reach what only the owner can reach, nor tell the stranger
//! more than "somebody asked". [`fetch`] therefore
//!
//! - speaks only to `http://` and `https://` addresses, and refuses one with a user name in it;
//! - sends nothing that says who is asking: no cookie (none is ever kept), no credentials, no
//!   referrer, and the same plain user agent as everything else in this crate. Every request
//!   reads the same but for the address: what kinds of picture are taken, and that they are to
//!   come as they are, not packed;
//! - looks the host's name up itself and refuses the lot when any of its addresses is this
//!   machine, a private or link-local network, or anything else that is not the public internet
//!   ([`is_public`]); it then connects to the very addresses it checked, so a name can't answer
//!   one thing when it is checked and another when it is used;
//! - follows at most [`MAX_REDIRECTS`] redirects, each new address checked in the same way;
//! - takes at most [`MAX_BYTES`] for a picture, the answers of the redirects on the way counted
//!   in and whatever it unpacks to as well, and gives the whole of it [`PATIENCE`] (twice that at
//!   most with [`fetch_unencrypted`]). A server
//!   that says "not now" (429, 503) is asked once more after a moment; nothing else is tried
//!   twice.
//!
//! An `http://` address, the message's or one a redirect leads to, is asked for over `https`
//! instead, and never otherwise by [`fetch`]. Unlike everything else in this crate a picture may
//! still be had over plain `http://`, by [`fetch_unencrypted`] alone: the host calls that one only
//! once `https` failed and the owner, told so, said yes to that message's pictures. Nothing secret
//! travels with the request. That is why the connections are made here and not by
//! [`crate::transport`], which goes on refusing unencrypted connections to anything but this
//! machine. The answer is read by [`crate::http`], within its limits.
//!
//! The web is not as tidy as its standards, so a few things are taken as they come: an address
//! with a space or an accented letter in it is written the way a browser writes it (`%20`); a
//! host with several addresses is tried at one after the other with a moment's head start each,
//! so that an address this machine can't get to (IPv6 on a network without it) costs that
//! moment and not the picture; and an answer that comes packed (`Content-Encoding: gzip` or
//! `deflate`) although nobody asked for that is unpacked, within the same limit.
//!
//! What comes back is as hostile as the message was. Whether it is a picture at all is for
//! whoever decodes it to find out.

use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use mailcraft_proto::ProtoError;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};

use crate::NetError;
use crate::http::{self, Url};

/// Largest picture taken, in bytes; what the redirects on the way to it answered counts too.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Most redirects followed on the way to one picture.
pub const MAX_REDIRECTS: usize = 5;
/// How long one picture may take, from looking its host up to its last byte, redirects included. With
/// [`fetch_unencrypted`] what servers without `https` cost in waiting is given back, up to as much again.
pub const PATIENCE: Duration = Duration::from_secs(30);
/// How long connecting to one address may take.
const CONNECT: Duration = Duration::from_secs(8);
/// The least time a server is given over `https` before it counts as having none, where a request in the
/// open may follow. (Connecting and the handshake.)
const FAIR: Duration = Duration::from_secs(10);
/// How long an address is given to answer before the next one of the host is tried beside it.
const HEAD_START: Duration = Duration::from_millis(300);
/// How long one read or write may take.
const IO: Duration = Duration::from_secs(10);
/// Most addresses of one host that are tried, and most that a lookup may give.
const MAX_ADDRESSES: usize = 4;
const MAX_LOOKED_UP: usize = 16;
/// What every request says of its sender: nothing about this machine or its owner. In the
/// browsers' form, because web firewalls (ModSecurity's rules among them) refuse a request whose
/// sender doesn't read like one, most often with 406 (#46).
const USER_AGENT: &str = "Mozilla/5.0 (compatible; MailCraft)";
/// The kinds of picture asked for. Servers that keep a picture in several kinds send a newer
/// one (WebP, AVIF) only to those who name it, so naming none of them gets the plain kinds.
/// Anything else is taken last rather than refused with 406 (#46): what comes is checked to be
/// a picture by its own bytes whatever it says it is.
const ACCEPT: &str = "image/png, image/jpeg, image/gif, image/*;q=0.5, */*;q=0.1";
/// How the picture is to come: as it is, not packed.
const ACCEPT_ENCODING: &str = "identity";
/// How much of an answer's beginning is kept, to read where a redirect leads.
const HEAD_KEPT: usize = 20 * 1024;
/// Writes interrupted in a row before giving up.
const MAX_INTERRUPTS: u32 = 100;
/// How long a server that says "not now" is left alone before it is asked the one more time:
/// what it says itself (`Retry-After`), within these.
pub(crate) const RETRY_WAIT: Duration = Duration::from_secs(1);
pub(crate) const MAX_RETRY_WAIT: Duration = Duration::from_secs(3);
/// Most ways of packing an answer may be packed in, one inside the other.
const MAX_CODINGS: usize = 2;

/// Why a picture was not downloaded. What each says reads on after "couldn't be downloaded:".
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PictureError {
    /// Not an `http://` or `https://` address, not an address at all, one with a user name in
    /// it, or one that is too long.
    #[error("its address isn't one that pictures are downloaded from")]
    Address,
    /// The address is this computer's, or of a network that is not the public internet.
    #[error("its address is on this computer or a private network, where mail may not reach")]
    NotPublic,
    #[error("its address led on to too many others")]
    TooManyRedirects,
    #[error("{}", status_text(*.0))]
    Status(u16),
    /// More than [`MAX_BYTES`], as the server says or as it turned out.
    #[error("it is larger than {} MB", MAX_BYTES / (1024 * 1024))]
    TooLarge,
    /// The whole of [`PATIENCE`] went by, or the server said nothing for too long.
    #[error("the server took too long")]
    TimedOut,
    /// The owner no longer wants it ([`Cancel`]): nothing more was asked or read.
    #[error("it was stopped")]
    Cancelled,
    /// It came packed in a way that isn't unpacked here, or what was packed is damaged.
    #[error("the server sent it packed in a way that can't be read")]
    Packed,
    /// Its address is an `http://` one and its server has no `https`: no encrypted connection to it
    /// was made (refused, silent, or a certificate that is no good). Not one that has it and then
    /// didn't give the picture.
    #[error("its server couldn't be reached over an encrypted connection")]
    NoHttps,
    #[error(transparent)]
    Net(#[from] NetError),
}

/// What a status that is neither a picture nor a redirect comes to, in words.
fn status_text(status: u16) -> String {
    match status {
        401 | 403 => format!("the server won't hand it out ({status})"),
        404 | 410 => format!("it is no longer there ({status})"),
        429 => format!("the server is being asked too often just now ({status})"),
        500..=599 => format!("the server has trouble of its own ({status})"),
        _ => format!("the server answered {status} instead of a picture"),
    }
}

/// Download the picture at `url`, an address a message gave, as the module's notes describe.
///
/// It blocks, for [`PATIENCE`] at most, so a host calls it on a background thread. The bytes are
/// whatever the server sent, [`MAX_BYTES`] of them at most: hostile, and not necessarily a picture.
/// An `http://` address is asked for over `https` alone, and so is one a redirect leads to
/// ([`PictureError::NoHttps`] when nothing answers there).
pub fn fetch(url: &str) -> Result<Vec<u8>, PictureError> {
    fetch_with(url, &Reach::web(), &Limits::encrypted())
}

/// [`fetch`], but over plain `http` from a server that has no `https`: whoever is on the way sees
/// which picture is asked for, and may change what comes. Only for a picture that [`fetch`] couldn't
/// get, once the owner was told that and said yes. Each server on the way to it, the first and any a
/// redirect leads to, is asked over `https` first: the yes is for those that don't answer there. It
/// blocks for twice [`PATIENCE`] at most.
pub fn fetch_unencrypted(url: &str) -> Result<Vec<u8>, PictureError> {
    fetch_unencrypted_with(url, &Reach::web())
}

/// [`fetch_unencrypted`], with the reach said.
fn fetch_unencrypted_with(url: &str, reach: &Reach<'_>) -> Result<Vec<u8>, PictureError> {
    fetch_with(url, reach, &Limits::or_plain())
}

/// [`fetch`] that stops when `cancel` is signalled, from any thread: no connection is begun, no
/// redirect followed, no retry made after it, and a read or write waiting ends within a moment
/// ([`PictureError::Cancelled`]). What had arrived is dropped.
pub fn fetch_cancellable(url: &str, cancel: &Cancel) -> Result<Vec<u8>, PictureError> {
    fetch_with_cancel(url, &Reach::web(), &Limits::encrypted(), cancel)
}

/// [`fetch_cancellable`] for a picture a person chose to take (one pasted from the clipboard):
/// only `https://`, the address given and every one a redirect leads to, so that what is asked
/// for is never sent unencrypted. [`PictureError::Address`] for an `http://` one, unsent.
pub fn fetch_secure_cancellable(url: &str, cancel: &Cancel) -> Result<Vec<u8>, PictureError> {
    fetch_with_cancel(url, &Reach::web(), &Limits { https_only: true, ..Limits::default() }, cancel)
}

/// A signal to stop a download: cheap to clone, every clone is the same signal, and once given
/// it stays given.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Give the signal.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// How long a wait goes by before the signal is looked at again.
const SLICE: Duration = Duration::from_millis(100);

/// How much one picture may cost.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub(crate) max_bytes: usize,
    pub(crate) patience: Duration,
    pub(crate) connect: Duration,
    /// What one address of a host gets before the next is tried beside it.
    pub(crate) head_start: Duration,
    /// How long a server that says "not now" is left alone, when it doesn't say.
    pub(crate) retry_wait: Duration,
    /// Only `https://` addresses, the first and every one a redirect leads to: a picture a person
    /// chose to take ([`fetch_secure_cancellable`]), whose address must not travel unencrypted.
    pub(crate) https_only: bool,
    /// An `http://` address, the first or one a redirect leads to, is asked for over `https`
    /// ([`over_https`]): a message's pictures, but for the ones the owner said yes to otherwise.
    pub(crate) upgrade: bool,
    /// With `upgrade`: one whose server has no `https` is then asked for as it stands
    /// ([`fetch_unencrypted`]).
    pub(crate) or_plain: bool,
    /// With `or_plain`: the least time a server is given over `https` ([`FAIR`]).
    pub(crate) fair: Duration,
}

impl Limits {
    /// What a message's pictures are fetched with: nothing goes unencrypted.
    pub(crate) fn encrypted() -> Self {
        Limits { upgrade: true, ..Limits::default() }
    }

    /// The same once the owner said yes to plain `http`, where a server has nothing else.
    pub(crate) fn or_plain() -> Self {
        Limits { or_plain: true, ..Limits::encrypted() }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_bytes: MAX_BYTES,
            patience: PATIENCE,
            connect: CONNECT,
            head_start: HEAD_START,
            retry_wait: RETRY_WAIT,
            https_only: false,
            upgrade: false,
            or_plain: false,
            fair: FAIR,
        }
    }
}

/// Whether `at` may be asked for under `limits`: any address a picture is taken from, or only a
/// secure one ([`Limits::https_only`]).
pub(crate) fn scheme_allowed(limits: &Limits, at: &Url) -> Result<(), PictureError> {
    if limits.https_only && !at.secure { Err(PictureError::Address) } else { Ok(()) }
}

/// A way of connecting that stands in for the system's, for the tests.
#[cfg(test)]
pub(crate) type Dial = Arc<dyn Fn(SocketAddr, Duration) -> std::io::Result<TcpStream> + Send + Sync>;

/// Where names lead, and where connections may go.
///
/// There is one of these outside the tests, [`Reach::web`]: the system's names, and the public
/// internet only. The tests have no internet and must not use it, so they alone can name
/// addresses of this machine that stand in for it (`stand_ins` does not exist in any other
/// build, and nothing at run time, no setting and no variable, can add to it), and they alone
/// can say how an address answers (`dial`: one that never does, without a network that has one).
pub(crate) struct Reach<'a> {
    /// The addresses of a host by its name, found in the time given; none when it has none.
    pub(crate) lookup: &'a dyn Fn(&str, u16, Duration, &Cancel) -> Vec<SocketAddr>,
    #[cfg(test)]
    pub(crate) stand_ins: &'a [SocketAddr],
    #[cfg(test)]
    pub(crate) dial: Option<Dial>,
}

impl Reach<'static> {
    pub(crate) fn web() -> Reach<'static> {
        Reach {
            lookup: &system_lookup,
            #[cfg(test)]
            stand_ins: &[],
            #[cfg(test)]
            dial: None,
        }
    }
}

impl Reach<'_> {
    fn allows(&self, address: &SocketAddr) -> bool {
        #[cfg(test)]
        if self.stand_ins.contains(address) {
            return true;
        }
        is_public(address.ip())
    }
}

/// Whether an address is one of the public internet's: not this machine, not a private,
/// carrier, link-local or site-local network, not multicast or broadcast, and not one of the
/// ranges set aside for documentation, benchmarks, relays and protocols. An IPv6 address that
/// carries an IPv4 one (mapped, or through NAT64) is judged by the one it carries.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => match carried_v4(ip) {
            Some(inner) => is_public_v4(inner),
            None => is_public_v6(ip),
        },
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let set_aside = a == 0 // "this network"; 0.0.0.0 is this machine on some systems
        || a == 10 // private
        || (a == 100 && (64..128).contains(&b)) // shared by a carrier's customers
        || a == 127 // this machine
        || (a == 169 && b == 254) // link-local, and where clouds keep their metadata
        || (a == 172 && (16..32).contains(&b)) // private
        || (a == 192 && b == 0 && (c == 0 || c == 2)) // protocol assignments; documentation
        || (a == 192 && b == 88 && c == 99) // relays to IPv6
        || (a == 192 && b == 168) // private
        || (a == 198 && (18..20).contains(&b)) // benchmarks
        || (a == 198 && b == 51 && c == 100) // documentation
        || (a == 203 && b == 0 && c == 113) // documentation
        || a >= 224; // multicast, reserved, broadcast
    !set_aside
}

/// The IPv4 address an IPv6 one stands for: `::ffff:a.b.c.d`, or `64:ff9b::a.b.c.d` (NAT64).
fn carried_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return Some(mapped);
    }
    let [a, b, c, d, e, f, g, h] = ip.segments();
    let [g1, g2] = g.to_be_bytes();
    let [h1, h2] = h.to_be_bytes();
    ([a, b, c, d, e, f] == [0x64, 0xff9b, 0, 0, 0, 0]).then(|| Ipv4Addr::new(g1, g2, h1, h2))
}

/// Whether an IPv6 address is in the public ranges accepted for pictures: `2000::/3`
/// except the protocol, documentation and 6to4 ranges excluded below. [`is_public`]
/// checks IPv4-mapped and well-known NAT64 addresses by their carried IPv4 address first.
fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [a, b, ..] = ip.segments();
    // What is handed out to the internet at large is 2000::/3 (so not ::1, fc00::/7, fe80::/10,
    // ff00::/8), less what is set aside inside it.
    let handed_out = a & 0xe000 == 0x2000;
    let set_aside = (a == 0x2001 && (b < 0x0200 || b == 0x0db8)) // protocol assignments and documentation
        || a == 0x2002 // 6to4: an IPv4 address in disguise
        || (a == 0x3fff && b < 0x1000); // documentation
    handed_out && !set_aside
}

/// Run `work` on a thread of its own and wait `patience` for it; `None` when it took longer
/// (the thread is left to finish by itself); `None` at once too when `cancel` is given meanwhile.
fn within<T: Send + 'static>(patience: Duration, cancel: &Cancel, work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("picture lookup".into()).spawn(move || {
        let _ = tx.send(work());
    });
    spawned.ok()?;
    receive(&rx, patience, cancel).ok()
}

/// The system's answer to "where is `host`". The system takes its own time over a name whose
/// servers don't answer, so it is asked on a thread that can be left behind.
fn system_lookup(host: &str, port: u16, patience: Duration, cancel: &Cancel) -> Vec<SocketAddr> {
    let host = host.to_string();
    let look = move || (host.as_str(), port).to_socket_addrs().map(|found| found.take(MAX_LOOKED_UP).collect::<Vec<_>>()).unwrap_or_default();
    within(patience, cancel, look).unwrap_or_default()
}

fn problem(text: &str) -> PictureError {
    PictureError::Net(NetError::Proto(ProtoError::Io(text.into())))
}

fn unreachable_host(host: &str, reason: &str) -> PictureError {
    PictureError::Net(NetError::Connect { host: host.to_string(), reason: reason.into() })
}

/// What an error of reading an answer comes to here.
pub(crate) fn reading(error: NetError) -> PictureError {
    if http::is_too_long(&error) {
        PictureError::TooLarge
    } else if http::is_too_slow(&error) {
        PictureError::TimedOut
    } else {
        PictureError::Net(error)
    }
}

/// What follows `scheme://` the way it is written on the wire. A message writes its addresses
/// as it likes: a space, a quote or a letter that isn't ASCII in the path or the query becomes
/// `%XX` (of its UTF-8), as a browser has it. The host is left as it is, and so is everything
/// that can't be part of an address at all (a control character): what reads the result
/// refuses those.
fn escaped(rest: &str) -> String {
    let at = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at_checked(at).unwrap_or((rest, ""));
    let mut out = String::with_capacity(rest.len().saturating_add(16));
    out.push_str(authority);
    for c in tail.chars() {
        if c == ' ' || matches!(c, '"' | '<' | '>' | '`') || (!c.is_ascii() && !c.is_control()) {
            let mut utf8 = [0u8; 4];
            for b in c.encode_utf8(&mut utf8).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Make an `http://` address the `https://` one of the same place; whether it was one. A port it
/// names is kept, unless it is `http`'s own (80).
pub(crate) fn over_https(at: &mut Url) -> bool {
    if at.secure {
        return false;
    }
    at.secure = true;
    if at.port == 80 {
        at.port = 0;
    }
    true
}

/// Read `text` as the address of a picture: `http://` or `https://`, a host, a port perhaps, a
/// path. What follows a `#` is dropped (it is never sent).
pub(crate) fn address(text: &str) -> Result<Url, PictureError> {
    let text = text.trim().split('#').next().unwrap_or("");
    // (Longer than this it is no address, whatever is in it; and nothing longer is rewritten.)
    if text.len() > http::MAX_LONG_URL {
        return Err(PictureError::Address);
    }
    let (scheme, rest) = text.split_once("://").ok_or(PictureError::Address)?;
    let secure = match scheme {
        s if s.eq_ignore_ascii_case("https") => true,
        s if s.eq_ignore_ascii_case("http") => false,
        _ => return Err(PictureError::Address),
    };
    // `Url` reads an `https://` address to anywhere, and is as strict with it as is wanted of
    // both kinds: no user name, no white space or control characters, a real port.
    let mut url = Url::parse_within(&format!("https://{}", escaped(rest)), http::MAX_LONG_URL).map_err(|_| PictureError::Address)?;
    url.secure = secure;
    url.path = without_dots(&url.path);
    Ok(url)
}

/// A path (and its query) with its `.` and `..` steps taken, the way a browser takes them
/// before it asks: `/a/b/../c.png` is `/a/c.png`, and no step climbs above the top.
fn without_dots(path: &str) -> String {
    let (steps, query) = match path.find('?') {
        Some(at) => path.split_at_checked(at).unwrap_or((path, "")),
        None => (path, ""),
    };
    if !steps.split('/').any(|step| step == "." || step == "..") {
        return path.to_string();
    }
    let mut kept: Vec<&str> = Vec::new();
    let mut folder = false;
    for step in steps.split('/').skip(1) {
        folder = matches!(step, "." | "..");
        match step {
            "." => {}
            ".." => drop(kept.pop()),
            step => kept.push(step),
        }
    }
    // A path that ends in a step up or a step in place ends at a folder.
    format!("/{}{}{query}", kept.join("/"), if folder && !kept.is_empty() { "/" } else { "" })
}

/// The host as a request names it: with its port when that isn't the usual one.
fn authority(url: &Url) -> String {
    let host = if url.host.contains(':') { format!("[{}]", url.host) } else { url.host.clone() };
    if url.port == 0 { host } else { format!("{host}:{}", url.port) }
}

/// The address a redirect leads to: a whole one, or one written from where `from` is.
pub(crate) fn follow(from: &Url, location: &str) -> Result<Url, PictureError> {
    let location = location.trim();
    if location.is_empty() || location.len() > http::MAX_LONG_URL {
        return Err(PictureError::Address);
    }
    let scheme = if from.secure { "https" } else { "http" };
    let names_scheme = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
    if location.split_once("://").is_some_and(|(before, _)| names_scheme(before)) {
        return address(location);
    }
    if location.starts_with("//") {
        return address(&format!("{scheme}:{location}"));
    }
    if location.starts_with('/') {
        return address(&format!("{scheme}://{}{location}", authority(from)));
    }
    // Beside where `from` is. A first step with a colon in it would be a scheme, not a path.
    let first = location.split(['/', '?']).next().unwrap_or("");
    if first.contains(':') {
        return Err(PictureError::Address);
    }
    let path = from.path.split('?').next().unwrap_or("/");
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    address(&format!("{scheme}://{}{folder}/{location}", authority(from)))
}

/// What the headers of an answer say that matters here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Said {
    /// Where a redirect says it leads (`Location`).
    pub(crate) location: Option<String>,
    /// How the body is packed (`Content-Encoding`), in lower case; all of them when it says so
    /// more than once, in the order they were applied.
    pub(crate) coding: Option<String>,
    /// How many seconds the server asks to be left alone for (`Retry-After`, when it is a number).
    pub(crate) retry_after: Option<u64>,
    /// The server's marks of what it sent (`ETag`, `Last-Modified`): the first of each.
    pub(crate) etag: Option<String>,
    pub(crate) last_modified: Option<String>,
    /// The character set `Content-Type` names (`charset=`), as written.
    pub(crate) charset: Option<String>,
}

/// The headers of the answer that `head` begins with.
fn said(head: &[u8]) -> Said {
    let mut lines = head.split(|b| *b == b'\n').map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    // "Go on" answers may come before the one that counts; `http` puts up with as many.
    for _ in 0..5 {
        let Some(status) = lines
            .next()
            .and_then(|line| String::from_utf8_lossy(line).split(' ').filter(|word| !word.is_empty()).nth(1).and_then(|s| s.parse::<u16>().ok()))
        else {
            break;
        };
        let mut said = Said::default();
        for line in lines.by_ref() {
            if line.is_empty() {
                break;
            }
            let line = String::from_utf8_lossy(line);
            let Some((name, value)) = line.split_once(':') else { continue };
            let (name, value) = (name.trim(), value.trim());
            if name.eq_ignore_ascii_case("location") {
                // The first one counts.
                said.location.get_or_insert_with(|| value.to_string());
            } else if name.eq_ignore_ascii_case("content-encoding") {
                let more = value.to_ascii_lowercase();
                said.coding = Some(match said.coding.take() {
                    Some(earlier) => format!("{earlier},{more}"),
                    None => more,
                });
            } else if name.eq_ignore_ascii_case("retry-after") {
                said.retry_after = value.parse::<u64>().ok().or(said.retry_after);
            } else if name.eq_ignore_ascii_case("content-type") {
                let named =
                    value.split(';').skip(1).filter_map(|part| part.split_once('=')).find(|(key, _)| key.trim().eq_ignore_ascii_case("charset"));
                if let Some((_, label)) = named {
                    said.charset.get_or_insert_with(|| label.trim().trim_matches('"').chars().take(40).collect());
                }
            } else if name.eq_ignore_ascii_case("etag") {
                said.etag.get_or_insert_with(|| value.to_string());
            } else if name.eq_ignore_ascii_case("last-modified") {
                said.last_modified.get_or_insert_with(|| value.to_string());
            }
        }
        if !(100..200).contains(&status) {
            return said;
        }
    }
    Said::default()
}

/// A body as it was before it was packed: `coding` is what its `Content-Encoding` says. No more
/// than `max` bytes come out, however little went in.
pub(crate) fn unpack(body: Vec<u8>, coding: &str, max: usize) -> Result<Vec<u8>, PictureError> {
    // Applied in the order they are written, so undone from the last.
    let codings: Vec<&str> = coding.split(',').map(str::trim).filter(|c| !c.is_empty() && *c != "identity").collect();
    if codings.len() > MAX_CODINGS {
        return Err(PictureError::Packed);
    }
    let mut body = body;
    for coding in codings.into_iter().rev() {
        body = match coding {
            // Some servers say so of a body they send as it is.
            "gzip" | "x-gzip" if !body.starts_with(&[0x1f, 0x8b]) => body,
            "gzip" | "x-gzip" => inflate(flate2::read::MultiGzDecoder::new(body.as_slice()), max)?,
            // "deflate" is zlib's wrapping by the book, and bare deflate from servers that took
            // the name at its word.
            "deflate" => match inflate(flate2::read::ZlibDecoder::new(body.as_slice()), max) {
                Err(PictureError::Packed) => inflate(flate2::read::DeflateDecoder::new(body.as_slice()), max)?,
                unpacked => unpacked?,
            },
            _ => return Err(PictureError::Packed),
        };
    }
    Ok(body)
}

/// Everything `packed` unpacks to, when that is no more than `max` bytes.
fn inflate(packed: impl Read, max: usize) -> Result<Vec<u8>, PictureError> {
    let mut out = Vec::new();
    let limit = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
    // A few bytes can unpack to a great many: no more than the limit is ever taken out.
    match packed.take(limit).read_to_end(&mut out) {
        Ok(_) if out.len() > max => Err(PictureError::TooLarge),
        Ok(_) => Ok(out),
        Err(_) => Err(PictureError::Packed),
    }
}

/// The addresses in the order they are tried: as they were found, but with the two kinds (IPv6
/// and IPv4) taking turns, so that the second one tried is of the other kind when there is one.
fn in_turns(found: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let first_is_v6 = found.first().is_some_and(SocketAddr::is_ipv6);
    let (mut same, mut other): (std::collections::VecDeque<_>, std::collections::VecDeque<_>) =
        found.into_iter().partition(|address| address.is_ipv6() == first_is_v6);
    let mut out = Vec::with_capacity(same.len() + other.len());
    while !same.is_empty() || !other.is_empty() {
        out.extend(same.pop_front());
        out.extend(other.pop_front());
    }
    out
}

/// The addresses of `host` to connect to, every one of them checked.
fn addresses(host: &str, port: u16, reach: &Reach<'_>, deadline: Instant, cancel: &Cancel) -> Result<Vec<SocketAddr>, PictureError> {
    let name = host.trim_end_matches('.').to_ascii_lowercase();
    if name == "localhost" || name.ends_with(".localhost") {
        return Err(PictureError::NotPublic);
    }
    let found = match host.parse::<IpAddr>() {
        // An address needs no looking up, and no resolver gets to read it its own way.
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => (reach.lookup)(host, port, deadline.saturating_duration_since(Instant::now()), cancel),
    };
    if found.is_empty() {
        return Err(unreachable_host(host, "the name couldn't be looked up"));
    }
    // One address that isn't public refuses them all: a name that points both at the internet
    // and into the owner's network is up to no good.
    if !found.iter().all(|address| reach.allows(address)) {
        return Err(PictureError::NotPublic);
    }
    Ok(in_turns(found).into_iter().take(MAX_ADDRESSES).collect())
}

/// A connection to the first of `addresses` that takes one, and to nothing else.
///
/// They are tried in their order, each on a thread of its own with a head start on the next:
/// one that answers at once is the only one tried, one that refuses makes way at once, and one
/// that says nothing (an address of a kind this machine has no way to) costs the head start and
/// no more. A thread that is left behind ends with its own time, and closes what it opened.
fn connect(
    addresses: &[SocketAddr],
    host: &str,
    reach: &Reach<'_>,
    limits: &Limits,
    deadline: Instant,
    cancel: &Cancel,
) -> Result<TcpStream, PictureError> {
    #[cfg(not(test))]
    let _ = reach;
    let mut reason = "no address was found for the name";
    let (tx, rx) = mpsc::channel::<std::io::Result<TcpStream>>();
    let mut waiting = addresses.iter().copied();
    let (mut tried, mut failed) = (0usize, 0usize);
    loop {
        if cancel.is_cancelled() {
            return Err(PictureError::Cancelled);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            reason = "the server didn't answer";
            break;
        }
        let mut more = waiting.len() > 0;
        if more && let Some(address) = waiting.next() {
            let (tx, patience) = (tx.clone(), left.min(limits.connect));
            #[cfg(test)]
            let stand_in = reach.dial.clone();
            let attempt = move || {
                // The system's way of connecting (or, in the tests, the way they say).
                #[cfg(test)]
                let made = match &stand_in {
                    Some(stand_in) => stand_in(address, patience),
                    None => TcpStream::connect_timeout(&address, patience),
                };
                #[cfg(not(test))]
                let made = TcpStream::connect_timeout(&address, patience);
                // Nobody may be listening any more: then what was opened is closed here.
                let _ = tx.send(made);
            };
            tried += 1;
            if std::thread::Builder::new().name("picture connection".into()).spawn(attempt).is_err() {
                failed += 1;
                reason = "the network couldn't get there";
            }
            more = waiting.len() > 0;
        }
        if failed >= tried && !more {
            break;
        }
        // While there is another address to try, this one has its head start; the last ones
        // have all the time that is left.
        let wait = if more { left.min(limits.head_start) } else { left };
        match receive(&rx, wait, cancel) {
            Ok(Ok(tcp)) => {
                let _ = tcp.set_nodelay(true);
                return Ok(tcp);
            }
            Ok(Err(e)) => {
                failed += 1;
                reason = match e.kind() {
                    ErrorKind::ConnectionRefused => "the server refused the connection",
                    ErrorKind::TimedOut | ErrorKind::WouldBlock => "the server didn't answer",
                    _ => "the network couldn't get there",
                };
                if failed >= tried && !more {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) if more => {}
            Err(_) => {
                reason = "the server didn't answer";
                break;
            }
        }
    }
    Err(unreachable_host(host, reason))
}

/// `rx.recv_timeout(wait)`, in slices, ending early (as a timeout) when `cancel` is given.
fn receive<T>(rx: &mpsc::Receiver<T>, wait: Duration, cancel: &Cancel) -> Result<T, mpsc::RecvTimeoutError> {
    let until = Instant::now() + wait;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left.min(SLICE)) {
            Err(mpsc::RecvTimeoutError::Timeout) if !left.is_zero() && left > SLICE && !cancel.is_cancelled() => {}
            done => return done,
        }
    }
}

/// A socket that gives up when the picture's time is up: no read or write waits past it.
struct Timed {
    tcp: TcpStream,
    deadline: Instant,
    cancel: Cancel,
}

impl Timed {
    fn ready(&self) -> std::io::Result<()> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        if self.cancel.is_cancelled() {
            return Err(ErrorKind::ConnectionAborted.into());
        }
        // No time at all would mean "wait for ever". A wait is cut into slices, so that the signal is seen.
        let wait = Some(left.min(SLICE).max(Duration::from_millis(1)));
        self.tcp.set_read_timeout(wait)?;
        self.tcp.set_write_timeout(wait)
    }
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let began = Instant::now();
        loop {
            self.ready()?;
            match self.tcp.read(buf) {
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) && began.elapsed() < IO => {}
                done => return done,
            }
        }
    }
}

impl Write for Timed {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let began = Instant::now();
        loop {
            self.ready()?;
            match self.tcp.write(buf) {
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) && began.elapsed() < IO => {}
                done => return done,
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.ready()?;
        self.tcp.flush()
    }
}

/// A connection, encrypted or not.
enum Line {
    Plain(Timed),
    Tls(Box<StreamOwned<ClientConnection, Timed>>),
}

impl Read for Line {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Line::Plain(plain) => plain.read(buf),
            Line::Tls(tls) => tls.read(buf),
        }
    }
}

impl Write for Line {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Line::Plain(plain) => plain.write(buf),
            Line::Tls(tls) => tls.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Line::Plain(plain) => plain.flush(),
            Line::Tls(tls) => tls.flush(),
        }
    }
}

/// The TLS settings, the same check as for mail: the system's check of the certificate, which
/// must also match the server's name (`crate::tls`).
fn tls_config() -> Result<Arc<ClientConfig>, String> {
    crate::tls::client_config(crate::tls::Purpose::Picture)
}

/// What went wrong in a handshake, in a few plain words: the text of the library says all of
/// it, with times to the second and every name a certificate has.
fn handshake_trouble(error: &std::io::Error) -> String {
    use rustls::{CertificateError as Cert, Error};
    match error.kind() {
        ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted => return "the server closed the connection".into(),
        _ => {}
    }
    let plain = match error.get_ref().and_then(|inner| inner.downcast_ref::<Error>()) {
        Some(Error::InvalidCertificate(Cert::Expired | Cert::ExpiredContext { .. })) => "its certificate has run out",
        Some(Error::InvalidCertificate(Cert::NotValidYet | Cert::NotValidYetContext { .. })) => "its certificate isn't good yet",
        Some(Error::InvalidCertificate(Cert::NotValidForName | Cert::NotValidForNameContext { .. })) => "its certificate is for another name",
        Some(Error::InvalidCertificate(Cert::UnknownIssuer)) => "its certificate doesn't lead back to an authority that is trusted",
        Some(Error::InvalidCertificate(Cert::Revoked)) => "its certificate was taken back",
        Some(Error::InvalidCertificate(_)) => "its certificate isn't good",
        Some(Error::AlertReceived(_) | Error::PeerIncompatible(_)) => "the server and this program have no way of encrypting in common",
        _ => return error.to_string().chars().filter(|c| !c.is_control()).take(200).collect(),
    };
    plain.into()
}

/// Shake hands over `line` and check the server's certificate against `host`.
fn secure(mut line: Timed, host: &str) -> Result<Line, PictureError> {
    let failed = |reason: String| PictureError::Net(NetError::Tls { host: host.to_string(), reason: reason.into() });
    let config = tls_config().map_err(failed)?;
    let name = ServerName::try_from(host.to_string()).map_err(|_| failed("its name isn't one a certificate can be checked against".into()))?;
    let mut connection = ClientConnection::new(config, name).map_err(|e| failed(e.to_string()))?;
    // Now, so that a bad certificate is reported as one. Every wait in it ends with the picture's time.
    while connection.is_handshaking() {
        connection.complete_io(&mut line).map_err(|e| match e.kind() {
            ErrorKind::TimedOut | ErrorKind::WouldBlock => PictureError::TimedOut,
            _ => failed(handshake_trouble(&e)),
        })?;
    }
    Ok(Line::Tls(Box::new(StreamOwned::new(connection, line))))
}

/// Not `write_all`: that retries an interrupted write for ever.
fn send(line: &mut Line, mut bytes: &[u8]) -> Result<(), PictureError> {
    let failed = |e: &std::io::Error| match e.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => PictureError::TimedOut,
        _ => problem("the server closed the connection"),
    };
    let mut interrupts = 0;
    while !bytes.is_empty() {
        match line.write(bytes) {
            Ok(0) => return Err(problem("the server closed the connection")),
            Ok(n) => bytes = bytes.get(n..).unwrap_or(&[]),
            Err(e) if e.kind() == ErrorKind::Interrupted && interrupts < MAX_INTERRUPTS => interrupts += 1,
            Err(e) => return Err(failed(&e)),
        }
    }
    line.flush().map_err(|e| failed(&e))
}

/// A stream that keeps the beginning of what is read from it.
struct Kept<'a, R> {
    inner: &'a mut R,
    head: Vec<u8>,
}

impl<R: Read> Read for Kept<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        let room = HEAD_KEPT.saturating_sub(self.head.len());
        self.head.extend_from_slice(buf.get(..n.min(room)).unwrap_or(&[]));
        Ok(n)
    }
}

/// What one address answered.
pub(crate) struct Answer {
    pub(crate) status: u16,
    /// As it came, packed or not.
    pub(crate) body: Vec<u8>,
    pub(crate) said: Said,
}

/// What a GET says besides where it goes and who is asking (nothing).
#[derive(Clone, Copy)]
pub(crate) struct Sent<'a> {
    /// The kinds of answer asked for (`Accept`).
    pub(crate) accept: &'a str,
    /// More header lines, each ending in CRLF: made by the caller from values it has checked.
    pub(crate) extra: &'a str,
    /// The address was an `http://` one, asked for over `https` instead ([`over_https`]).
    pub(crate) upgraded: bool,
}

const PICTURE: Sent<'static> = Sent { accept: ACCEPT, extra: "", upgraded: false };

/// One GET, on a connection of its own, to an address that was checked first; a POST of `form`
/// (`application/x-www-form-urlencoded`) instead when there is one.
fn ask(
    url: &Url,
    reach: &Reach<'_>,
    limits: &Limits,
    max_bytes: usize,
    deadline: Instant,
    form: Option<&str>,
    cancel: &Cancel,
) -> Result<Answer, PictureError> {
    ask_with(url, reach, limits, max_bytes, deadline, form, &PICTURE, cancel)
}

/// [`ask`], saying what is asked for besides.
#[allow(clippy::too_many_arguments)]
pub(crate) fn ask_with(
    url: &Url,
    reach: &Reach<'_>,
    limits: &Limits,
    max_bytes: usize,
    deadline: Instant,
    form: Option<&str>,
    sent: &Sent<'_>,
    cancel: &Cancel,
) -> Result<Answer, PictureError> {
    if cancel.is_cancelled() {
        return Err(PictureError::Cancelled);
    }
    let port = match (url.port, url.secure) {
        (0, true) => 443,
        (0, false) => 80,
        (port, _) => port,
    };
    let addresses = addresses(&url.host, port, reach, deadline, cancel)?;
    // (From here on: the looking up of its name is no time that the server had.)
    let begun = Instant::now();
    let had = deadline.saturating_duration_since(begun);
    let unencrypted = |e: PictureError| match e {
        // A server that had only a rest of the time says nothing of its `https` by not answering.
        PictureError::Net(_) | PictureError::TimedOut if sent.upgraded && limits.or_plain && had < limits.fair && begun.elapsed() + SLICE >= had => {
            PictureError::TimedOut
        }
        PictureError::Net(_) | PictureError::TimedOut if sent.upgraded => PictureError::NoHttps,
        e => e,
    };
    let tcp = connect(&addresses, &url.host, reach, limits, deadline, cancel).map_err(unencrypted)?;
    if cancel.is_cancelled() {
        return Err(PictureError::Cancelled);
    }
    let line = Timed { tcp, deadline, cancel: cancel.clone() };
    let mut line = if url.secure { secure(line, &url.host).map_err(unencrypted)? } else { Line::Plain(line) };
    // The address was checked when it was read: nothing in it can end a line early. And this is
    // all that is ever said: what to send, to whom, how, and that nothing more will be asked.
    let request = match form {
        None => format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {USER_AGENT}\r\nAccept: {}\r\nAccept-Encoding: {ACCEPT_ENCODING}\r\n{}Connection: close\r\n\r\n",
            url.path,
            authority(url),
            sent.accept,
            sent.extra
        ),
        Some(form) => format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {USER_AGENT}\r\nAccept: */*\r\nAccept-Encoding: {ACCEPT_ENCODING}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{form}",
            url.path,
            authority(url),
            form.len()
        ),
    };
    send(&mut line, request.as_bytes())?;
    let mut kept = Kept { inner: &mut line, head: Vec::new() };
    let started = Instant::now();
    let reply = http::read_reply(&mut kept, started, deadline.saturating_duration_since(started), max_bytes).map_err(reading)?;
    // A refusal is worth seeing in Copy Diagnostics; the address never is.
    if reply.status >= 400 {
        log::info!("a picture's server answered {} ({} bytes)", reply.status, reply.body.len());
    } else {
        log::debug!("a picture's server answered {} ({} bytes)", reply.status, reply.body.len());
    }
    Ok(Answer { status: reply.status, body: reply.body, said: said(&kept.head) })
}

/// [`fetch`], with the reach and the limits said.
fn fetch_with(url: &str, reach: &Reach<'_>, limits: &Limits) -> Result<Vec<u8>, PictureError> {
    fetch_with_cancel(url, reach, limits, &Cancel::new())
}

/// [`fetch_with`] that ends with [`PictureError::Cancelled`] once `cancel` is given, whatever it was doing.
fn fetch_with_cancel(url: &str, reach: &Reach<'_>, limits: &Limits, cancel: &Cancel) -> Result<Vec<u8>, PictureError> {
    let result = fetch_loop(url, reach, limits, cancel);
    if cancel.is_cancelled() { Err(PictureError::Cancelled) } else { result }
}

fn fetch_loop(url: &str, reach: &Reach<'_>, limits: &Limits, cancel: &Cancel) -> Result<Vec<u8>, PictureError> {
    let mut deadline = Instant::now() + limits.patience;
    // (What servers without `https` cost in waiting is given back, to this at most.)
    let latest = deadline + limits.patience;
    let mut at = address(url)?;
    scheme_allowed(limits, &at)?;
    // The servers found to have no `https`, which aren't tried again.
    let mut without: Vec<(String, u16)> = Vec::new();
    let mut given = at.clone();
    let mut upgraded = limits.upgrade && over_https(&mut at);
    let mut left = limits.max_bytes;
    let (mut redirects, mut asked_again) = (0, false);
    // The address itself, then as many redirects as are followed, and one asking again; each of the
    // addresses once more without `https`: the turns are counted.
    loop {
        let begun = Instant::now();
        let answer = match ask_with(&at, reach, limits, left, deadline, None, &Sent { upgraded, ..PICTURE }, cancel) {
            // (Once for each address: it is asked for as it stands from here on.)
            Err(PictureError::NoHttps) if limits.or_plain && upgraded => {
                deadline = (deadline + begun.elapsed()).min(latest);
                without.push((given.host.clone(), given.port));
                at = given.clone();
                upgraded = false;
                continue;
            }
            answer => answer?,
        };
        match answer.status {
            // What came packed (nobody asked for that) is unpacked, to no more than may be taken.
            200 => {
                return match &answer.said.coding {
                    Some(coding) => unpack(answer.body, coding, left),
                    None => Ok(answer.body),
                };
            }
            301 | 302 | 303 | 307 | 308 => {
                if redirects >= MAX_REDIRECTS {
                    return Err(PictureError::TooManyRedirects);
                }
                redirects += 1;
                let location = answer.said.location.ok_or(PictureError::Status(answer.status))?;
                at = follow(&at, &location)?;
                // (Before anything is asked of it: a downgrade to `http://` is refused unsent.)
                scheme_allowed(limits, &at)?;
                given = at.clone();
                let has_none = without.iter().any(|(host, port)| *host == at.host && *port == at.port);
                upgraded = limits.upgrade && !has_none && over_https(&mut at);
                left = left.saturating_sub(answer.body.len());
            }
            // "Not now": once more, after as long as it says or a moment, if there is the time.
            status @ (429 | 503) if !asked_again => {
                asked_again = true;
                let wait = answer.said.retry_after.map_or(limits.retry_wait, Duration::from_secs).min(MAX_RETRY_WAIT);
                if deadline.saturating_duration_since(Instant::now()) <= wait {
                    return Err(PictureError::Status(status));
                }
                // (In slices, so that a stop is not waited for.)
                let until = Instant::now() + wait;
                while !cancel.is_cancelled() && Instant::now() < until {
                    std::thread::sleep(until.saturating_duration_since(Instant::now()).min(SLICE));
                }
                left = left.saturating_sub(answer.body.len());
            }
            status => return Err(PictureError::Status(status)),
        }
    }
}

/// What a one-click unsubscribe's answer may weigh: it is read only for its status.
const UNSUBSCRIBE_BYTES: usize = 64 * 1024;
/// How long a one-click unsubscribe may take.
const UNSUBSCRIBE_PATIENCE: Duration = Duration::from_secs(20);

/// RFC 8058's one-click unsubscribe: `POST` `List-Unsubscribe=One-Click` to `url`, which must be
/// `https:`, once, the owner having clicked for it. It goes the way a picture does (public hosts
/// only, checked against the addresses actually connected to; no cookies, no referrer, no
/// sign-in) with less: no redirect is followed (RFC 8058 has the address answer itself), it is
/// not asked again, and the answer is read for its status alone, [`UNSUBSCRIBE_BYTES`] of it at
/// most, within [`UNSUBSCRIBE_PATIENCE`]. Blocks, so a host calls it on a background thread.
pub fn unsubscribe(url: &str) -> Result<(), String> {
    if !address(url).is_ok_and(|at| at.secure) {
        return Err("its address isn't https".to_string());
    }
    let limits = Limits { max_bytes: UNSUBSCRIBE_BYTES, patience: UNSUBSCRIBE_PATIENCE, ..Limits::default() };
    unsubscribe_with(url, &Reach::web(), &limits)
}

/// [`unsubscribe`], with the reach and the limits said (and so to a test's plain `http` server).
fn unsubscribe_with(url: &str, reach: &Reach<'_>, limits: &Limits) -> Result<(), String> {
    let at = address(url).map_err(|_| "its address isn't one MailCraft sends to".to_string())?;
    let deadline = Instant::now() + limits.patience;
    match ask(&at, reach, limits, limits.max_bytes, deadline, Some("List-Unsubscribe=One-Click"), &Cancel::new()) {
        Ok(answer) if (200..300).contains(&answer.status) => Ok(()),
        Ok(answer) if (300..400).contains(&answer.status) => Err(format!("the list's server sent it on elsewhere ({})", answer.status)),
        Ok(answer) => Err(format!("the list's server answered {}", answer.status)),
        Err(PictureError::NotPublic) => Err("its address is on this computer or a private network".to_string()),
        Err(PictureError::TimedOut) => Err("the list's server took too long".to_string()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
#[path = "unsubscribe_tests.rs"]
mod unsubscribe_tests;

#[cfg(test)]
#[path = "cancel_tests.rs"]
mod cancel_tests;

#[cfg(test)]
#[path = "secure_tests.rs"]
mod secure_tests;

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use proptest::prelude::*;

    use super::*;
    use crate::fake::FakeHttp;

    /// Something a server could send as a picture (whether it is one is not this crate's business).
    fn picture() -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend((0..600u32).map(|i| (i % 251) as u8));
        bytes
    }

    fn answer(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
        let mut out = format!("HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
        out.extend_from_slice(body);
        out
    }

    fn redirect(to: &str) -> Vec<u8> {
        answer("302 Found", &format!("Location: {to}\r\n"), b"moved")
    }

    /// The fake's own address, where the tests allow connections to go.
    fn at(server: &FakeHttp) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], server.port))
    }

    /// The path a request asks for.
    fn path_of(request: &str) -> &str {
        request.split(' ').nth(1).unwrap_or("")
    }

    /// Limits for tests: the same sizes, less waiting.
    fn quick() -> Limits {
        Limits { patience: Duration::from_secs(5), connect: Duration::from_secs(3), ..Limits::default() }
    }

    /// For addresses that are refused by how they are written: no name is ever looked up.
    fn no_names(host: &str, _: u16, _: Duration, _: &Cancel) -> Vec<SocketAddr> {
        panic!("{host} was looked up")
    }

    #[test]
    fn a_picture_is_fetched_and_the_request_says_nothing_of_its_sender() {
        let server = FakeHttp::answering(answer("200 OK", "Content-Type: image/png\r\nSet-Cookie: who=you; Path=/\r\n", &picture()));
        let allowed = [at(&server)];
        let names = |host: &str, _: u16, _: Duration, _: &Cancel| {
            if host.trim_end_matches('.') == "pictures.example" { allowed.to_vec() } else { Vec::new() }
        };
        let reach = Reach { lookup: &names, stand_ins: &allowed, dial: None };

        // By its address, and by a name that leads there; plain `http` to a name is fine for a picture.
        assert_eq!(fetch_with(&server.url("/img/hero.png?w=600&sig=abc#top"), &reach, &quick()), Ok(picture()));
        assert_eq!(fetch_with(" HTTP://pictures.example/logo.png ", &reach, &quick()), Ok(picture()));
        assert_eq!(fetch_with("http://pictures.example./logo.png", &reach, &quick()), Ok(picture()));

        let sent = server.request(0);
        assert!(sent.starts_with("GET /img/hero.png?w=600&sig=abc HTTP/1.1\r\n"), "{sent}");
        assert!(sent.ends_with("\r\n\r\n"), "a GET has no body: {sent}");
        // Exactly these headers, and so no cookie, no credentials, no referrer, nothing of this machine.
        let headers: Vec<(String, String)> =
            sent.lines().skip(1).filter_map(|l| l.split_once(": ")).map(|(name, value)| (name.to_ascii_lowercase(), value.to_string())).collect();
        assert_eq!(
            headers,
            [
                ("host", format!("127.0.0.1:{}", server.port).as_str()),
                ("user-agent", "Mozilla/5.0 (compatible; MailCraft)"),
                ("accept", "image/png, image/jpeg, image/gif, image/*;q=0.5, */*;q=0.1"),
                ("accept-encoding", "identity"),
                ("connection", "close"),
            ]
            .map(|(name, value)| (name.to_string(), value.to_string()))
        );
        // Every request reads the same but for what it asks for, and of whom.
        let rest = |n: usize| server.request(n).lines().skip(2).map(str::to_string).collect::<Vec<_>>();
        assert!(rest(0) == rest(1) && rest(1) == rest(2), "{:?}", rest(1));
        // The cookie the first answer set is not sent with the next request, to the same server.
        for n in 0..3 {
            let lower = server.request(n).to_ascii_lowercase();
            for never in ["cookie", "authorization", "referer", "origin", "from:", "who=you"] {
                assert!(!lower.contains(never), "{never}: {lower}");
            }
        }
        assert!(server.request(1).contains("\r\nHost: pictures.example\r\n"));
        assert_eq!(server.asked(), 3);
    }

    #[test]
    fn a_redirect_is_checked_like_the_address_it_came_from() {
        // A second server on this machine that the tests were not told about: as far as the
        // check goes it is the owner's own machine, and must never hear from us.
        let inside = FakeHttp::answering(answer("200 OK", "", b"the owner's router"));
        let inside_port = inside.port;
        let server = FakeHttp::start(move |_, request| {
            let me = request.lines().find_map(|l| l.strip_prefix("Host: ")).and_then(|h| h.rsplit(':').next()).unwrap_or("").to_string();
            let to = match path_of(request) {
                "/0" => format!("http://127.0.0.1:{inside_port}/admin"),
                // This server's own port, by names for this machine rather than its address.
                "/1" => format!("http://localhost:{me}/x.png"),
                "/2" => format!("http://[::1]:{me}/x.png"),
                "/3" => format!("http://[::ffff:127.0.0.1]:{me}/x.png"),
                "/4" => "http://10.0.0.1/x.png".into(),
                "/5" => "https://192.168.1.1/x.png".into(),
                "/6" => "http://169.254.169.254/latest/meta-data/".into(),
                "/7" => "http://[fd00::1]/x.png".into(),
                "/8" => "http://0.0.0.0/x.png".into(),
                "/9" => "https://intranet.example/x.png".into(),
                "/10" => "http://both.example/x.png".into(),
                "/11" => "ftp://pictures.example/x.png".into(),
                "/12" => "file:///etc/passwd".into(),
                "/13" => "javascript:alert(1)".into(),
                "/14" => "data:image/png;base64,AAAA".into(),
                "/15" => "//owner:secret@pictures.example/x.png".into(),
                "/16" => "http://pictures.example:0/x.png".into(),
                _ => "/missing".into(),
            };
            redirect(&to)
        });
        let allowed = [at(&server)];
        let looked_up = Mutex::new(Vec::new());
        let names = |host: &str, port: u16, _: Duration, _: &Cancel| {
            looked_up.lock().unwrap().push(host.to_string());
            match host {
                "intranet.example" => vec![SocketAddr::from(([10, 1, 2, 3], port))],
                // An address of the internet and one of this machine: refused whole, and neither is tried.
                "both.example" => vec![SocketAddr::from(([93, 184, 216, 34], port)), SocketAddr::from(([127, 0, 0, 1], inside_port))],
                _ => Vec::new(),
            }
        };
        let reach = Reach { lookup: &names, stand_ins: &allowed, dial: None };
        for n in 0..=16 {
            let wanted = if n <= 10 { PictureError::NotPublic } else { PictureError::Address };
            assert_eq!(fetch_with(&server.url(&format!("/{n}")), &reach, &quick()), Err(wanted), "/{n}");
        }
        // Each of them cost one request, to the server that sent the redirect, and nothing else.
        assert_eq!(server.asked(), 17);
        assert_eq!(inside.asked(), 0);
        assert_eq!(*looked_up.lock().unwrap(), ["intranet.example", "both.example"]);
    }

    #[test]
    fn addresses_that_are_not_public_are_refused_before_anything_is_sent() {
        // With the reach every other build has, a server on this machine is out of reach, though
        // it is there and would answer. (Only addresses here: the tests look no real name up.)
        let server = FakeHttp::answering(answer("200 OK", "", &picture()));
        let port = server.port;
        for local in [
            format!("http://127.0.0.1:{port}/a.png"),
            format!("http://localhost:{port}/a.png"),
            format!("http://LOCALHOST.:{port}/a.png"),
            format!("http://mail.localhost:{port}/a.png"),
            format!("http://127.8.9.10:{port}/a.png"),
            format!("http://[::1]:{port}/a.png"),
            format!("http://[::ffff:127.0.0.1]:{port}/a.png"),
            format!("http://[::ffff:7f00:1]:{port}/a.png"),
            format!("http://0.0.0.0:{port}/a.png"),
            format!("https://127.0.0.1:{port}/a.png"),
        ] {
            assert_eq!(fetch(&local), Err(PictureError::NotPublic), "{local}");
        }
        assert_eq!(server.asked(), 0);

        // Nor is a name looked up for an address that is refused by how it is written.
        let reach = Reach { lookup: &no_names, stand_ins: &[], dial: None };
        for (url, wanted) in [
            ("http://10.0.0.1/a.png", PictureError::NotPublic),
            ("http://10.255.255.255:8080/a.png", PictureError::NotPublic),
            ("http://172.16.0.1/a.png", PictureError::NotPublic),
            ("http://172.31.255.254/a.png", PictureError::NotPublic),
            ("http://192.168.0.1/a.png", PictureError::NotPublic),
            ("http://100.64.0.1/a.png", PictureError::NotPublic),
            ("http://169.254.169.254/latest/meta-data/iam/", PictureError::NotPublic),
            ("http://224.0.0.251/a.png", PictureError::NotPublic),
            ("http://255.255.255.255/a.png", PictureError::NotPublic),
            ("http://[fe80::1]/a.png", PictureError::NotPublic),
            ("http://[fc00::1]/a.png", PictureError::NotPublic),
            ("http://[fd12:3456:789a::1]/a.png", PictureError::NotPublic),
            ("http://[::]/a.png", PictureError::NotPublic),
            ("http://[64:ff9b::a00:1]/a.png", PictureError::NotPublic),
            ("http://[2001:db8::1]/a.png", PictureError::NotPublic),
            ("http://[2002:c0a8:101::1]/a.png", PictureError::NotPublic),
            ("https://localhost/a.png", PictureError::NotPublic),
            ("", PictureError::Address),
            ("pictures.example/a.png", PictureError::Address),
            ("//pictures.example/a.png", PictureError::Address),
            ("/a.png", PictureError::Address),
            ("ftp://pictures.example/a.png", PictureError::Address),
            ("file:///C:/Users/owner/secret.png", PictureError::Address),
            ("\\\\fileserver\\share\\a.png", PictureError::Address),
            ("cid:logo@example.org", PictureError::Address),
            ("data:image/png;base64,AAAA", PictureError::Address),
            ("javascript:alert(1)", PictureError::Address),
            ("https://owner:secret@pictures.example/a.png", PictureError::Address),
            ("https://owner@pictures.example/a.png", PictureError::Address),
            ("https://pictures.example:0/a.png", PictureError::Address),
            ("https://pictures.example:99999/a.png", PictureError::Address),
            ("https://pictures example/a.png", PictureError::Address),
            ("https://pictures.example /a.png", PictureError::Address),
            ("https://pictures.example/a\tb.png", PictureError::Address),
            ("https://pictures.example/a\u{0}b.png", PictureError::Address),
            ("https://pictures.example/a\u{7f}b.png", PictureError::Address),
            ("https://pictures.example/a\u{85}b.png", PictureError::Address),
            ("https://pictures.example/a.png\r\nX-Injected: 1", PictureError::Address),
            ("https://pictures.example/a.png?x=1\nHost: evil.example", PictureError::Address),
            ("https://pictüres.example/a.png", PictureError::Address),
            ("https://fe80::1%eth0/a.png", PictureError::Address),
            ("https://[fe80::1%25eth0]/a.png", PictureError::Address),
            ("https://", PictureError::Address),
            ("https:///a.png", PictureError::Address),
        ] {
            assert_eq!(fetch_with(url, &reach, &quick()), Err(wanted), "{url:?}");
        }
        let long = format!("https://pictures.example/{}", "a".repeat(http::MAX_LONG_URL));
        assert_eq!(fetch_with(&long, &reach, &quick()), Err(PictureError::Address));

        // By name: every address a name has must be public; a name with none is no host.
        let names = |host: &str, port: u16, _: Duration, _: &Cancel| match host {
            "router.example" => vec![SocketAddr::from(([192, 168, 1, 1], port))],
            "sly.example" => vec![SocketAddr::from(([93, 184, 216, 34], port)), SocketAddr::from(([10, 0, 0, 7], port))],
            "six.example" => vec![SocketAddr::new("fe80::1".parse().unwrap(), port)],
            _ => Vec::new(),
        };
        let reach = Reach { lookup: &names, stand_ins: &[], dial: None };
        for host in ["router.example", "sly.example", "six.example"] {
            assert_eq!(fetch_with(&format!("https://{host}/a.png"), &reach, &quick()), Err(PictureError::NotPublic), "{host}");
        }
        assert!(matches!(
            fetch_with("https://nowhere.example/a.png", &reach, &quick()),
            Err(PictureError::Net(NetError::Connect { host, .. })) if host == "nowhere.example"
        ));
    }

    #[test]
    fn what_is_public_and_what_is_not() {
        let ip = |text: &str| text.parse::<IpAddr>().unwrap();
        for public in [
            "1.1.1.1",
            "8.8.8.8",
            "93.184.216.34",
            "100.63.255.255",
            "100.128.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "192.0.1.1",
            "192.167.255.255",
            "198.17.255.255",
            "198.20.0.0",
            "223.255.255.255",
            "2001:4860:4860::8888",
            "2606:4700:4700::1111",
            "2a00:1450:4001:81b::200e",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
        ] {
            assert!(is_public(ip(public)), "{public}");
        }
        for private in [
            "0.0.0.0",
            "0.1.2.3",
            "10.0.0.0",
            "10.255.255.255",
            "100.64.0.0",
            "100.127.255.255",
            "127.0.0.1",
            "127.255.255.255",
            "169.254.0.1",
            "169.254.169.254",
            "172.16.0.0",
            "172.31.255.255",
            "192.0.0.1",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.0.0",
            "192.168.255.255",
            "198.18.0.0",
            "198.19.255.255",
            "198.51.100.7",
            "203.0.113.7",
            "224.0.0.1",
            "239.255.255.250",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::7f00:1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:192.168.1.1",
            "64:ff9b::7f00:1",
            "64:ff9b::a00:1",
            "64:ff9b:1::808:808",
            "100::1",
            "2001::1",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
            "2001:2::1",
            "2001:db8::1",
            "2002:808:808::1",
            "3fff::1",
            "fc00::1",
            "fd00::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
            "4000::1",
        ] {
            assert!(!is_public(ip(private)), "{private}");
        }
    }

    #[test]
    fn a_picture_that_is_too_large_is_refused() {
        let small = Limits { max_bytes: 10_000, ..quick() };
        let server = FakeHttp::start(|_, request| {
            let body = |n: usize| "x".repeat(n);
            match path_of(request) {
                "/fits" => answer("200 OK", "", body(10_000).as_bytes()),
                "/by-length" => answer("200 OK", "", body(10_001).as_bytes()),
                "/in-chunks" => {
                    let chunk = format!("1000\r\n{}\r\n", body(0x1000));
                    format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{chunk}{chunk}{chunk}0\r\n\r\n").into_bytes()
                }
                "/to-the-end" => format!("HTTP/1.1 200 OK\r\n\r\n{}", body(10_001)).into_bytes(),
                // Claimed, and never sent: refused on the claim.
                "/claimed" => format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\npng", MAX_BYTES + 1).into_bytes(),
                "/absurd" => b"HTTP/1.1 200 OK\r\nContent-Length: 99999999999999999999999\r\n\r\npng".to_vec(),
                // What the redirects on the way answer counts too.
                "/heavy-1" => answer("302 Found", "Location: /heavy-2\r\n", body(6_000).as_bytes()),
                "/heavy-2" => answer("302 Found", "Location: /heavy-3\r\n", body(3_000).as_bytes()),
                "/heavy-3" => answer("200 OK", "", body(1_001).as_bytes()),
                "/light-1" => answer("302 Found", "Location: /light-2\r\n", body(6_000).as_bytes()),
                "/light-2" => answer("200 OK", "", body(4_000).as_bytes()),
                _ => answer("404 Not Found", "", b""),
            }
        });
        let allowed = [at(&server)];
        let reach = Reach { lookup: &no_names, stand_ins: &allowed, dial: None };
        let get = |path: &str, limits: &Limits| fetch_with(&server.url(path), &reach, limits);

        assert_eq!(get("/fits", &small).map(|bytes| bytes.len()), Ok(10_000));
        for path in ["/by-length", "/in-chunks", "/to-the-end"] {
            assert_eq!(get(path, &small), Err(PictureError::TooLarge), "{path}");
        }
        assert_eq!(get("/light-1", &small).map(|bytes| bytes.len()), Ok(4_000));
        assert_eq!(get("/heavy-1", &small), Err(PictureError::TooLarge));
        // The size every other build goes by, and what the owner is told of a picture past it.
        assert_eq!(Limits::default().max_bytes, MAX_BYTES);
        assert_eq!(get("/claimed", &quick()), Err(PictureError::TooLarge));
        assert_eq!(PictureError::TooLarge.to_string(), "it is larger than 8 MB");
        assert!(matches!(get("/absurd", &quick()), Err(PictureError::Net(NetError::Proto(ProtoError::Protocol(_))))));
    }

    /// `bytes` packed the way `Content-Encoding: gzip` has it.
    fn gzipped(bytes: &[u8]) -> Vec<u8> {
        let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        packer.write_all(bytes).unwrap();
        packer.finish().unwrap()
    }

    /// The same for `deflate`: in zlib's wrapping, or bare.
    fn deflated(bytes: &[u8], wrapped: bool) -> Vec<u8> {
        if wrapped {
            let mut packer = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            packer.write_all(bytes).unwrap();
            packer.finish().unwrap()
        } else {
            let mut packer = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            packer.write_all(bytes).unwrap();
            packer.finish().unwrap()
        }
    }

    #[test]
    fn what_a_packed_answer_unpacks_to_is_bounded() {
        // A few hundred bytes that unpack to twenty million: no more than the limit is taken out.
        let bomb = gzipped(&vec![0u8; 20_000_000]);
        assert!(bomb.len() < 30_000, "{}", bomb.len());
        let (once, twice) = (bomb.clone(), gzipped(&bomb));
        let fits = gzipped(&vec![7u8; 10_000]);
        let server = FakeHttp::start(move |_, request| match path_of(request) {
            "/bomb" => answer("200 OK", "Content-Encoding: gzip\r\n", &once),
            "/bomb-in-a-bomb" => answer("200 OK", "Content-Encoding: gzip, gzip\r\n", &twice),
            "/fits" => answer("200 OK", "Content-Encoding: gzip\r\n", &fits),
            // What the redirect on the way answered counts against what it may unpack to.
            "/after-a-redirect" => answer("302 Found", "Location: /fits\r\n", &[b'x'; 500]),
            _ => answer("404 Not Found", "", b""),
        });
        let allowed = [at(&server)];
        let reach = Reach { lookup: &no_names, stand_ins: &allowed, dial: None };
        let get = |path: &str, max_bytes: usize| fetch_with(&server.url(path), &reach, &Limits { max_bytes, ..quick() });

        let started = Instant::now();
        assert_eq!(get("/bomb", MAX_BYTES), Err(PictureError::TooLarge));
        assert_eq!(get("/bomb-in-a-bomb", MAX_BYTES), Err(PictureError::TooLarge));
        assert_eq!(get("/bomb", 40_000), Err(PictureError::TooLarge));
        assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
        assert_eq!(get("/fits", 10_000).map(|bytes| bytes.len()), Ok(10_000));
        assert_eq!(get("/fits", 9_999), Err(PictureError::TooLarge));
        assert_eq!(get("/after-a-redirect", 10_500).map(|bytes| bytes.len()), Ok(10_000));
        assert_eq!(get("/after-a-redirect", 10_499), Err(PictureError::TooLarge));
        // The same holds of each way of unpacking by itself.
        let zeros = vec![0u8; 100_000];
        assert_eq!(unpack(gzipped(&zeros), "gzip", 99_999), Err(PictureError::TooLarge));
        assert_eq!(unpack(deflated(&zeros, true), "deflate", 99_999), Err(PictureError::TooLarge));
        assert_eq!(unpack(deflated(&zeros, false), "deflate", 99_999), Err(PictureError::TooLarge));
        assert_eq!(unpack(gzipped(&zeros), "gzip", 100_000).map(|bytes| bytes.len()), Ok(100_000));
        assert_eq!(unpack(Vec::new(), "gzip", 10), Ok(Vec::new()));
        assert_eq!(unpack(b"as it is".to_vec(), " identity , ", 10), Ok(b"as it is".to_vec()));
    }

    #[test]
    fn hostile_answers_are_errors_or_bytes_and_never_more() {
        let answers: Vec<Vec<u8>> = vec![
            Vec::new(),
            b"\x00\xff\xfe garbage \x80".to_vec(),
            b"220 smtp.example.org ESMTP\r\n".to_vec(),
            b"HTTP/1.1 200 OK\r\nContent-Length: many\r\n\r\npng".to_vec(),
            b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\ncut short".to_vec(),
            b"HTTP/1.1 302 Found\r\nLocation: \xff\xfe\x00\r\n\r\n".to_vec(),
            b"HTTP/1.1 302 Found\r\nLocation: http://\r\n\r\n".to_vec(),
            format!("HTTP/1.1 302 Found\r\nLocation: /{}\r\n\r\n", "a".repeat(12_000)).into_bytes(),
            format!("HTTP/1.1 200 OK\r\n{}\r\npng", "X-Filler: yes\r\n".repeat(400)).into_bytes(),
            format!("HTTP/1.1 200 OK\r\nX-Filler: {}\r\n\r\npng", "x".repeat(60_000)).into_bytes(),
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\npng\r\n0\r\n\r\n".to_vec(),
            b"HTTP/1.1 999 What\r\n\r\n".to_vec(),
        ];
        let count = answers.len();
        let server = FakeHttp::start(move |n, _| answers[n % count].clone());
        let allowed = [at(&server)];
        let reach = Reach { lookup: &no_names, stand_ins: &allowed, dial: None };
        for n in 0..count {
            let result = fetch_with(&server.url("/a.png"), &reach, &quick());
            assert!(result.is_err(), "answer {n}: {:?}", result.map(|bytes| bytes.len()));
        }
        // What is not a picture and says 200 is handed on as it came: telling is the decoder's work.
        let page = FakeHttp::answering(answer("200 OK", "Content-Type: text/html\r\n", b"<html><script>alert(1)</script></html>"));
        let allowed = [at(&page)];
        let bytes = fetch_with(&page.url("/a.png"), &Reach { lookup: &no_names, stand_ins: &allowed, dial: None }, &quick()).unwrap();
        assert!(bytes.starts_with(b"<html>"));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// Whatever a server sends, the answer is an error or bytes within the limit.
        #[test]
        fn arbitrary_answers_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..400), after_head in any::<bool>()) {
            static SERVER: std::sync::OnceLock<(FakeHttp, Arc<Mutex<Vec<u8>>>, AtomicUsize)> = std::sync::OnceLock::new();
            let (server, next, asked) = SERVER.get_or_init(|| {
                let next: Arc<Mutex<Vec<u8>>> = Default::default();
                let from = next.clone();
                (FakeHttp::start(move |_, _| from.lock().unwrap().clone()), next, AtomicUsize::new(0))
            });
            let mut answer = if after_head { b"HTTP/1.1 302 Found\r\nLocation: ".to_vec() } else { Vec::new() };
            answer.extend_from_slice(&bytes);
            *next.lock().unwrap() = answer;
            let allowed = [at(server)];
            let limits = Limits { max_bytes: 200, patience: Duration::from_secs(5), connect: Duration::from_secs(3), retry_wait: Duration::ZERO, ..Limits::default() };
            // A redirect could name a host: none has an address here.
            let nowhere = |_: &str, _: u16, _: Duration, _: &Cancel| Vec::new();
            let url = server.url(&format!("/{}", asked.fetch_add(1, Ordering::Relaxed)));
            if let Ok(body) = fetch_with(&url, &Reach { lookup: &nowhere, stand_ins: &allowed, dial: None }, &limits) {
                prop_assert!(body.len() <= 200);
            }
        }

        /// Whatever a server sends as a packed body, and however it says it is packed: an error,
        /// or no more bytes than may be taken.
        #[test]
        fn anything_unpacks_to_an_error_or_within_the_limit(
            bytes in proptest::collection::vec(any::<u8>(), 0..300),
            coding in "(gzip|x-gzip|deflate|identity|br|zstd|,| |[a-z]{0,5}){0,5}",
            well_formed in 0u8..4,
            max in 0usize..600,
        ) {
            // Junk as it is, and junk that was really packed, cut short or not.
            let body = match well_formed {
                1 => gzipped(&bytes),
                2 => deflated(&bytes, true),
                3 => gzipped(&bytes).into_iter().take(bytes.len() / 2 + 6).collect(),
                _ => bytes.clone(),
            };
            for coding in [coding.as_str(), "gzip", "deflate", "gzip, deflate"] {
                if let Ok(out) = unpack(body.clone(), coding, max) {
                    prop_assert!(out.len() <= max.max(body.len()), "{} bytes out of {coding:?}", out.len());
                }
            }
            if bytes.len() <= max {
                prop_assert_eq!(unpack(gzipped(&bytes), "gzip", max), Ok(bytes.clone()));
                prop_assert_eq!(unpack(deflated(&bytes, true), "deflate", max), Ok(bytes.clone()));
            }
            // And whatever the headers of an answer are, they are read or not.
            let mut head = b"HTTP/1.1 200 OK\r\nContent-Encoding: ".to_vec();
            head.extend_from_slice(&bytes);
            let _ = said(&head);
            let _ = said(&bytes);
        }
    }
}
