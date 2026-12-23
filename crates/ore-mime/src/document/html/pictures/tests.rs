//! Pictures in lines and on lines of their own, those that are only room, and what is painted behind
//! boxes.

use ore_core::document::{Block, Length, Margin, Paint, Px, Text, VerticalAlign};

use super::super::document;
use crate::document::tests::outline::outline;

/// Where each picture of `text` stands, and the words it goes by.
fn stands(text: &Text) -> Vec<(usize, &str)> {
    text.atoms().iter().zip(text.pictures()).map(|(standing, image)| (standing.at, image.alt.as_str())).collect()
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
    let [Block::Space(_), Block::Paragraph(text), Block::Space(_)] = blocks.as_slice() else {
        panic!("one line of words: {blocks:?}")
    };
    assert_eq!(text.content(), "Privacy NoticeSupportTerms of Service");
    assert_eq!(stands(text), [(14, "·"), (21, "·")]);
    let links: Vec<&str> = text.links().iter().map(|link| &text.content()[link.range.clone()]).collect();
    assert_eq!(links, ["Privacy Notice", "Support", "Terms of Service"]);
    let dots: Vec<_> = text.pictures().collect();
    assert_eq!(dots[0].vertical, Some(VerticalAlign::Middle), "where it sits in the line");
    let margin = dots[0].look.margin;
    assert_eq!((margin.top, margin.left, margin.right), (Margin::px(4.0), Margin::px(16.0), Margin::px(16.0)));
    assert_eq!(dots[1].vertical, None, "on the baseline");
}

#[test]
fn words_after_a_picture_that_starts_a_line_stand_beside_it() {
    assert_eq!(
        outline(r#"<div><img src="cid:shield" alt="Shield"> Signed in<br>from a new device</div>"#),
        "p: {img cid:shield \"Shield\"} Signed in⏎from a new device"
    );
}

#[test]
fn a_picture_on_a_line_of_its_own_is_a_line_between_the_lines_of_words() {
    assert_eq!(
        outline(r#"<div>Hello<br><img src="cid:chart" alt="Chart"><br>world</div>"#),
        "p: Hello⏎{img cid:chart \"Chart\"}⏎world"
    );
}

#[test]
fn a_box_in_a_line_shares_the_line_of_the_pictures_around_it() {
    let html = concat!(
        r#"<img src="cid:a" alt="A"> <span style="display:inline-block;border:1px solid #ccc">Go</span> "#,
        r#"<img src="cid:b" alt="B">"#,
    );
    assert_eq!(outline(html), "p: {img cid:a \"A\"} [box{border 1 1 1 1 #cccccc}(p: Go)] {img cid:b \"B\"}");
}

#[test]
fn a_picture_of_a_pixel_one_way_is_the_room_it_takes_and_is_never_asked_for() {
    let spacer =
        r#"<table cellpadding="0"><tr><td><img src="https://t.example/s.gif" width="1" height="24"></td></tr></table>"#;
    let read = document(spacer);
    assert!(read.sources().is_empty(), "nothing to load");
    assert_eq!(outline(spacer), "table of 1 apart 2\n  td(p: [box{w 1, h 24}()])");
    let line = r#"<img src="https://t.example/line.gif" width="100%" height="1" style="display:block">"#;
    assert_eq!(outline(line), "box{w 100%, h 1}");
}

#[test]
fn a_picture_stands_where_its_page_sets_it() {
    let block = r#"<div>a<img src="cid:a" style="display:block;margin:8px auto" width="80">b</div>"#;
    assert_eq!(outline(block), "p: a\nspace 8\nimage: cid:a{margin 0 auto 0 auto, w 80}\nspace 8\np: b");
    let aside = r#"<p><img src="cid:a" align="left" hspace="6" width="80">Words beside it.</p>"#;
    assert_eq!(outline(aside), "image: cid:a{margin 0 6 0 6, w 80, float left}\np: Words beside it.");
    let within = r#"<p>Words <img src="cid:a" style="float:right"> beside it.</p>"#;
    assert_eq!(outline(within), "p: Words {img cid:a{float right}}beside it.");
    let middle = r#"<p><img src="cid:a" align="absmiddle"> Words</p>"#;
    assert_eq!(outline(middle), "p: {img cid:a middle} Words");
}

#[test]
fn pictures_and_blends_behind_a_box_are_its_layers_in_order() {
    let blocks = document(
        r##"<div style="background: linear-gradient(to right, #0008 25%, #fff), url(cid:a) center / 50% auto no-repeat,
            #123">Hi</div>"##,
    )
    .blocks;
    let [Block::Frame(frame)] = blocks.as_slice() else { panic!("a box: {blocks:?}") };
    let [over, under] = frame.look.layers.as_slice() else { panic!("two layers: {:?}", frame.look.layers) };
    let Paint::Blend(blend) = &over.paint else { panic!("a blend") };
    assert_eq!(blend.stops[0].at, Some(Length::percent(25.0)));
    assert!(matches!(under.paint, Paint::Picture(_)));
    assert_eq!((under.at, under.repeats), ([Length::percent(50.0); 2], [false; 2]));
}

#[test]
fn words_a_picture_shows_through_are_in_its_first_colour() {
    let html =
        r#"<h1 style="background:linear-gradient(#f80,#08f);-webkit-background-clip:text;color:transparent">Hi</h1>"#;
    let blocks = document(html).blocks;
    let [Block::Space(_), Block::Heading(heading), Block::Space(_)] = blocks.as_slice() else {
        panic!("a heading, no box: {blocks:?}")
    };
    assert_eq!(heading.text.styles()[0].style.color, Some(ore_core::document::Color::rgb(0xff, 0x88, 0)));
    assert_eq!(heading.text.styles()[0].style.raised, Px::ZERO);
}
