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
//! When the mailbox's encryption is turned on or off ([`super::convert`]) the verdicts are written in
//! the other form, and read back, before the mailbox file changes; the index is removed and made
//! again: it is derived from the mail. A file by the index's name that isn't one stays, and verdicts
//! that were there in the other form already are moved aside.

use std::borrow::Cow;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use super::seal::{self, Role, Vault};
use super::{MAX_ENTRIES, beside, convert, create_private, is_temp_of, resolve, vault_of, while_form_stays, write_atomic};

const INDEX: &str = ".content-v1.sqlite";
const SEALED_INDEX: &str = ".sealed.content-v1.sqlite";
/// The `application_id` of an index of ours ("MCX1"), in the header of its file.
pub(crate) const INDEX_APPLICATION: u32 = 0x4d43_5831;
/// What SQLite keeps beside a database while it is open, or after a crash.
const COMPANIONS: [&str; 3] = ["-wal", "-shm", "-journal"];
const SCANS: &str = ".scans.json";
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

/// Whether something is, or may be, at `file`: only "not found" says that there is nothing.
pub(super) fn may_be_there(file: &Path) -> bool {
    !matches!(fs::symlink_metadata(file), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// Those files of one form that are there beside the mailbox at `path`, however it is opened, those
/// that an interrupted write of the verdicts left among them. A folder that can't be looked through
/// stands for what may be in it.
pub(super) fn there(path: &Path, sealed: bool) -> Vec<PathBuf> {
    let ends = ends(sealed);
    let mut out = Vec::new();
    for place in convert::places(path) {
        out.extend(ends.iter().map(|end| beside(&place, end)).filter(|file| may_be_there(file)));
        out.extend(scans_like(&place, sealed, is_temp_of));
    }
    out.sort();
    out.dedup();
    out
}

/// Verdicts in the clear beside the mailbox at `path` that were moved aside ([`clear_the_way`]).
pub(super) fn scans_aside(path: &Path) -> Vec<PathBuf> {
    let aside = |name: &str, scans: &str| name.strip_prefix(scans).is_some_and(|rest| rest.starts_with(convert::ASIDE));
    convert::places(path).iter().flat_map(|place| scans_like(place, false, aside)).collect()
}

/// The files whose name `is` one that goes on from that of one form of the verdicts beside `place`,
/// which the folder may spell in another case than `place` does. The folder itself is among them when
/// it couldn't be looked through to its end.
fn scans_like(place: &Path, sealed: bool, is: impl Fn(&str, &str) -> bool) -> Vec<PathBuf> {
    let Some(ours) = place.file_name().and_then(|n| n.to_str()) else { return Vec::new() };
    let end = if sealed { SEALED_SCANS } else { SCANS };
    let folder = place.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    // (Whether two spellings are one name, the file system says: they lead to the same file.)
    let is_ours = |name: &str| name == ours || name.to_lowercase() == ours.to_lowercase() && is_same(&folder.join(name), place);
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(_) => return vec![folder.to_path_buf()],
    };
    let mut out = Vec::new();
    for (n, entry) in entries.enumerate() {
        let Some(entry) = entry.ok().filter(|_| n < MAX_ENTRIES) else {
            out.push(folder.to_path_buf());
            break;
        };
        let name = entry.file_name();
        let Some((name, at)) = name.to_str().and_then(|name| Some((name, name.rfind(end)?))) else { continue };
        let (of, scans) = (name.get(..at), name.get(..at + end.len()));
        if scans.is_some_and(|scans| is(name, scans)) && of.is_some_and(is_ours) {
            out.push(entry.path());
        }
    }
    out
}

/// Remove those files of one form, each with `gone`, which says whether it is. Whether something of
/// ours is still there. A file by the plain index's name that isn't an index of ours stays, with what
/// is beside it, and is no failure: [`there`] tells of it.
pub(super) fn remove_form(path: &Path, sealed: bool, gone: &mut dyn FnMut(&Path) -> bool) -> bool {
    let mut refused = false;
    for place in convert::places(path) {
        let index = beside(&place, if sealed { SEALED_INDEX } else { INDEX });
        // (Only MailCraft writes under the encrypted one's name, and nobody can read it.)
        let ours = if sealed { Ok(true) } else { is_index(&index) };
        refused |= ours.is_err();
        if ours.unwrap_or(false) {
            // (The index last: while it is there, it says whose the others are.)
            let companions = COMPANIONS.iter().filter(|end| !gone(&beside(&index, end))).count();
            refused |= companions > 0 || !gone(&index);
        }
    }
    remove_scans(path, sealed, gone) || refused
}

/// Whether the file `index` says that it is an index of ours, in the clear. (Nothing there: no.)
fn is_index(index: &Path) -> std::io::Result<bool> {
    const MAGIC: &[u8] = b"SQLite format 3\0";
    match fs::symlink_metadata(index) {
        Ok(meta) if meta.file_type().is_file() => {}
        Ok(_) => return Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    }
    let mut head = [0u8; 72];
    match fs::File::open(index)?.read_exact(&mut head) {
        Ok(()) => Ok(head.starts_with(MAGIC) && head.ends_with(&INDEX_APPLICATION.to_be_bytes())),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
        Err(e) => Err(e),
    }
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

/// The verdicts in the file of `vault`'s form; none when there is no such file, or what it holds are
/// none (damaged, another key's, too many). An error is one of reading it.
fn scans_in(path: &Path, vault: Option<&Vault>) -> std::io::Result<Option<Vec<u8>>> {
    use crate::io::ReadError;
    let file = match crate::io::regular_file(&scans_beside(path, vault)) {
        Ok(file) => file,
        Err(ReadError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(ReadError::Io(e)) => return Err(e),
        Err(_) => return Err(std::io::Error::other("it isn't a file")),
    };
    let mut bytes = Vec::new();
    file.take(MAX_SCANS + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SCANS {
        return Ok(None);
    }
    Ok(match vault {
        Some(vault) => vault.open(Role::Scans, SCANS_PLACE, bytes),
        None => Some(bytes),
    })
}

/// `bytes` as the file of `vault`'s form has them.
fn scans_as<'a>(vault: Option<&Vault>, bytes: &'a [u8]) -> std::io::Result<Cow<'a, [u8]>> {
    Ok(match vault {
        Some(vault) => Cow::Owned(vault.seal(Role::Scans, SCANS_PLACE, bytes)?),
        None => Cow::Borrowed(bytes),
    })
}

/// The verdicts kept for the mailbox at `path`, as they were written; none when there are none, or
/// they can't be read.
pub fn read_scans(path: &Path) -> Option<Vec<u8>> {
    scans_in(path, vault_of(&resolve(path)).ok()?.as_deref()).ok().flatten()
}

/// Keep `bytes` as the verdicts of the mailbox at `path`, encrypted when it is.
pub fn write_scans(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    while_form_stays(|| {
        let vault = vault_of(&resolve(path)).map_err(std::io::Error::other)?;
        write_atomic(&scans_beside(path, vault.as_deref()), &scans_as(vault.as_deref(), bytes)?)
    })
}

/// Whether the two paths lead to one file.
fn is_same(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// Move aside the verdicts of the form `sealed` beside the mailbox at `path`, which has the other form:
/// they aren't of the conversion about to begin, which removes or replaces only what it writes.
pub(super) fn clear_the_way(path: &Path, sealed: bool) -> Result<(), String> {
    for place in convert::places(path) {
        let scans = beside(&place, if sealed { SEALED_SCANS } else { SCANS });
        if fs::symlink_metadata(&scans).is_ok_and(|m| !m.file_type().is_dir()) {
            let to = convert::free_aside(&scans)?;
            fs::rename(&scans, &to).map_err(|e| format!("{}: {e}", scans.display()))?;
        }
    }
    Ok(())
}

/// Write the verdicts beside the mailbox at `path` in the form `to` as well, and read them back: before
/// the mailbox file is in that form, and with every other write of them waiting ([`while_form_stays`]).
/// Each file made is put in `made` first, and none that is there is written over. An error leaves those
/// there were as they are, and the mailbox must stay as it is too.
pub(super) fn stage_scans(path: &Path, from: Option<&Vault>, to: Option<&Vault>, made: &mut Vec<PathBuf>) -> Result<(), String> {
    for place in convert::places(path) {
        let failed = |file: &Path, e: std::io::Error| format!("the results of attachment scans couldn't be written again ({}: {e})", file.display());
        let Some(bytes) = scans_in(&place, from).map_err(|e| failed(&scans_beside(&place, from), e))? else { continue };
        let file = scans_beside(&place, to);
        // (Not through a temporary: nobody reads it before the mailbox has this form.)
        let mut new = match create_private(&file) {
            // (Two of the places may be one, spelled in two ways: it has them already.)
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && made.iter().any(|one| is_same(one, &file)) => continue,
            new => new.map_err(|e| failed(&file, e))?,
        };
        made.push(file.clone());
        let write = |new: &mut fs::File| -> std::io::Result<()> {
            new.write_all(&scans_as(to, &bytes)?)?;
            new.sync_all()
        };
        write(&mut new).map_err(|e| failed(&file, e))?;
        drop(new);
        if scans_in(&place, to).map_err(|e| failed(&file, e))?.as_ref() != Some(&bytes) {
            return Err(failed(&file, std::io::Error::other("it couldn't be read back")));
        }
    }
    Ok(())
}

/// Remove the verdicts of one form, each file with `gone`, which says whether it is: those of the form
/// the mailbox doesn't have. Whether one is still there. (What isn't a file at that name isn't ours.)
fn remove_scans(path: &Path, sealed: bool, gone: &mut dyn FnMut(&Path) -> bool) -> bool {
    let mut left = false;
    for place in convert::places(path) {
        let mut files = scans_like(&place, sealed, is_temp_of);
        files.push(beside(&place, if sealed { SEALED_SCANS } else { SCANS }));
        if !sealed {
            files.push(beside(&place, SCANS_TEMP));
        }
        for file in files {
            if fs::symlink_metadata(&file).is_ok_and(|m| !m.file_type().is_file()) {
                // (A folder that couldn't be looked through may have some.)
                left |= place.starts_with(&file) || file == Path::new(".");
                continue;
            }
            left |= !gone(&file);
        }
    }
    left
}

#[cfg(test)]
#[path = "store_beside_tests.rs"]
mod tests;
