// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! (The fork.) What is kept beside a mailbox file besides its content and documents: the content
//! index ([`crate::content_index`]), which holds the words of every message and attachment, and the
//! verdicts of attachment scans, which name files by their hash.
//!
//! Beside an encrypted mailbox ([`super::seal`]) both are encrypted too, under names of their own, so
//! that the two forms are never taken for each other:
//!
//! ```text
//! mailbox.mailcraft.content-v1.sqlite         the index of a plain mailbox: a SQLite file
//! mailbox.mailcraft.sealed.content-v1.sqlite  of an encrypted one: SQLite3 Multiple Ciphers,
//!                                             ChaCha20-Poly1305 by page, its log and journal too
//! mailbox.mailcraft.scans.json                the verdicts of a plain mailbox
//! mailbox.mailcraft.sealed.scans              of an encrypted one: one sealed piece
//! ```
//!
//! When the mailbox's encryption is turned on or off ([`super::convert`]) the verdicts go over to the
//! other form, and the index is removed and made again: it is derived from the mail.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use super::seal::{self, Role, Vault};
use super::{beside, convert, resolve, vault_of, while_form_stays, write_atomic};

const INDEX: &str = ".content-v1.sqlite";
const SEALED_INDEX: &str = ".sealed.content-v1.sqlite";
/// What SQLite keeps beside a database while it is open, or after a crash.
const COMPANIONS: [&str; 3] = ["-wal", "-shm", "-journal"];
pub(super) const SCANS: &str = ".scans.json";
const SEALED_SCANS: &str = ".sealed.scans";
/// What versions before 0.19.1 wrote the verdicts into first.
const SCANS_TEMP: &str = ".scans.json.tmp";
/// The place a sealed verdicts file belongs in.
const SCANS_PLACE: &[u8] = b"scans";
/// The largest verdicts file read.
const MAX_SCANS: u64 = 32 * 1024 * 1024;

/// The ends of the names of these files in one form.
pub(super) fn ends(sealed: bool) -> Vec<String> {
    let index = if sealed { SEALED_INDEX } else { INDEX };
    let mut out = vec![index.to_string()];
    out.extend(COMPANIONS.iter().map(|end| format!("{index}{end}")));
    out.extend(if sealed { vec![SEALED_SCANS] } else { vec![SCANS, SCANS_TEMP] }.into_iter().map(String::from));
    out
}

/// Those files of one form that are there beside the mailbox at `path`, however it is opened.
pub(super) fn there(path: &Path, sealed: bool) -> Vec<PathBuf> {
    let ends = ends(sealed);
    let mut out: Vec<PathBuf> = convert::places(path).iter().flat_map(|place| ends.iter().map(|end| beside(place, end))).collect();
    out.retain(|p| fs::symlink_metadata(p).is_ok());
    out
}

// ---- the content index ----

/// Where the content index of the mailbox file at `path` is, in the form the mailbox has now.
pub fn content_index_file(path: &Path) -> PathBuf {
    beside(path, if seal::of_file(&resolve(path)).is_some() { SEALED_INDEX } else { INDEX })
}

/// The content index of a mailbox: its file and, of an encrypted mailbox, its key.
#[derive(Clone)]
pub(crate) struct IndexPlace {
    pub path: PathBuf,
    key: Option<Zeroizing<String>>,
}

impl IndexPlace {
    /// The index of the mailbox at `mailbox`. An error when that is encrypted and its key isn't here:
    /// nothing of it is written in the clear then.
    pub fn of(mailbox: &Path) -> Result<IndexPlace, String> {
        let vault = vault_of(&resolve(mailbox))?;
        let key = match &vault {
            Some(vault) => {
                let raw = vault.raw_key(b"search index").map_err(|e| e.to_string())?;
                let mut hex = Zeroizing::new(String::with_capacity(raw.len() * 2));
                raw.iter().for_each(|b| hex.extend([b >> 4, b & 15].iter().filter_map(|d| char::from_digit(u32::from(*d), 16))));
                Some(hex)
            }
            None => None,
        };
        Ok(IndexPlace { path: beside(mailbox, if key.is_some() { SEALED_INDEX } else { INDEX }), key })
    }

    /// An index in the clear at `path` itself.
    #[cfg(test)]
    pub fn plain(path: &Path) -> IndexPlace {
        IndexPlace { path: path.to_path_buf(), key: None }
    }

    pub fn is_sealed(&self) -> bool {
        self.key.is_some()
    }

    /// The same index in a file of another name.
    pub fn at(&self, path: &Path) -> IndexPlace {
        IndexPlace { path: path.to_path_buf(), key: self.key.clone() }
    }

    /// What is said to SQLite before anything else of a database of this index: its cipher and key.
    pub fn unlock(&self) -> Option<Zeroizing<String>> {
        self.key.as_ref().map(|key| Zeroizing::new(format!("PRAGMA cipher='chacha20'; PRAGMA key='raw:hex:{}';", key.as_str())))
    }
}

// ---- the verdicts of attachment scans ----

fn scans_beside(path: &Path, vault: Option<&Vault>) -> PathBuf {
    beside(path, if vault.is_some() { SEALED_SCANS } else { SCANS })
}

/// Where the verdicts of the mailbox file at `path` are, in the form the mailbox has now.
pub fn scans_file(path: &Path) -> PathBuf {
    scans_beside(path, seal::of_file(&resolve(path)).as_deref())
}

fn scans_in(path: &Path, vault: Option<&Vault>) -> Option<Vec<u8>> {
    let file = crate::io::regular_file(&scans_beside(path, vault)).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_SCANS + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_SCANS {
        return None;
    }
    match vault {
        Some(vault) => vault.open(Role::Scans, SCANS_PLACE, bytes),
        None => Some(bytes),
    }
}

fn put_scans(path: &Path, vault: Option<&Vault>, bytes: &[u8]) -> std::io::Result<()> {
    let to = scans_beside(path, vault);
    match vault {
        Some(vault) => write_atomic(&to, &vault.seal(Role::Scans, SCANS_PLACE, bytes)?),
        None => write_atomic(&to, bytes),
    }
}

/// The verdicts kept for the mailbox at `path`, as they were written; none when there are none, or
/// they can't be read.
pub fn read_scans(path: &Path) -> Option<Vec<u8>> {
    scans_in(path, vault_of(&resolve(path)).ok()?.as_deref())
}

/// Keep `bytes` as the verdicts of the mailbox at `path`, encrypted when it is.
pub fn write_scans(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    while_form_stays(|| {
        let vault = vault_of(&resolve(path)).map_err(std::io::Error::other)?;
        put_scans(path, vault.as_deref(), bytes)
    })
}

/// The mailbox at `path` has just gone from one form to the other: so do its verdicts. (Those that
/// don't are lost: a file is scanned again when it is read next.)
pub(super) fn carry_scans(path: &Path, from: Option<&Vault>, to: Option<&Vault>) {
    if let Some(bytes) = scans_in(path, from)
        && let Err(e) = put_scans(path, to, &bytes)
    {
        log::warn!("the attachment scans of the mailbox couldn't be written again ({e})");
    }
}

#[cfg(test)]
#[path = "store_beside_tests.rs"]
mod tests;
