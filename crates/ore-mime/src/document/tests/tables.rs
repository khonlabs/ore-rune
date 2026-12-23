//! How tables are read, those of data and those that lay a page out.

use super::*;

#[test]
fn layout_tables_keep_their_grid() {
    // A cell keeps a browser's room inside it, and its paragraphs their margins, which don't
    // pass through a cell.
    assert_eq!(
        outline("<table><tr><td><p>One</p><p>Two</p></td></tr></table>"),
        "table of 1 apart 2\n  td{pad 1 1 1 1}(¶; p: One; ¶; p: Two; ¶)"
    );
    assert_eq!(
        outline(
            "<table cellpadding=0 cellspacing=0 width=600><tr><td width=200><img src=\"cid:a\"></td>\
             <td valign=top><h2 style=\"margin:0\">News</h2></td></tr></table>"
        ),
        "table of 2{w 600, whole}\n  td{w 200}(p: {img cid:a}) | td top(h2: **News**)"
    );
    // A table inside a cell is a table of its own.
    assert_eq!(
        outline(
            "<table cellpadding=0 cellspacing=0><tr><td>a</td><td><table cellpadding=0 cellspacing=0><tr><td>b</td></tr></table></td></tr></table>"
        ),
        "table of 2\n  td(p: a) | td(table of 1;   td(p: b))"
    );
}

#[test]
fn a_heading_cell_sits_as_its_page_aligns_it() {
    assert_eq!(
        outline(
            "<table cellpadding=0 cellspacing=0><tr><th align=left>Crate</th><th style=\"text-align:right\">Change</th></tr></table>"
        ),
        "table of 2\n  th(p: **Crate**) | th{align right}(p: **Change**)"
    );
}

#[test]
fn what_a_cell_holds_keeps_the_alignment_it_sets_against_the_cells() {
    // A promo's words set left in a cell its page aligned right, as LinkedIn sets them, and a
    // cell beside it that the page left as its table is.
    assert_eq!(
        outline(
            "<table cellpadding=0 cellspacing=0><tr><td style=\"text-align:right\">\
             <table cellpadding=0 cellspacing=0 style=\"text-align:left\"><tr><td>Stay updated</td></tr></table>\
             <p style=\"text-align:left;margin:0\">at a glance</p></td><td>Widget</td></tr></table>"
        ),
        "table of 2\n  td{align right}(table of 1{align left};   td(p: Stay updated); box{align left};   p: at a glance) \
         | td(p: Widget)"
    );
}

#[test]
fn tables_of_data_stay_tables() {
    assert_eq!(
        outline("<table><tr><th>Item</th><th>Price</th></tr><tr><td>Tea</td><td><b>50</b></td></tr></table>"),
        "table of 2 apart 2\n  th{align center, pad 1 1 1 1}(p: **Item**) | th{align center, pad 1 1 1 1}(p: **Price**)\n  \
         td{pad 1 1 1 1}(p: Tea) | td{pad 1 1 1 1}(p: **50**)"
    );
    // Without headers, a cell of text in every place.
    assert_eq!(
        outline("<table><tr><td>a</td><td>b</td></tr><tr><td colspan=2>wide</td></tr></table>"),
        "table of 2 apart 2\n  td{pad 1 1 1 1}(p: a) | td{pad 1 1 1 1}(p: b)\n  td*2{pad 1 1 1 1}(p: wide)"
    );
    // Cells and rows end where the next starts; a caption shows above.
    assert_eq!(
        outline("<table><caption>Totals</caption><tr><th>A<th>B<tr><td>1<td>2</table>"),
        "table of 2 apart 2\n  caption(box{align center+boxes};   p: Totals)\n  th{align center, pad 1 1 1 1}(p: **A**) | th{align center, pad 1 1 1 1}(p: **B**)\n  \
         td{pad 1 1 1 1}(p: 1) | td{pad 1 1 1 1}(p: 2)"
    );
}

#[test]
fn a_cell_with_no_row_open_starts_a_row_of_its_own() {
    // After `</tr>` a cell is under the row before, as a browser reads it, not beside its cells.
    assert_eq!(
        outline("<table cellpadding=0 cellspacing=0><tr><td>a</td></tr><td>b</td><tr><td>c</td></tr></table>"),
        "table of 1\n  td(p: a)\n  td(p: b)\n  td(p: c)"
    );
    // Straight in its table too; the row it starts ends where the next starts.
    assert_eq!(
        outline("<table cellpadding=0 cellspacing=0><td>a<td>b<tr><td>c</table>"),
        "table of 2\n  td(p: a) | td(p: b)\n  td(p: c)"
    );
    // In a table inside a cell, the row is the inner table's own.
    assert_eq!(
        outline(
            "<table cellpadding=0 cellspacing=0><tr><td><table cellpadding=0 cellspacing=0><tr><td>a</td></tr><td>b</td></table></td></tr></table>"
        ),
        "table of 1\n  td(table of 1;   td(p: a);   td(p: b))"
    );
}

#[test]
fn thead_tbody_tfoot_colgroup_tr_styles_and_display_table_build_one_table() {
    // Regression test for the GitHub Actions CI email bug: `<thead>` with centered `<th>` followed
    // by `<tbody>` must keep all rows inside the same table (never leaking into the last `<th>`).
    let ci_html = r#"
        <table width="100%">
            <thead>
                <tr><th align="left">Status</th><th align="left">Job</th><th align="right">Annotations</th></tr>
            </thead>
            <tbody>
                <tr><td>ok</td><td>CI / check (windows-latest)</td><td></td></tr>
                <tr><td>fail</td><td>CI / check (macos-latest)</td><td>2</td></tr>
                <tr><td>ok</td><td>CI / check (ubuntu-latest)</td><td></td></tr>
            </tbody>
        </table>
    "#;
    let doc = from_html(ci_html);
    let [Block::Table(table)] = doc.blocks.as_slice() else { panic!("expected single table, got {:?}", doc.blocks) };
    assert_eq!(table.rows.len(), 4, "1 header + 3 body rows:\n{}", outline(ci_html));
    assert_eq!(table.width(), 3);
    assert_eq!(table.rows[0].len(), 3);
    assert_eq!(table.rows[0][2].blocks.len(), 1, "Annotations cell must only hold Annotations");

    // `<tfoot>` placed before `<tbody>` orders after body rows; `<colgroup><col>` sets column
    // widths; `<tr style="background:...">` paints its cells; `border-collapse: collapse` leaves
    // which of the lines meeting between two cells shows to the layout.
    let collapsed = r#"
        <table style="border-collapse: collapse; border: 1px solid #000">
            <colgroup><col span="2" width="120"><col width="80"></colgroup>
            <thead><tr><th>A</th><th>B</th><th>C</th></tr></thead>
            <tfoot><tr><td colspan="3">Total</td></tr></tfoot>
            <tbody>
                <tr style="background:#f6f8fa; border-bottom:1px solid #d0d7de">
                    <td style="border:1px solid #d0d7de">1</td>
                    <td style="border:1px solid #d0d7de">2</td>
                    <td style="border:1px solid #d0d7de">3</td>
                </tr>
            </tbody>
        </table>
    "#;
    let doc = from_html(collapsed);
    let [Block::Table(t)] = doc.blocks.as_slice() else { panic!("one table: {:?}", doc.blocks) };
    assert!(t.collapse);
    assert_eq!(t.columns, vec![Some(Length::px(120.0)), Some(Length::px(120.0)), Some(Length::px(80.0))]);
    assert_eq!(t.rows.len(), 3);
    assert_eq!(t.rows[1][0].look.fill, Some(Color::rgb(0xf6, 0xf8, 0xfa)));
    assert!(t.rows[1][0].look.border.right.shows());
    assert!(t.rows[1][1].look.border.left.shows());
    assert_eq!(ore_core::document::plain(&t.rows[2][0].blocks), "Total", "tfoot placed at bottom");

    // CSS `display: table` / `table-cell`.
    let css_table = from_html(
        r#"<div style="display:table;width:100%"><div style="display:table-row"><div style="display:table-cell">L</div><div style="display:table-cell">R</div></div></div>"#,
    );
    let [Block::Table(ct)] = css_table.blocks.as_slice() else { panic!("css table: {:?}", css_table.blocks) };
    assert_eq!((ct.rows.len(), ct.width()), (1, 2));
}

#[test]
fn a_tables_attributes_set_it_and_its_cells_where_no_style_does() {
    assert_eq!(
        outline(
            "<table border=1 bordercolor=red cellpadding=4 cellspacing=0><tr><td>a</td>\
             <td style=\"padding:0 8px; border:0\">b</td></tr></table>"
        ),
        "table of 2{border 1 1 1 1 #ff0000}\n  td{border 1 1 1 1 #ff0000, pad 4 4 4 4}(p: a) | td{pad 0 8 0 8}(p: b)"
    );
    // The lines round it and between its cells, apart.
    assert_eq!(
        outline("<table frame=hsides rules=cols cellpadding=0><tr><td>a</td><td>b</td></tr></table>"),
        "table of 2{border 1 0 1 0 reader} collapsed\n  \
         td{border 0 1 0 1 reader}(p: a) | td{border 0 1 0 1 reader}(p: b)"
    );
    assert_eq!(
        outline(
            "<table cellpadding=0 cellspacing=0 background=\"https://x.example/a.png\"><tr height=50 bgcolor=#eeeeee \
             valign=top><td>a</td><td height=80 valign=bottom>b</td></tr></table>"
        ),
        "table of 2{picture 0}\n  td{fill #eeeeee, h 50} top(p: a) | td{fill #eeeeee, h 80} bottom(p: b)"
    );
}

#[test]
fn the_lines_of_rows_and_their_groups_are_their_cells_where_lines_are_shared() {
    let table = |collapse: &str| {
        format!(
            "<table cellpadding=0 cellspacing=0 style=\"border-collapse:{collapse}\">\
             <tbody style=\"border-top:2px solid #f00\"><tr><td>a</td></tr>\
             <tr style=\"border-bottom:1px solid #00f\"><td>b</td></tr></tbody></table>"
        )
    };
    assert_eq!(
        outline(&table("collapse")),
        "table of 1 collapsed\n  td{border 2 0 0 0 #ff0000}(p: a)\n  td{border 0 0 1 0 #0000ff}(p: b)"
    );
    assert_eq!(outline(&table("separate")), "table of 1\n  td(p: a)\n  td(p: b)", "no lines of their own");
}

#[test]
fn columns_give_their_widths_and_their_fill() {
    assert_eq!(
        outline(
            "<table cellpadding=0 style=\"table-layout:fixed; border-spacing:4px 6px\" width=\"100%\">\
             <colgroup span=2 width=80></colgroup><col width=\"20%\" style=\"background:#eee\">\
             <tr><td>a<td>b<td>c</table>"
        ),
        "table of 3{w 100%, whole} apart 4 6 fixed columns 80 80 20%\n  \
         td(p: a) | td(p: b) | td{fill #eeeeee}(p: c)"
    );
}

#[test]
fn what_is_shown_as_part_of_a_table_is_in_one_whatever_its_page_left_out() {
    assert_eq!(
        outline("<div style=\"display:table-cell; padding:4px\">a</div><div style=\"display:table-cell\">b</div>after"),
        "table of 2\n  td{pad 4 4 4 4} baseline(p: a) | td baseline(p: b)\np: after"
    );
    assert_eq!(
        outline("<div style=\"display:table\"><span>x</span><div style=\"display:table-row\"><div>y</div></div></div>"),
        "table of 1\n  td baseline(p: x)\n  td baseline(p: y)"
    );
    // With no row in it, a table is what it holds.
    assert_eq!(outline("<table><caption align=left>c</caption></table>x"), "box{align center+boxes}\n  p: c\np: x");
}
