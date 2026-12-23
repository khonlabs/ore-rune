use ore_core::document::LineInk;

use super::*;

fn tag(attributes: &[(&str, &str)]) -> Tag {
    let attributes = attributes.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect();
    Tag { name: "td".to_owned(), attributes, ..Tag::default() }
}

fn cell(name: &str) -> Cell {
    Cell::new(vec![ore_core::document::Block::Paragraph(ore_core::document::Text::plain(name))])
}

fn names(table: &Table) -> Vec<Vec<String>> {
    let name = |cell: &Cell| ore_core::document::plain(&cell.blocks);
    table.rows.iter().map(|row| row.iter().map(name).collect()).collect()
}

#[test]
fn a_cell_spans_as_a_browser_caps_it() {
    let spans = |value: &str| span(&tag(&[("colspan", value), ("rowspan", value)]), "colspan");
    assert_eq!((spans("3"), spans("0"), spans("x"), spans("99999")), (3, 1, 1, MAX_SPAN));
    assert_eq!(span(&tag(&[("rowspan", "0")]), "rowspan"), MAX_SPAN, "every row left");
}

#[test]
fn the_head_is_above_and_the_foot_below_wherever_they_are_written() {
    let mut parts = TableParts::default();
    for (section, name) in [(Section::Foot, "foot"), (Section::Body, "body"), (Section::Head, "head")] {
        parts.open_group(section, RowLook::default());
        parts.open_row(RowLook::default());
        parts.add_cell(cell(name));
        parts.close_group();
    }
    assert_eq!(names(&parts.finish()), [["head"], ["body"], ["foot"]]);
}

#[test]
fn a_row_gives_its_cells_its_fill_its_height_and_where_shared_its_lines() {
    let row = || {
        let fill = Some(Color::rgb(1, 2, 3));
        let border = Sides { bottom: Border::solid(1.0, LineInk::Text), ..Sides::default() };
        RowLook::new(Look { fill, border, height: Some(Length::px(40.0)), ..Look::default() }, None)
    };
    let read = |collapse: bool| {
        let mut parts = TableParts::new(Table { collapse, ..Table::default() });
        parts.open_row(row());
        let padding = Sides::all(Length::px(5.0));
        parts.add_cell(Cell { look: Look { padding, ..Look::default() }, ..cell("a") });
        let own = Some(Color::rgb(9, 9, 9));
        parts.add_cell(Cell { look: Look { fill: own, ..Look::default() }, ..cell("b") });
        parts.finish()
    };
    let apart = read(false);
    let [a, b] = apart.rows[0].as_slice() else { panic!("two cells") };
    assert_eq!((a.look.fill, b.look.fill), (Some(Color::rgb(1, 2, 3)), Some(Color::rgb(9, 9, 9))));
    assert_eq!((a.look.height, b.look.height), (Some(Length::px(30.0)), Some(Length::px(40.0))), "whole boxes");
    assert!(!a.look.border.bottom.shows(), "a row draws no lines of its own where its cells stand apart");
    assert!(read(true).rows[0][0].look.border.bottom.shows());
}
