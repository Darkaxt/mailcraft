// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1966: a table's cells take their places in its grid by one rule, for the reading pane and the
//! phone alike: spans never overlap, and every one is bounded. The tables are made up.

use crate::{BlockKind, Cell, MAX_ROW_SPAN, MAX_TABLE_COLUMNS, Row, Table, grid, parse};

fn first_table(html: &str) -> Table {
    parse(html)
        .into_iter()
        .find_map(|b| match b.kind {
            BlockKind::Table(t) => Some(t),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no table in {html}"))
}

fn cell(colspan: u16, rowspan: u16) -> Cell {
    Cell { colspan, rowspan, ..Cell::default() }
}

fn table(columns: u16, rows: Vec<Vec<Cell>>) -> Table {
    Table { columns, rows: rows.into_iter().map(|cells| Row { cells }).collect(), ..Table::default() }
}

/// No two places share a slot of the grid, and every place lies inside it.
fn no_overlap(g: &crate::Grid) {
    let mut taken = vec![false; g.columns * g.rows];
    for p in &g.places {
        assert!(p.rows >= 1 && p.cols >= 1, "{p:?}");
        assert!(p.col + p.cols <= g.columns && p.row + p.rows <= g.rows, "{p:?} outside {}x{}", g.columns, g.rows);
        for r in p.row..p.row + p.rows {
            for c in p.col..p.col + p.cols {
                let slot = &mut taken[r * g.columns + c];
                assert!(!*slot, "{p:?} overlaps at {r},{c}");
                *slot = true;
            }
        }
    }
}

#[test]
fn hostile_spans_are_held_to_the_grid() {
    let t = table(u16::MAX, vec![vec![cell(u16::MAX, u16::MAX), cell(0, 0)], vec![cell(9, 9)], vec![cell(1, 1); 200]]);
    let g = grid(&t);
    assert_eq!(g.columns, MAX_TABLE_COLUMNS);
    no_overlap(&g);
    // A table the parser reads keeps its spans within its caps too.
    let html = "<table border=1><tr><td colspan=99999 rowspan=99999>x</td><td rowspan=0>y</td></tr><tr><td>z</td></tr></table>";
    let t = first_table(html);
    assert!(t.rows.iter().flat_map(|r| &r.cells).all(|c| c.rowspan <= MAX_ROW_SPAN));
    no_overlap(&grid(&t));
    assert_eq!(grid(&Table::default()), crate::Grid { places: Vec::new(), columns: 1, rows: 0 });
}
