// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The index's file before it is a database to search or write: whose it is, and its key.

use std::path::Path;

// (Links the SQLite `rusqlite` runs on.)
use mailcraft_sqlite as _;
use rusqlite::{Connection, OpenFlags};

use crate::store::{INDEX_APPLICATION, IndexPlace};

/// Never inferred from a filename.
pub(super) const APPLICATION_ID: i64 = INDEX_APPLICATION as i64;

type Result<T> = std::result::Result<T, String>;

fn error(why: impl std::fmt::Display) -> String {
    why.to_string()
}

/// A network share or mapped network drive: its canonical path is UNC.
pub(super) fn remote(path: &Path) -> bool {
    let probe = path.parent().unwrap_or(path);
    let Ok(canonical) = std::fs::canonicalize(probe) else { return false };
    let text = canonical.to_string_lossy();
    text.starts_with(r"\\?\UNC\") || (text.starts_with(r"\\") && !text.starts_with(r"\\?\"))
}

pub(super) fn regular(path: &Path) -> Result<()> {
    let metadata = std::fs::symlink_metadata(path).map_err(error)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err("the search sidecar is not a regular file".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("the search sidecar must not be a reparse point".into());
        }
    }
    Ok(())
}

/// The database file of `place`, opened with its key when it has one, which SQLite must be told
/// before anything is read or written.
pub(super) fn connect(place: &IndexPlace, flags: OpenFlags) -> Result<Connection> {
    let connection = Connection::open_with_flags(&place.path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(error)?;
    if let Some(unlock) = place.unlock() {
        // (The statement holds the key: an error says nothing of it.)
        connection.execute_batch(&unlock).map_err(|_| "the encrypted search index couldn't be given its key")?;
    }
    Ok(connection)
}

/// The file's mapping isn't used of an encrypted sidecar: it would show the pages as they are on
/// the disk.
pub(super) fn mapped(place: &IndexPlace) -> u64 {
    if place.is_sealed() { 0 } else { 268_435_456 }
}

/// The schema version of an owned sidecar; refuses any other file. `None` for an encrypted one that
/// its key doesn't open.
pub(super) fn owned_version(place: &IndexPlace) -> Result<Option<i64>> {
    regular(&place.path)?;
    let connection = connect(place, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let application: i64 = match connection.pragma_query_value(None, "application_id", |row| row.get(0)) {
        Err(why) if place.is_sealed() && why.sqlite_error_code() == Some(rusqlite::ErrorCode::NotADatabase) => return Ok(None),
        application => application.map_err(error)?,
    };
    if application != APPLICATION_ID {
        return Err("the existing search-path file is not an owned MailCraft index; it was preserved".into());
    }
    let version = connection.pragma_query_value(None, "user_version", |row| row.get(0)).map_err(error)?;
    connection.close().map_err(|(_, why)| error(why))?;
    Ok(Some(version))
}

/// Delete an owned older-schema sidecar and its journal files.
pub(super) fn retire(path: &Path) -> Result<()> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let companion = std::path::PathBuf::from(format!("{}{suffix}", path.display()));
        match std::fs::remove_file(&companion) {
            Err(why) if why.kind() != std::io::ErrorKind::NotFound => return Err(error(why)),
            _ => {}
        }
    }
    std::fs::remove_file(path).map_err(error)
}
