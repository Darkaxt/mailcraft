// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #3249: one cell copied in a spreadsheet is pasted as text in the line, not as a table.

use super::from_html_for_compose;

proptest::proptest! {
    #[test]
    fn any_cells_are_read_without_a_panic(
        html in "(<(/)?(table|tr|td|th|col|tbody|br|p|ul|li|b|meta|style)( name=ProgId content=Excel.Sheet| sdval=1| align=right| colspan=9| rowspan=0| hidden)*>|word |é|<!--|-->){0,40}"
    ) {
        let _ = from_html_for_compose(&html);
    }
}
