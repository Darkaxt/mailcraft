// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! (The fork.) The SQLite library that `rusqlite` runs on: SQLite3 Multiple Ciphers
//! (<https://github.com/utelle/SQLite3MultipleCiphers>, version 2.8.0 with SQLite 3.54.1, taken from
//! the `sqlite3mc-src` crate), which is SQLite with databases that can be encrypted. A database that
//! is given no key is an ordinary SQLite file.
//!
//! `rusqlite` is asked for its bindings alone (its `in_gecko` feature), so nothing else brings a
//! SQLite. There is nothing to call here: whoever uses `rusqlite` says `use mailcraft_sqlite as _;`,
//! which links the library `build.rs` made. `sqlite3mc-src` must hold the SQLite version whose
//! bindings `libsqlite3-sys` ships; [`SQLITE`] is checked against it by a test of the engine.

/// The SQLite version built here.
pub const SQLITE: &str = "3.54.1";
