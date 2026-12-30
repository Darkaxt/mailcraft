// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::copied_cells;

proptest::proptest! {
    #[test]
    fn any_text_is_read_without_a_panic(html in "(<(/)?(meta|td|tr|table|style)( name=ProgId| content=Excel.Sheet| data-sheets-é| sdval)*>?|<!--|-->|é|\\PC){0,40}") {
        let _ = copied_cells(&html);
    }
}
