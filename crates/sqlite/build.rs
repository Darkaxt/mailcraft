// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Builds the SQLite3 Multiple Ciphers amalgamation: the options are those `libsqlite3-sys` 0.39.1
//! builds its bundled SQLite with, but for extensions nothing here uses (FTS3, R-tree, loading
//! libraries, `soundex`, file names that are URIs), and of the ciphers only the one MailCraft uses
//! and one it doesn't ask for, without which the amalgamation can't be compiled.

use std::env;

const LIBRARY: &str = "mailcraft_sqlite3mc";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = |what: &str| env::var(format!("CARGO_CFG_TARGET_{what}")).unwrap_or_default();
    let source = sqlite3mc_src::source_dir();
    let mut build = cc::Build::new();
    build.include(source).file(source.join(sqlite3mc_src::SOURCE_FILE)).warnings(false);
    for (name, value) in [
        ("SQLITE_CORE", None),
        ("SQLITE_DEFAULT_FOREIGN_KEYS", Some("1")),
        ("SQLITE_ENABLE_API_ARMOR", None),
        ("SQLITE_ENABLE_COLUMN_METADATA", None),
        ("SQLITE_ENABLE_DBSTAT_VTAB", None),
        ("SQLITE_ENABLE_FTS5", None),
        ("SQLITE_ENABLE_STAT4", None),
        ("SQLITE_THREADSAFE", Some("1")),
        ("HAVE_USLEEP", Some("1")),
        ("HAVE_ISNAN", None),
        // ChaCha20-Poly1305 is the library's own default and the one the index asks for. The
        // amalgamation has what all the ciphers share (`cipher_common.h`) inside the condition of
        // the AES ones, so one of those has to be there; nothing chooses it.
        ("HAVE_CIPHER_CHACHA20", Some("1")),
        ("HAVE_CIPHER_AES_128_CBC", Some("0")),
        ("HAVE_CIPHER_AES_256_CBC", Some("1")),
        ("HAVE_CIPHER_SQLCIPHER", Some("0")),
        ("HAVE_CIPHER_RC4", Some("0")),
        ("HAVE_CIPHER_ASCON128", Some("0")),
        ("HAVE_CIPHER_AEGIS", Some("0")),
        ("HAVE_CIPHER_AES256GCM", Some("0")),
    ] {
        build.define(name, value);
    }
    if target("FAMILY") != "windows" {
        build.define("HAVE_LOCALTIME_R", None);
    }
    if target("OS") == "android" {
        // (SQLite finds no folder for temporary files there.)
        build.define("SQLITE_TEMP_STORE", "3");
    }
    // Linked whole: `libsqlite3-sys`, which calls it, doesn't name this crate, so a linker that reads
    // its input once could pass it by before it knows that it is wanted.
    build.cargo_metadata(false).compile(LIBRARY);
    println!("cargo:rustc-link-search=native={}", env::var("OUT_DIR").unwrap_or_default());
    println!("cargo:rustc-link-lib=static:+whole-archive={LIBRARY}");
}
