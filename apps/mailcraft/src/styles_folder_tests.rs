// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The styles folder: its `*.toml` files in name order, none too large, no more than 64.

use super::{MOST_STYLE_BYTES, MOST_STYLE_FILES, read_styles_in};

#[test]
fn the_styles_folder_is_read_within_its_limits() {
    let dir = std::env::temp_dir().join(format!("mailcraft-styles-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert!(read_styles_in(&dir.join("missing")).is_empty());
    std::fs::write(dir.join("memo.toml"), "name = \"Memo\"").unwrap();
    std::fs::write(dir.join("notes.txt"), "name = \"Not a style\"").unwrap();
    std::fs::write(dir.join("big.toml"), "#".repeat(MOST_STYLE_BYTES as usize + 1)).unwrap();
    assert_eq!(read_styles_in(&dir), [("memo".to_string(), "name = \"Memo\"".to_string())]);
    for i in 0..MOST_STYLE_FILES + 5 {
        std::fs::write(dir.join(format!("s{i:03}.toml")), "name = \"S\"").unwrap();
    }
    let read = read_styles_in(&dir);
    assert_eq!(read.len(), MOST_STYLE_FILES);
    assert_eq!(read[0].0, "memo");
    let _ = std::fs::remove_dir_all(&dir);
}
