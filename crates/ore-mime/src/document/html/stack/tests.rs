use ore_core::document::{Border, Float, Frame, LineInk, Px, Sides, Text};

use super::*;

fn words(text: &str) -> Block {
    Block::Paragraph(Text::plain(text))
}

fn room(pixels: f32) -> Space {
    Space::px(Px::new(pixels))
}

#[test]
fn margins_that_meet_between_blocks_are_one() {
    let mut stack = Stack::default();
    stack.add_room(room(10.0));
    stack.push(words("a"));
    stack.add_room(room(30.0));
    stack.add_room(room(12.0));
    stack.add_room(room(-4.0));
    stack.push(words("b"));
    stack.add_room(room(8.0));
    let both = room(30.0).meet(room(-4.0));
    let Stacked { blocks, lead, trail } = stack.finish((false, false));
    assert_eq!(blocks, [words("a"), Block::Space(both), words("b")]);
    assert_eq!((lead, trail), (room(10.0), room(8.0)), "let out of a box that doesn't close them in");
}

#[test]
fn a_box_that_closes_an_end_keeps_the_room_there() {
    let filled = || {
        let mut stack = Stack::default();
        stack.add_room(room(10.0));
        stack.push(words("a"));
        stack.add_room(room(8.0));
        stack
    };
    let Stacked { blocks, lead, trail } = filled().finish((true, false));
    assert_eq!((blocks, lead, trail), (vec![Block::Space(room(10.0)), words("a")], Space::default(), room(8.0)));
    let Stacked { blocks, lead, trail } = filled().finish((false, true));
    assert_eq!((blocks, lead, trail), (vec![words("a"), Block::Space(room(8.0))], room(10.0), Space::default()));
}

#[test]
fn margins_meet_through_a_box_with_nothing_in_it() {
    let empty = || {
        let mut stack = Stack::default();
        stack.add_room(room(10.0));
        stack.add_room(room(24.0));
        stack
    };
    let Stacked { blocks, lead, trail } = empty().finish((false, false));
    assert_eq!((blocks.len(), lead, trail), (0, room(24.0), Space::default()));
    let Stacked { blocks, lead, .. } = empty().finish((true, true));
    assert_eq!((blocks, lead), (vec![Block::Space(room(24.0))], Space::default()));
}

#[test]
fn a_box_set_to_a_side_stands_between_no_margins() {
    let aside = || {
        let look =
            Look { float: Some(Float::Left), border: Sides::all(Border::solid(1.0, LineInk::Text)), ..Look::default() };
        Block::Frame(Frame { look, ..Frame::default() })
    };
    let mut stack = Stack::default();
    stack.push(words("a"));
    stack.add_room(room(10.0));
    stack.push(aside());
    stack.add_room(room(20.0));
    stack.push(words("b"));
    let Stacked { blocks, .. } = stack.finish((true, true));
    assert_eq!(blocks, [words("a"), Block::Space(room(20.0)), aside(), words("b")]);
}
