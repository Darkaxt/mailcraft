// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use std::path::Path;

use super::*;

#[test]
fn the_pinned_list_has_packs_both_ways_through_english() {
    let list = parse_packs(PACKS);
    assert!(list.len() >= 100, "{}", list.len());
    for code in ["ru", "el", "de", "fr", "it", "pt", "ja", "zh-Hans"] {
        assert!(list.iter().any(|p| p.from == code && p.to == "en"), "{code} to English");
    }
    assert!(list.iter().any(|p| p.from == "en" && p.to == "es"));
}

#[test]
fn a_pair_without_english_goes_through_english() {
    let list = parse_packs(PACKS);
    let c = chain(&list, "ru", "es").unwrap();
    assert_eq!(c.iter().map(|p| (p.from.as_str(), p.to.as_str())).collect::<Vec<_>>(), [("ru", "en"), ("en", "es")]);
    assert_eq!(chain(&list, "ru", "en").unwrap().len(), 1);
    assert!(chain(&list, "en", "en").is_none());
    assert!(chain(&list, "xx", "en").is_none());
}

#[test]
fn a_hostile_list_gives_no_packs() {
    let bad = r#"{"pairs":[
        {"from":"ru","to":"en","version":"1.0","files":[{"kind":"model","name":"../x","size":1,"sha256":"00","location":"a/b.bin"}]},
        {"from":"../../","to":"en","version":"1.0","files":[]},
        {"from":"ru","to":"en","version":"1.0","files":[
            {"kind":"model","name":"m.bin","size":1,"sha256":"0000000000000000000000000000000000000000000000000000000000000000","location":"../m.bin"},
            {"kind":"lex","name":"l.bin","size":1,"sha256":"0000000000000000000000000000000000000000000000000000000000000000","location":"a/l.bin"},
            {"kind":"vocab","name":"v.spm","size":1,"sha256":"0000000000000000000000000000000000000000000000000000000000000000","location":"a/v.spm"}]}
    ]}"#;
    assert!(parse_packs(bad).is_empty());
    assert!(parse_packs("not json").is_empty());
}

#[test]
fn the_settings_name_the_vocabularies_in_order() {
    let list = parse_packs(PACKS);
    let split = list.iter().find(|p| p.files.iter().any(|f| f.kind == "srcvocab")).unwrap();
    let text = config(split);
    let src = split.files.iter().find(|f| f.kind == "srcvocab").unwrap();
    let trg = split.files.iter().find(|f| f.kind == "trgvocab").unwrap();
    assert!(text.contains(&format!("vocabs:\n  - {}\n  - {}\n", src.name, trg.name)), "{text}");
    let info: Value = serde_json::from_str(&model_info(split)).unwrap();
    assert_eq!(info["srcTags"][&split.from], split.from.as_str());
    assert_eq!(info["trgTag"], split.to.as_str());
}

#[test]
fn the_folder_is_next_to_the_mailbox() {
    assert_eq!(folder(Some(Path::new("D:/m/mailbox.mailcraft"))).unwrap(), Path::new("D:/m/mailbox.mailcraft.translation"));
}

#[test]
fn an_answer_is_read_past_progress_notes() {
    let mut bytes = frame(&json!({"update": true, "id": 1}));
    bytes.extend(frame(&json!({"id": 1, "success": true, "data": {"target": {"text": "Thank you"}}})));
    assert_eq!(read_answer(&mut bytes.as_slice()).unwrap(), "Thank you");
    let failed = frame(&json!({"id": 1, "success": false, "error": "no model"}));
    assert!(read_answer(&mut failed.as_slice()).unwrap_err().contains("no model"));
    let mut huge = (MAX_ANSWER + 1).to_le_bytes().to_vec();
    huge.extend([0u8; 8]);
    assert!(read_answer(&mut huge.as_slice()).is_err());
}

#[test]
fn hex_is_read_strictly() {
    assert!(hex32(ENGINE_SHA256).is_some());
    assert!(hex32("zz").is_none());
    assert!(hex32(&"g".repeat(64)).is_none());
}
