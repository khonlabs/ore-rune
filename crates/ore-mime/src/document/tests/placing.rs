//! How boxes out of their page's flow are read: set to a side, cleared, placed or moved.

use ore_core::document::{Anchor, Atom, Float, Position, Sides};

use super::*;

#[test]
fn a_box_set_to_a_side_between_blocks_is_a_block_and_one_among_words_stands_in_their_line() {
    assert_eq!(
        outline(
            "<div style=\"float:left;width:50%\">A</div><div style=\"float:right;width:200px\">B</div>\
             <div style=\"clear:both\">C</div>"
        ),
        "box{w 50%, float left}\n  p: A\nbox{w 200, float right}\n  p: B\nbox{clear both}\n  p: C"
    );
    assert_eq!(
        outline("<p>one<span style=\"float:right; width:100px\">side</span> two</p>"),
        "p: one[box{w 100, float right}(p: side)] two"
    );
    // Its margins are its own: they meet none.
    assert_eq!(
        outline("<div style=\"float:left\"><p>a</p></div><p style=\"margin-top:0\">b</p>"),
        "box{float left}\n  ¶\n  p: a\n  ¶\np: b"
    );
}

#[test]
fn a_table_or_a_picture_is_set_to_a_side_by_its_align_attribute() {
    assert_eq!(
        outline("<table align=right width=200 cellspacing=0 cellpadding=0><tr><td>x</td></tr></table>Words"),
        "table of 1{w 200, whole, float right}\n  td(p: x)\np: Words"
    );
    assert_eq!(
        outline("<img src=\"cid:a\" align=left hspace=6 vspace=4>Words"),
        "image: cid:a{margin 4 6 4 6, float left}\np: Words"
    );
}

#[test]
fn a_line_break_may_go_below_what_is_set_to_a_side() {
    assert_eq!(
        outline("<img src=\"cid:a\" align=left>Words<br clear=all>under"),
        "image: cid:a{float left}\np: Words\nbox{clear both}\np: under"
    );
    // With nothing set to a side, there is nothing to go below.
    assert_eq!(outline("Words<br clear=all>under"), "p: Words⏎under");
    assert_eq!(outline("<div style=\"clear:both\">a</div>b"), "p: a⏎b");
}

#[test]
fn a_placed_box_is_placed_by_the_nearest_that_was_moved() {
    assert_eq!(
        outline(
            "<div style=\"position:relative; height:100px\">text\
             <div style=\"position:absolute; top:0; right:10px; z-index:2\">corner</div></div>"
        ),
        "box{h 100, moved}\n  p: text[box{placed top 0 right 10 layer 2}(p: corner)]"
    );
    // What nothing is placed by, and is where it would be anyway, is no box.
    assert_eq!(outline("<div style=\"position:relative\">a</div>"), "p: a");
    assert_eq!(outline("<div style=\"position:sticky; top:0\">a</div>"), "p: a");
    assert_eq!(outline("<div style=\"position:relative; top:4px\">a</div>"), "box{moved top 4}\n  p: a");
    let blocks = from_html("<p>a<b style=\"position:absolute; left:0\">b</b></p>").blocks;
    let [_, Block::Paragraph(text), _] = blocks.as_slice() else { panic!("one paragraph: {blocks:?}") };
    let Atom::Frame(badge) = &text.atoms()[0].atom else { panic!("a box in its line") };
    let inset = Sides { left: Some(Length::ZERO), ..Sides::default() };
    assert_eq!(badge.look.position, Some(Position { from: Anchor::Around, inset, layer: None }));
    assert_eq!(badge.look.float, None::<Float>);
}
