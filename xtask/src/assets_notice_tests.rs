// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::{dictionary_copyright_notice, documents_missing_dictionary_notice};

const FIXTURE: &str = "\
intro mentions Build Date: too early\r\n\
\r\n\
COPYRIGHT, SOURCES, and CREDITS:\r\n\
\r\n\
Copyright 2000-2026 by Kevin Atkinson\r\n\
\r\n\
  Copyright 2016 by Benjamin Titze\r\n\
\r\n\
  Copyright 1993, Geoff Kuenning, Granada Hills, CA\r\n\
\r\n\
  SUCH DAMAGE.\r\n\
\r\n\
Build Date: yesterday\r\n";

#[test]
fn notice_stops_before_build_date_and_drops_trailing_blanks() {
    let notice = dictionary_copyright_notice(FIXTURE).unwrap();
    assert!(notice.starts_with("COPYRIGHT, SOURCES, and CREDITS:\n"));
    assert!(notice.ends_with("SUCH DAMAGE."));
    assert!(!notice.ends_with('\n'));
    assert!(!notice.contains('\r'));
    assert!(!notice.contains("Build Date"));
    assert!(!notice.contains("intro"));
    assert!(notice.contains("Copyright 2000-2026 by Kevin Atkinson"));
    assert!(notice.contains("Copyright 2016 by Benjamin Titze"));
    assert!(notice.contains("Copyright 1993, Geoff Kuenning, Granada Hills, CA"));
}

#[test]
fn a_changed_notice_is_reported_even_when_every_copyright_line_remains() {
    let notice = dictionary_copyright_notice(FIXTURE).unwrap();
    let broken = notice.replacen("SUCH DAMAGE.", "SUCH DAMAGE", 1);
    let missing = documents_missing_dictionary_notice(&notice, &[("ATTRIBUTION.md", &broken)]);
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert!(missing[0].contains("verbatim"));
}

#[test]
fn the_shipped_notice_is_in_attribution_and_notice() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let readme = std::fs::read_to_string(root.join("assets/dictionaries/en_US/README_en_US.txt")).unwrap();
    let notice = dictionary_copyright_notice(&readme).unwrap();
    assert!(!notice.contains("Build Date:"));
    assert!(notice.contains("Copyright 2000-2026 by Kevin Atkinson"));
    let attribution = std::fs::read_to_string(root.join("ATTRIBUTION.md")).unwrap();
    let notice_file = std::fs::read_to_string(root.join("NOTICE")).unwrap();
    let missing = documents_missing_dictionary_notice(&notice, &[("ATTRIBUTION.md", &attribution), ("NOTICE", &notice_file)]);
    assert!(missing.is_empty(), "{missing:?}");
}
