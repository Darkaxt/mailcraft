// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Telling the owner when a new version of MailCraft is out: what a version is, and what is
//! kept of a release that was found. Plain data: the window decides when to ask, a host with
//! sockets (`mailcraft-net`) does the asking, and neither installs anything.
//!
//! A version is read strictly: `MAJOR.MINOR.PATCH` in digits, a `v` before it allowed, and a
//! pre-release's suffix after a `-` (`0.5.0-beta.1`). Anything else is not a version at all.
//! (The fork: a fourth number, `0.20.0.1`, is ours on top of upstream's `0.20.0`.)

use std::cmp::Ordering;

/// The version running, as it is shown, compared and named in files (the fork: `0.20.0.1`, where
/// Cargo, which takes three numbers, has `0.20.0+1`). The one place that reads Cargo's own form;
/// `cargo xtask version-uses` refuses another.
pub const VERSION: &str = match std::str::from_utf8(&SHOWN) {
    Ok(shown) => shown,
    Err(_) => CARGO_VERSION,
};
const CARGO_VERSION: &str = env!("CARGO_PKG_VERSION");
const SHOWN: [u8; CARGO_VERSION.len()] = shown(CARGO_VERSION);

/// Cargo's form of a version as ours: the `+` before our number is a `.` (as many bytes).
const fn shown<const N: usize>(cargo: &str) -> [u8; N] {
    let cargo = cargo.as_bytes();
    let mut out = [0; N];
    let mut i = 0;
    while i < N && i < cargo.len() {
        out[i] = if cargo[i] == b'+' { b'.' } else { cargo[i] };
        i += 1;
    }
    out
}

/// Most digits in one number of a version.
const MAX_DIGITS: usize = 6;
/// Longest pre-release suffix taken.
const MAX_SUFFIX: usize = 40;

/// A version of MailCraft, as the build or a release's tag names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    /// (The fork) Our own number on top of upstream's version; 0 when there is none.
    pub fork: u32,
    /// What follows the `-` of a pre-release (`beta.1`); empty for a release.
    pub suffix: String,
}

impl Version {
    /// `v?MAJOR.MINOR.PATCH`, with `-suffix` for a pre-release (letters, digits, dots and dashes).
    /// `None` for anything else: no spaces, no `+build`, no leading zeros, nothing left over.
    /// (The fork: a fourth number, from 1, may follow the third.)
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let (numbers, suffix) = match text.split_once('-') {
            Some((numbers, suffix)) => (numbers, Some(suffix)),
            None => (text, None),
        };
        let mut parts = numbers.split('.');
        let mut number = || -> Option<u32> {
            let digits = parts.next()?;
            let fine = !digits.is_empty()
                && digits.len() <= MAX_DIGITS
                && digits.bytes().all(|b| b.is_ascii_digit())
                && (digits == "0" || !digits.starts_with('0'));
            if fine { digits.parse().ok() } else { None }
        };
        let (major, minor, patch) = (number()?, number()?, number()?);
        let fork = if numbers.split('.').nth(3).is_some() { number().filter(|n| *n != 0)? } else { 0 };
        if parts.next().is_some() {
            return None;
        }
        let suffix = match suffix {
            None => String::new(),
            Some(s) if !s.is_empty() && s.len() <= MAX_SUFFIX && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') => {
                s.to_string()
            }
            Some(_) => return None,
        };
        Some(Version { major, minor, patch, fork, suffix })
    }

    /// Whether this is a pre-release (it has a suffix).
    pub fn is_pre_release(&self) -> bool {
        !self.suffix.is_empty()
    }

    /// Whether this version came after `other`: a higher number, or the release of what `other`
    /// is a pre-release of.
    pub fn is_newer_than(&self, other: &Version) -> bool {
        self.cmp_to(other) == Ordering::Greater
    }

    fn cmp_to(&self, other: &Version) -> Ordering {
        (self.major, self.minor, self.patch, self.fork).cmp(&(other.major, other.minor, other.patch, other.fork)).then_with(|| {
            match (self.suffix.is_empty(), other.suffix.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.suffix.cmp(&other.suffix),
            }
        })
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if self.fork != 0 {
            write!(f, ".{}", self.fork)?;
        }
        if !self.suffix.is_empty() {
            write!(f, "-{}", self.suffix)?;
        }
        Ok(())
    }
}

/// The newest release, as far as the window needs to know of it. Of the release's own text only
/// its notes are kept (the fork shows them in the update window, as plain text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The address of its page on the project's site, made from the tag or checked to be that.
    pub page: String,
    /// Its notes name a published security advisory (`GHSA-…` or `RUSTSEC-…`).
    pub security: bool,
    /// Its notes as GitHub gave them, at most 128 KB without control characters (fork, 0.12.51);
    /// empty when not known.
    pub notes: String,
    /// Its files, as far as they were found to be files of this release: what a copy that
    /// updates itself downloads from. Nothing in them is believed until the release's own
    /// signature says so.
    pub assets: Vec<Asset>,
}

/// One file of a release: its name ([`is_file_name`]), the size the release says it has, and
/// where it is downloaded from (that release's address for that name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub url: String,
}

/// How far a download has got: told by the thread downloading, read by the window that shows it.
#[derive(Debug, Default)]
pub struct Progress {
    received: std::sync::atomic::AtomicU64,
    total: std::sync::atomic::AtomicU64,
}

impl Progress {
    const ORDER: std::sync::atomic::Ordering = std::sync::atomic::Ordering::Relaxed;

    /// Bytes there so far.
    pub fn received(&self) -> u64 {
        self.received.load(Self::ORDER)
    }

    /// Bytes there are in all (0: not known yet).
    pub fn total(&self) -> u64 {
        self.total.load(Self::ORDER)
    }

    /// `received` of `total` there: at the start of a try, or once the file is all there.
    pub fn set(&self, received: u64, total: u64) {
        self.total.store(total, Self::ORDER);
        self.received.store(received, Self::ORDER);
    }

    /// `n` more bytes came.
    pub fn add(&self, n: u64) {
        let _ = self.received.try_update(Self::ORDER, Self::ORDER, |r| Some(r.saturating_add(n)));
    }
}

/// Whether `name` will do as the name of a release's file, and of a file it is kept in: at most
/// 120 letters, digits, `.`, `-`, `_` and `+`, not starting with a dot, and no `..`.
pub fn is_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 120
        && !name.starts_with('.')
        && !name.contains("..")
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_are_read_strictly() {
        assert_eq!(v("0.4.2"), Version { major: 0, minor: 4, patch: 2, fork: 0, suffix: String::new() });
        assert_eq!(v("v10.0.300"), Version { major: 10, minor: 0, patch: 300, fork: 0, suffix: String::new() });
        assert_eq!(v("v0.20.0.65535"), Version { major: 0, minor: 20, patch: 0, fork: 65_535, suffix: String::new() });
        assert_eq!(v("v0.20.0.1").to_string(), "0.20.0.1");
        assert!(!v("0.20.0.1").is_pre_release());
        assert_eq!(v("1.2.3-beta.1").suffix, "beta.1");
        assert!(v("1.2.3-rc-2").is_pre_release() && !v("1.2.3").is_pre_release());
        assert_eq!(v("v1.2.3-rc.1").to_string(), "1.2.3-rc.1");
        for bad in [
            "",
            "v",
            "1",
            "1.2",
            "1.2.3.0",
            "1.2.3.04",
            "1.2.3.",
            "1.2.3.4.5",
            "1.2.3+4",
            "V1.2.3",
            "vv1.2.3",
            " 1.2.3",
            "1.2.3 ",
            "1.2.3+build",
            "1.2.3-",
            "1.2.3-é",
            "1.2.3-a b",
            "01.2.3",
            "1.02.3",
            "-1.2.3",
            "1.-2.3",
            "1..3",
            "1.2.x",
            "1234567.0.0",
            "１.2.3",
            "1.2.3\n",
            "latest",
            "<script>",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Version::parse(&format!("1.2.3-{}", "a".repeat(MAX_SUFFIX + 1))), None);
        assert_eq!(v("999999.999999.999999").major, 999_999);
    }

    /// The fork: what a build with `0.20.0+1` in its Cargo.toml says it is, and this one.
    #[test]
    fn cargos_form_is_shown_as_ours() {
        assert_eq!(&shown::<8>("0.20.0+1"), b"0.20.0.1");
        assert_eq!(&shown::<6>("0.19.3"), b"0.19.3");
        assert_eq!(VERSION, CARGO_VERSION.replace('+', "."));
        assert_eq!(v(VERSION).to_string(), VERSION);
    }

    #[test]
    fn file_names() {
        for good in ["SHA256SUMS.txt", "mailcraft-0.5.0-linux-x86_64.AppImage", "mailcraft-0.5.0-windows-x64.msi", "a+b_c"] {
            assert!(is_file_name(good), "{good}");
        }
        for bad in ["", ".hidden", "a/b", "a\\b", "..", "a..b", "a b", "é", "a:b", "a\0b", &"a".repeat(121)] {
            assert!(!is_file_name(bad), "{bad}");
        }
    }

    #[test]
    fn which_is_newer() {
        for (newer, older) in [
            ("0.4.3", "0.4.2"),
            ("0.5.0", "0.4.9"),
            ("1.0.0", "0.99.99"),
            ("0.4.3", "0.4.3-beta.1"),
            ("0.4.3-rc.1", "0.4.3-beta.1"),
            ("0.10.0", "0.9.0"),
        ] {
            assert!(v(newer).is_newer_than(&v(older)), "{newer} > {older}");
            assert!(!v(older).is_newer_than(&v(newer)), "{older} < {newer}");
        }
        assert!(!v("0.4.2").is_newer_than(&v("v0.4.2")));
        // The fork's own number: after upstream's version, and compared as a number.
        let ours = ["0.19.2", "0.20.0", "0.20.0.1", "0.20.0.9", "0.20.0.10", "0.20.0.100", "0.20.0.1000", "0.21.0.1"];
        for (i, older) in ours.iter().enumerate() {
            for newer in &ours[i + 1..] {
                assert!(v(newer).is_newer_than(&v(older)) && !v(older).is_newer_than(&v(newer)), "{newer} > {older}");
            }
        }
    }
}
