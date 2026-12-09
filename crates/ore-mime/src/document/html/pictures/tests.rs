//! Pictures in lines: standing among the words of their line, or a row of their own.

use ore_core::document::{Atom, Block, Margin, Px, Text, VerticalAlign};

use super::super::document;

/// Where each picture of `text` stands, and the words it goes by.
fn stands(text: &Text) -> Vec<(usize, &str)> {
    text.pictures().iter().map(|picture| (picture.at, picture.image.alt.as_str())).collect()
}

#[test]
fn a_dot_between_links_stands_in_their_line() {
    // A footer's links with a dot before each but the first, as a sign-in mail sets them.
    let html = concat!(
        r#"<p><span><a href="https://x.example/privacy">Privacy Notice</a></span>"#,
        r#"<span><img src="cid:dot" alt="·" width="4" style="margin:4px 16px;vertical-align:middle">"#,
        r#"<a href="https://x.example/support">Support</a></span>"#,
        r#"<span><img src="cid:dot" alt="·" width="4"><a href="https://x.example/terms">Terms of Service</a></span></p>"#,
    );
    let blocks = document(html).blocks;
    let [Block::Paragraph(text)] = blocks.as_slice() else { panic!("one line of words: {blocks:?}") };
    assert_eq!(text.content(), "Privacy NoticeSupportTerms of Service");
    assert_eq!(stands(text), [(14, "·"), (21, "·")]);
    let links: Vec<&str> = text.links().iter().map(|link| &text.content()[link.range.clone()]).collect();
    assert_eq!(links, ["Privacy Notice", "Support", "Terms of Service"]);
    let dot = &text.pictures()[0].image;
    assert_eq!(dot.vertical, Some(VerticalAlign::Middle), "where it sits in the line");
    assert_eq!((dot.look.margin_left, dot.look.margin_right), (Margin::Px(Px::new(16.0)), Margin::Px(Px::new(16.0))));
    assert_eq!(text.pictures()[1].image.vertical, None, "on the baseline");
}

#[test]
fn words_after_a_picture_that_starts_a_line_stand_beside_it() {
    let blocks = document(r#"<div><img src="cid:shield" alt="Shield"> Signed in<br>from a new device</div>"#).blocks;
    let [Block::Paragraph(text)] = blocks.as_slice() else { panic!("one paragraph: {blocks:?}") };
    assert_eq!(text.content(), " Signed in\nfrom a new device");
    assert_eq!(stands(text), [(0, "Shield")]);
}

#[test]
fn a_picture_on_a_line_of_its_own_is_a_row_between_the_lines_of_words() {
    let blocks = document(r#"<div>Hello<br><img src="cid:chart" alt="Chart"><br>world</div>"#).blocks;
    let [Block::Paragraph(hello), Block::Inline(row), Block::Paragraph(world)] = blocks.as_slice() else {
        panic!("words, a row, words: {blocks:?}")
    };
    assert_eq!((hello.content(), world.content()), ("Hello", "world"));
    assert!(hello.pictures().is_empty() && world.pictures().is_empty());
    assert!(matches!(row.as_slice(), [Atom::Image(chart)] if chart.alt == "Chart"));
}

#[test]
fn a_box_in_a_line_shares_the_row_of_the_pictures_around_it() {
    let html = concat!(
        r#"<img src="cid:a" alt="A"> <span style="display:inline-block;border:1px solid #ccc">Go</span> "#,
        r#"<img src="cid:b" alt="B">"#,
    );
    let blocks = document(html).blocks;
    let [Block::Inline(row)] = blocks.as_slice() else { panic!("one row: {blocks:?}") };
    let kinds: Vec<&str> = row
        .iter()
        .map(|atom| match atom {
            Atom::Image(image) => image.alt.as_str(),
            Atom::Frame(_) => "box",
        })
        .collect();
    assert_eq!(kinds, ["A", "box", "B"]);
}
