// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The samples the specifications print.

use crate::test_writer::spec_sample;
use crate::{Limits, Value, read_details, tag};

/// [MS-OXOAB] 3.3: the sample Full Details file, its CRC included.
#[test]
fn the_sample_details_file_reads() {
    let details = read_details(&spec_sample(), &Limits::default()).unwrap();
    assert_eq!(details.name(), Some("\\Global Address List"));
    assert_eq!(details.sequence(), Some(6));
    assert_eq!(details.header.text(tag::OAB_CONTAINER_GUID), Some("d4f244a8-a8ec-442a-87a3-5236f82cabdc"));
    assert_eq!(details.header.text(tag::OAB_DN), Some("/"));
    assert_eq!(details.header_schema.len(), 4);
    let tags: Vec<u32> = details.schema.iter().map(|p| p.tag).collect();
    assert_eq!(tags, [0x3003_001E, 0x39FE_001F, 0x3001_001F, 0x0FFE_0003, 0x3900_0003, 0x6805_1003]);
    let keys: Vec<(bool, bool)> = details.schema.iter().map(|p| (p.primary_key, p.anr)).collect();
    assert_eq!(keys, [(true, false), (true, false), (false, true), (false, false), (false, false), (false, false)]);
    assert_eq!(details.records.len(), 2);
    let lisa = &details.records[0];
    assert_eq!(lisa.text(tag::DISPLAY_NAME), Some("Lisa Miller"));
    assert_eq!(lisa.text(tag::SMTP_ADDRESS), Some("LisaM@example.com"));
    assert!(lisa.text(tag::EMAIL_ADDRESS).unwrap().ends_with("/cn=Recipients/cn=Lisa Miller"));
    assert_eq!(lisa.integer(tag::OBJECT_TYPE), Some(6));
    assert_eq!(lisa.integer(tag::DISPLAY_TYPE), Some(0));
    assert_eq!(lisa.get(tag::TRUNCATED_PROPERTIES), None);
    assert_eq!(details.records[1].get(tag::SMTP_ADDRESS), Some(&Value::Text("Administrator@example.com".into())));
}
