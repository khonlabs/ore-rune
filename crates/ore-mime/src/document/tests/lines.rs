//! How a line is set, besides its words: the boxes round stretches of it, where it may break, and
//! what the block it is in sets it in.

use ore_core::document::{LineHeight, Style, Text, Weight};

use super::*;

/// The first paragraph or heading of `html`.
fn first(html: &str) -> Text {
    let document = from_html(html);
    let text = document.blocks.iter().find_map(Block::text).cloned();
    text.unwrap_or_else(|| panic!("words: {:?}", document.blocks))
}

/// How the words `says` of `text` are set.
fn set(text: &Text, says: &str) -> Style {
    let at = text.content().find(says).unwrap_or_else(|| panic!("{says} in {:?}", text.content()));
    text.styles().iter().find(|styled| styled.range.contains(&at)).map_or(Style::default(), |styled| styled.style)
}

#[test]
fn an_inline_element_that_draws_a_box_draws_it_round_its_words() {
    assert_eq!(
        outline(
            "<p>Hi <span style=\"background:#ff0; padding:2px 4px; border-radius:3px\">tag <b>bold</b></span> there</p>"
        ),
        "p: Hi <{fill #ffff00, radius 3, pad 2 4 2 4}tag **bold>** there"
    );
    // One goes on where a block breaks it, open at the break.
    assert_eq!(
        outline("<span style=\"border:1px solid #ccc\">a<br>b<p>in</p>c</span>"),
        "p: <{border 1 0 1 1 #cccccc}a⏎b>\n¶\np: in\n¶\np: <{border 1 1 1 0 #cccccc}c>"
    );
    assert_eq!(outline("<mark>m</mark>"), "p: <{fill #ffff00}m>");
    assert_eq!(
        outline("<span style=\"background:#eee\"><img src=\"cid:a\"> b</span>"),
        "p: <{fill #eeeeee}{img cid:a} b>"
    );
}

#[test]
fn a_line_kept_whole_breaks_nowhere_in_it() {
    let unbroken = |html: &str| {
        let text = first(html);
        let words = text.unbroken().iter().map(|run| text.content()[run.bytes.clone()].to_owned()).collect::<Vec<_>>();
        (words, text.unbroken().iter().map(|run| run.atoms.len()).sum::<usize>())
    };
    assert_eq!(unbroken("one <nobr>two three</nobr> four"), (vec!["two three".to_owned()], 0));
    assert_eq!(
        unbroken(
            "<p style=\"white-space:nowrap\">keep <img src=\"cid:a\"> <span style=\"white-space:normal\">or not</span>"
        ),
        (vec!["keep ".to_owned() + " "], 1)
    );
    let document = from_html("<table><tr><td nowrap>a b</td></tr></table>");
    let Block::Table(table) = &document.blocks[0] else { panic!("a table") };
    let Block::Paragraph(text) = &table.rows[0][0].blocks[0] else { panic!("words") };
    assert_eq!(text.unbroken().len(), 1);
}

#[test]
fn a_paragraph_knows_how_its_block_is_set_whatever_its_words_are_in() {
    let text = first("<div style=\"font:16px/24px Arial\"><span style=\"font-size:10px\">small</span></div>");
    let base = text.base();
    assert_eq!((base.size, base.line), (Some(Px::new(16.0)), Some(LineHeight::Px(Px::new(24.0)))));
    let small = set(&text, "small");
    assert_eq!((small.size, small.line), (Some(Px::new(10.0)), Some(LineHeight::Px(Px::new(24.0)))));
    assert_eq!(small.family, base.family);
    // Lines set alike are one paragraph's; those set otherwise, or set in, aren't.
    assert_eq!(outline("<div>a</div><div style=\"text-indent:2em\">b</div>"), "p: a\np indent 28: b");
}

#[test]
fn sizes_are_the_readers_own_until_the_page_sets_one() {
    let size = |html: &str| first(html).base().size.map(Px::get);
    assert_eq!(size("<p>a</p>"), None);
    assert_eq!(size("<h2>a</h2>"), None, "its kind says it");
    assert_eq!(size("<div style=\"font-size:12px\"><h2>a</h2></div>"), Some(18.0), "times its page's own");
    assert_eq!(size("<h2 style=\"font-size:1em\">a</h2>"), Some(READING));
    assert_eq!(size("<h2 style=\"font-size:inherit\">a</h2>"), Some(READING));
    // A browser's keywords are shares of the size the reader reads at.
    assert_eq!(size("<p style=\"font-size:medium\">a</p>"), None);
    assert_eq!(size("<p style=\"font-size:x-large\">a</p>"), Some(READING * 1.5));
    assert_eq!(size("<p style=\"font-size:1rem\">a</p>"), Some(16.0));
    let half = first("<p style=\"font-size:20px\">a <span style=\"font-size:.5em\">b</span></p>");
    assert_eq!((set(&half, "a").size, set(&half, "b").size), (Some(Px::new(20.0)), Some(Px::new(10.0))));
}

#[test]
fn words_put_back_to_the_readers_size_are_not_as_small_as_their_block() {
    // As Outlook and Notes write a mail: all of it at size 2, and the words that matter at 3.
    for html in [
        "<font size=2><div>a <font size=3>b</font></div></font>",
        "<div style=\"font-size:10px\">a <span style=\"font-size:medium\">b</span></div>",
        "<p style=\"font-size:10px\">a <span style=\"font-size:initial\">b</span></p>",
    ] {
        let text = first(html);
        assert!(set(&text, "a").size.is_some_and(|size| size < Px::new(READING)), "{html}");
        assert_eq!(set(&text, "b").size, Some(Px::new(READING)), "{html}");
    }
}

#[test]
fn weights_are_numbers_and_bolder_is_than_the_words_around() {
    let weight = |html: &str, says: &str| set(&first(html), says).weight;
    assert_eq!(weight("<p style=\"font-weight:600\">a</p>", "a"), Weight(600));
    assert_eq!(weight("<p style=\"font-weight:300\">a <b>b</b></p>", "b"), Weight(400));
    assert_eq!(weight("<b>a <b>b</b></b>", "b"), Weight(900));
    assert_eq!(weight("<h1>a <span style=\"font-weight:lighter\">b</span></h1>", "b"), Weight(400));
}

#[test]
fn words_are_raised_and_lowered_from_their_line() {
    let raised = |html: &str| set(&first(html), "x").raised.get();
    assert!((raised("H<sub>x</sub>") + READING / 5.0 + 1.0).abs() < 0.02);
    assert!((raised("H<sup>x</sup>") - READING / 3.0 - 1.0).abs() < 0.02);
    assert_eq!(raised("H<span style=\"vertical-align:4px\">x</span>"), 4.0);
    assert_eq!(raised("H<span style=\"position:relative; top:-3px\">x</span>"), 3.0);
}

#[test]
fn text_at_no_size_takes_no_room_but_what_stands_in_it_does() {
    assert_eq!(
        outline("<div style=\"font-size:0\">a <img src=\"cid:a\"> <span style=\"font-size:14px\">b</span></div>"),
        "p: {img cid:a}b"
    );
    // Its line is as tall as it says, though.
    assert_eq!(outline("<div style=\"font-size:0; line-height:20px\">&nbsp;</div>"), "p: \u{a0}");
}

#[test]
fn a_line_through_words_keeps_its_own_colour() {
    let text = first("<s style=\"color:#f00\">was <span style=\"color:#000\">x</span></s>");
    assert_eq!((set(&text, "was").rule, set(&text, "x").rule), (None, Some(Color::rgb(255, 0, 0))));
    let ruled = first("<u style=\"text-decoration-color:#0f0\">x</u>");
    assert_eq!(set(&ruled, "x").rule, Some(Color::rgb(0, 255, 0)));
    // A box in the line is apart from it.
    let boxed = from_html("<u>a <span style=\"display:inline-block; padding:4px\">x</span></u>");
    let within = boxed.blocks[0].text().and_then(|text| text.frames().next()).expect("a box in a line");
    assert!(within.blocks[0].text().is_some_and(|text| !set(text, "x").underline));
}

#[test]
fn an_element_may_start_out_again() {
    // `all` leaves its element as CSS starts one: no block, no heading's size or weight, no colour.
    let text = first("<div style=\"color:#f00; font-weight:700\">a <b style=\"all:initial\">b</b></div>");
    assert_eq!((text.content(), set(&text, "b")), ("a b", Style::default()));
    let unset = first("<div style=\"color:#f00\">a <b style=\"all:unset\">b</b></div>");
    assert_eq!(set(&unset, "b"), set(&unset, "a"), "what passes down still does");
    assert_eq!(outline("a<p style=\"margin:initial\">b</p>"), "p: a\np: b", "no room, a browser's own included");
    // In a link, the reader's own colour is that of the words around it, not of links.
    let link =
        first("<a href=\"https://x.example\">a <b style=\"color:initial\">b</b></a><p style=\"color:#f00\">c</p>");
    assert_eq!((set(&link, "a").color, set(&link, "b").color), (None, Some(Color::BLACK)));
}

#[test]
fn a_sheet_may_write_words_before_and_after_an_elements() {
    assert_eq!(
        outline("<style>.q::before { content: \"\\201C\" } .q::after { content: ' end' }</style><p class=q>words</p>"),
        "p: “words end"
    );
    assert_eq!(outline("<q>words</q>"), "p: “words”");
}
