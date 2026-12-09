// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Nothing that is left out vanishes: a damaged property, row or name is named with its
//! reason. And the file variants the reader is tolerant of, or refuses in words: the reserved
//! bit A of block ids, Windows-1252 passwords, versions 36 and 37.

use super::sample;
use super::writer::{Layout, build};
use crate::{Encryption, Format};

/// Writes the fuzz target's seed files (`fuzz/seeds/pst/`): `cargo test -p mailcraft-pst --
/// --ignored write_fuzz_seeds`.
#[test]
#[ignore = "writes files into the repository"]
fn write_fuzz_seeds() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/seeds/pst");
    std::fs::create_dir_all(&dir).unwrap();
    let small = |format, enc| {
        let mut spec = sample(Layout::tiny(format, enc), None);
        // Small enough for the fuzzer: the 20,000-byte attachment made short.
        if let Some(super::writer::AttachSpec::File { data, .. }) = spec.folders[0].messages[0].attachments.first_mut() {
            data.truncate(300);
        }
        build(&spec)
    };
    std::fs::write(dir.join("unicode-permute.pst"), small(Format::Unicode, Encryption::Permute)).unwrap();
    std::fs::write(dir.join("ansi-cyclic.pst"), small(Format::Ansi, Encryption::Cyclic)).unwrap();
    let mut spec = sample(Layout::new(Format::Unicode, Encryption::None), Some("seed"));
    spec.folders[0].messages[0].attachments.truncate(1);
    if let Some(super::writer::AttachSpec::File { data, .. }) = spec.folders[0].messages[0].attachments.first_mut() {
        data.truncate(300);
    }
    std::fs::write(dir.join("unicode-password.pst"), build(&spec)).unwrap();
}
