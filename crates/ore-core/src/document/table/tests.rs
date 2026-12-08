use super::*;

fn cell(span: u16, rows: u16) -> Cell {
    Cell { span, rows, ..Cell::new(Vec::new()) }
}

fn wide(width: Length) -> Cell {
    Cell { look: Look { width: Some(width), ..Look::default() }, ..Cell::new(Vec::new()) }
}

/// Each cell's place as `(column, columns, row, rows)`.
fn places(table: &Table) -> Vec<(usize, usize, usize, usize)> {
    table.placed().iter().map(|placed| (placed.column, placed.columns, placed.row, placed.rows)).collect()
}

#[test]
fn cells_take_the_columns_no_cell_above_still_covers() {
    // ┌───┬───┬───┐
    // │ a │ b     │
    // │   ├───┬───┤
    // │   │ c │ d │
    // ├───┼───┴───┤
    // │ e │ f     │
    // └───┴───────┘
    let table = Table {
        rows: vec![vec![cell(1, 2), cell(2, 1)], vec![cell(1, 1), cell(1, 1)], vec![cell(1, 1), cell(2, 1)]],
        ..Table::default()
    };
    assert_eq!(places(&table), [(0, 1, 0, 2), (1, 2, 0, 1), (1, 1, 1, 1), (2, 1, 1, 1), (0, 1, 2, 1), (1, 2, 2, 1)]);
    assert_eq!(table.columns(), 3);
    assert_eq!(Table::default().columns(), 0);
}

#[test]
fn spans_reach_no_further_than_the_table_and_a_browser_lets_them() {
    let table = Table { rows: vec![vec![cell(0, 9)], vec![cell(u16::MAX, 1)]], ..Table::default() };
    assert_eq!(places(&table), [(0, 1, 0, 2), (1, usize::from(MAX_SPAN), 1, 1)]);
}

#[test]
fn a_column_is_as_wide_as_its_widest_cell_asks() {
    let table = Table {
        rows: vec![
            vec![wide(Length::px(120.0)), wide(Length::percent(30.0)), cell(1, 1)],
            vec![wide(Length::px(200.0)), wide(Length::percent(50.0)), cell(1, 1)],
            vec![cell(2, 1), wide(Length::px(80.0))],
        ],
        ..Table::default()
    };
    assert_eq!(table.column_widths(), [Some(Length::px(200.0)), Some(Length::percent(50.0)), Some(Length::px(80.0))]);
}
