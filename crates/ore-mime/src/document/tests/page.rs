//! How the page itself is read: what it is painted on, its room from its edges and how it runs.

use ore_core::document::{Paint, Sides, Space};

use super::*;

fn canvas(html: &str) -> ore_core::document::Canvas {
    from_html(html).canvas
}

#[test]
fn a_page_is_painted_on_its_roots_background_else_its_bodys() {
    assert_eq!(canvas("<body bgcolor=\"#eeeeee\">x").fill, Some(Color::rgb(0xee, 0xee, 0xee)));
    let layers = canvas("<body background=\"https://x.example/a.png\">x").layers;
    assert!(matches!(layers.as_slice(), [layer] if matches!(layer.paint, Paint::Picture(SourceId(0)))));
    // The body is then a box on the root's, as is one with a width of its own.
    let both = "<html style=\"background:#fff\"><body style=\"background:#eee; margin:0 auto; width:600px\">x";
    assert_eq!(canvas(both).fill, Some(Color::WHITE));
    assert_eq!(outline(both), "box{fill #eeeeee, margin 0 auto 0 auto, w 600}\n  p: x");
}

#[test]
fn a_page_keeps_the_room_from_its_edges_that_it_sets() {
    let room = |html: &str| canvas(html).margin.map(|side| side.map(Px::get));
    assert_eq!(room("<body>x"), Sides::default(), "a browser's own");
    assert_eq!(room("<body style=\"margin:0 10px\">x"), Sides::of([Some(0.0), Some(10.0), Some(0.0), Some(10.0)]));
    assert_eq!(room("<body leftmargin=0 marginheight=4>x"), Sides::of([Some(4.0), None, Some(4.0), Some(0.0)]));
    // Its padding is apart from it, but no box.
    let padded = "<body style=\"margin:0; padding:20px\">x";
    assert_eq!((room(padded), canvas(padded).padding), (Sides::all(Some(0.0)), Sides::all(Px::new(20.0))));
    assert_eq!(outline(padded), "p: x");
}

#[test]
fn a_page_keeps_the_room_above_its_first_block_and_below_its_last() {
    let blocks = from_html("<p>x</p>").blocks;
    assert!(
        matches!(
            blocks.as_slice(),
            [Block::Space(Space::PARAGRAPH), Block::Paragraph(_), Block::Space(Space::PARAGRAPH)]
        ),
        "{blocks:?}"
    );
}

#[test]
fn a_page_runs_and_sits_as_it_says_and_a_part_says_it_only_where_it_differs() {
    assert_eq!(
        outline("<body dir=rtl><div dir=rtl>a</div><div dir=ltr>b</div>"),
        "box{righttoleft}\n  p: a\n  box{lefttoright}\n    p: b"
    );
    assert_eq!(outline("<div dir=ltr style=\"text-align:left\">a</div>"), "p: a");
    assert_eq!(outline("<div dir=auto>שלום</div>"), "box{righttoleft}\n  p: שלום");
    assert_eq!(
        outline("<center>a<div align=center>b</div><div align=right>c</div></center>"),
        "box{align center+boxes}\n  p: a⏎b\n  box{align right+boxes}\n    p: c"
    );
}
