//! How the boxes a page draws are read, and the room between them.

use ore_core::document::{Layer, LayerSize, Paint};

use super::*;

#[test]
fn a_card_keeps_its_frame_and_sits_centred_at_its_width() {
    assert_eq!(
        outline(
            "<div style=\"max-width:458px; margin:0 auto; padding:24px; border:1px solid #dadce0; \
             border-radius:8px; background:#fff\"><p style=\"margin:0\">Clicks</p></div>"
        ),
        "box{fill #ffffff, border 1 1 1 1 #dadce0, radius 8, pad 24 24 24 24, margin 0 auto 0 auto, max 458}\n  p: Clicks"
    );
    // Sizes are as written, of what is in it or, where the page says so, of the whole box.
    assert_eq!(
        outline("<div style=\"width:100px; padding:10px; box-sizing:border-box\">a</div>"),
        "box{pad 10 10 10 10, w 100, whole}\n  p: a"
    );
    assert_eq!(outline("<div style=\"width:100px; padding:10px\">a</div>"), "box{pad 10 10 10 10, w 100}\n  p: a");
    // A circle: a share of a corner that rounds it whole.
    assert_eq!(
        outline("<div style=\"width:40px; height:40px; border-radius:50%; background:#e8f0fe\">G</div>"),
        "box{fill #e8f0fe, radius 50%, w 40, h 40}\n  p: G"
    );
}

#[test]
fn margins_meet_as_the_larger_and_stay_inside_a_box_that_closes_them() {
    // Margins between blocks meet as the larger of the two.
    assert_eq!(outline("<p style=\"margin:0 0 30px\">a</p><p style=\"margin:10px 0 0\">b</p>"), "p: a\nspace 30\np: b");
    // A box without padding or frame lines passes its children's margins out; one with keeps them.
    assert_eq!(outline("<div><p>a</p></div>"), "p: a");
    assert_eq!(outline("<div style=\"padding:8px\"><p>a</p></div>"), "box{pad 8 8 8 8}\n  ¶\n  p: a\n  ¶");
}

#[test]
fn flexible_rows_set_their_boxes_side_by_side() {
    assert_eq!(
        outline(
            "<div style=\"display:flex; justify-content:space-between; align-items:center; gap:8px\">\
             <div style=\"flex:1\">Clicks</div><div style=\"margin-top:auto\">12</div><img src=\"cid:a\"></div>"
        ),
        "row [between, cross center, gap 8]\n  item{grow 1, basis 0}\n    p: Clicks\n  item{margin auto 0 0 0}\n    p: 12\n  item\n    image: cid:a"
    );
    assert_eq!(
        outline("<div style=\"display:flex; flex-wrap:wrap\"><span style=\"align-self:flex-start\">a</span>b</div>"),
        "row [wrap]\n  item{self start}\n    p: a\n  item\n    p: b"
    );
}

#[test]
fn boxes_in_a_line_sit_side_by_side() {
    assert_eq!(
        outline(
            "<div style=\"text-align:center\"><div style=\"display:inline-block; width:150px\">Clicks</div> \
             <div style=\"display:inline-block; width:150px\">Views</div></div>"
        ),
        "box{align center}\n  p: [box{w 150}(p: Clicks)] [box{w 150}(p: Views)]"
    );
}

#[test]
fn a_box_in_a_line_that_draws_nothing_round_words_alone_is_those_words() {
    // Links set as boxes so their underline spans their words, with a dot between them: one line. A
    // link is underlined as it is, so the page's saying so says nothing.
    assert_eq!(
        outline(
            "<p><a href=\"https://a.example\" style=\"display:inline-block\">Manage alerts</a> · \
             <a href=\"https://b.example\" style=\"display:inline-block; text-decoration:underline\">Help</a></p>"
        ),
        "p: [Manage alerts](https://a.example) · [Help](https://b.example)"
    );
    // An inline badge that holds words alone stands among the words on its line.
    assert_eq!(
        outline("<p><span style=\"display:inline-block; padding:4px\">Go</span> now</p>"),
        "p: [box{pad 4 4 4 4}(p: Go)] now"
    );
    assert_eq!(
        outline("<div><span style=\"display:inline-block\"><table><tr><td>Go</td></tr></table></span></div>"),
        "p: [box(table of 1 apart 2;   td{pad 1 1 1 1}(p: Go))]"
    );
}

#[test]
fn a_picture_behind_a_box_is_one_of_the_documents_sources() {
    let document = from_html(
        "<div style=\"background: #000 url('https://x.example/hero.png') center / cover no-repeat; height:200px\">\
         <h1 style=\"color:#fff\">Hello</h1></div>",
    );
    let [Block::Space(_), Block::Frame(frame), ..] = document.blocks.as_slice() else {
        panic!("a box, under its heading's margin: {:?}", document.blocks)
    };
    let [Layer { paint: Paint::Picture(source), size: LayerSize::Cover, .. }] = frame.look.layers.as_slice() else {
        panic!("a picture behind it: {:?}", frame.look)
    };
    assert_eq!(
        document.source(*source),
        Some(&ImageSource::Remote(Href::parse("https://x.example/hero.png").unwrap()))
    );
    assert_eq!(
        outline("<div style=\"background-image:url(cid:a); background-size:contain\">x</div>"),
        "box{picture 0 contain}\n  p: x"
    );
}

#[test]
fn css_custom_properties_logical_sides_and_inline_badges_work_as_designed() {
    let html = r#"
        <style>
            :root { --ink: #24292f; --bg: #ffffff; --pad: 16px; }
            @media (prefers-color-scheme: dark) { :root { --ink: #e6edf3; --bg: #0d1117; } }
            .card { box-sizing: border-box; background: var(--bg); color: var(--ink); margin-inline: auto; padding-inline: var(--pad); max-inline-size: 540px; }
        </style>
        <meta name="color-scheme" content="light dark">
        <div class="card">
            <p>Fix <span style="display:inline-block;padding:2px 6px;background:#ddf4ff;border-radius:12px">#47</span> today</p>
        </div>
    "#;
    let doc = from_html(html);
    let light = doc.in_window(Window::wide(ColorScheme::Light));
    let [Block::Space(_), Block::Frame(card), Block::Space(_)] = light.blocks.as_slice() else {
        panic!("card: {:?}", light.blocks)
    };
    assert_eq!(card.look.fill, Some(Color::WHITE));
    assert_eq!((card.look.margin.left, card.look.margin.right), (Margin::Auto, Margin::Auto));
    assert_eq!(card.look.padding.left, Length::px(16.0));
    assert_eq!(card.look.max_width, Some(Length::px(540.0)));
    let [Block::Paragraph(p)] = card.blocks.as_slice() else {
        panic!("one paragraph with inline badge: {:?}", card.blocks)
    };
    assert_eq!(p.frames().count(), 1);
    assert_eq!(ore_core::document::plain(&card.blocks), "Fix #47 today");

    let dark = doc.in_window(Window::wide(ColorScheme::Dark));
    let [_, Block::Frame(dark_card), _] = dark.blocks.as_slice() else { panic!("dark card") };
    assert_eq!(dark_card.look.fill, Some(Color::rgb(0x0d, 0x11, 0x17)));
}

#[test]
fn a_flexible_box_says_how_it_takes_its_room() {
    assert_eq!(
        outline(
            "<div style=\"display:flex; flex-direction:column; gap:4px 10px; padding:8px\">\
             <div style=\"flex:0 0 40px; order:2; align-self:center\">a</div><p style=\"flex:auto\">b</p>\
             <table cellpadding=0 cellspacing=0 style=\"flex:1\"><tr><td>c</td></tr></table></div>"
        ),
        "row{pad 8 8 8 8} [down, gap 10 4]\n  item{shrink 0, basis 40, self center, order 2}\n    p: a\n  \
         item{margin 14 0 14 0, grow 1}\n    p: b\n  item{grow 1, basis 0}\n    table of 1\n      td(p: c)"
    );
    // A box of a row is set to no side, but may be placed: it is then no part of the row.
    assert_eq!(
        outline(
            "<div style=\"display:flex\">a<b style=\"float:right\">b</b>\
             <i style=\"position:absolute; top:0\">c</i><img src=\"cid:d\" style=\"position:absolute\"></div>"
        ),
        "row\n  item\n    p: a\n  item\n    p: **b**\n  item{placed top 0}\n    p: _c_\n  item{placed}\n    image: cid:d"
    );
    assert_eq!(outline("<div style=\"display:inline-flex\"><b>a</b></div> b"), "p: [box(row;   item;     p: **a**)] b");
}

#[test]
fn a_grid_keeps_its_tracks_and_where_its_boxes_stand_in_them() {
    assert_eq!(
        outline(
            "<div style=\"display:grid; grid-template-columns:100px repeat(2, 1fr); gap:10px; justify-items:center\">\
             <div>a</div><div style=\"grid-column:2 / -1; grid-row:2\">b</div></div>"
        ),
        "grid [100 1fr 1fr, gap 10, across center]\n  item\n    p: a\n  item{column 2+2, row 2+1}\n    p: b"
    );
    assert_eq!(
        outline("<div style=\"display:grid; grid-template-columns:repeat(auto-fit, minmax(100px, 1fr))\">a</div>"),
        "grid [fit×100..1fr]\n  item\n    p: a"
    );
    assert_eq!(
        outline(
            "<div style=\"display:grid; grid-template:'h h' auto 's m' 1fr / 100px 1fr\">\
             <div style=\"grid-area:h\">a</div><div style=\"grid-area:m\">b</div></div>"
        ),
        "grid [100 1fr, rows auto 1fr]\n  item{column 1+2, row 1+1}\n    p: a\n  item{column 2+1, row 2+1}\n    p: b"
    );
}

#[test]
fn a_link_drawn_as_a_button_is_a_box_that_goes_where_it_does() {
    assert_eq!(
        outline(
            "<a href=\"https://x.example\" style=\"display:inline-block; padding:10px 20px; background:#0066cc; \
             text-decoration:none\">Go</a>"
        ),
        "p: [box{fill #0066cc, pad 10 20 10 20}(p: [Go](https://x.example)) -> https://x.example]"
    );
    assert_eq!(
        outline("<a href=\"https://x.example\" style=\"display:block; padding:10px\"><img src=\"cid:a\"> Go</a>"),
        "box{pad 10 10 10 10} -> https://x.example\n  p: {img cid:a -> https://x.example}[ Go](https://x.example)"
    );
}

#[test]
fn a_rule_its_page_styles_is_a_box_and_a_browsers_own_is_a_rule() {
    assert_eq!(outline("a<hr>b"), "p: a\n¶7\nrule\n¶7\np: b");
    assert_eq!(outline("a<hr style=\"margin:20px 0\">b"), "p: a\nspace 20\nrule\nspace 20\np: b");
    assert_eq!(
        outline("a<hr style=\"border:0; border-top:1px solid #ccc\">b"),
        "p: a\n¶7\nbox{border 1 0 0 0 #cccccc, margin 0 auto 0 auto}\n¶7\np: b"
    );
    assert_eq!(
        outline("a<hr width=\"50%\" size=3 color=\"#ff0000\">b"),
        "p: a\n¶7\nbox{fill #ff0000, border 1 1 1 1 #ff0000, margin 0 auto 0 auto, w 50%, h 1}\n¶7\np: b"
    );
}

#[test]
fn sizes_are_sums_kept_between_bounds() {
    let sized = |style: &str| outline(&format!("<div style=\"{style}\">x</div>"));
    assert_eq!(sized("width:min(100%, 600px)"), "box{w 100%, max 600}\n  p: x");
    assert_eq!(sized("width:calc(100% - 2 * 20px); min-width:10em"), "box{w 100%-40, min 140}\n  p: x");
    assert_eq!(sized("width:fit-content; min-height:1in"), "box{w fit, min h 96}\n  p: x");
    assert_eq!(sized("width:auto; height:auto; max-width:none"), "p: x");
}

#[test]
fn margins_meet_whether_they_add_or_take_away() {
    assert_eq!(
        outline("<p style=\"margin-bottom:-10px\">a</p><p style=\"margin-top:30px\">b</p>"),
        "p: a\nspace 30 pull 10\np: b"
    );
    // Through a box with nothing in it, and out of one that closes nothing in.
    assert_eq!(
        outline(
            "<div style=\"margin:10px 0\"><div style=\"margin:20px 0\">a</div></div>\
             <div style=\"margin:25px 0 5px\"></div>b"
        ),
        "p: a\nspace 25\np: b"
    );
    assert_eq!(
        outline("a<div style=\"overflow:hidden\"><p>b</p></div>c"),
        "p: a\nbox{overflow hidden}\n  ¶\n  p: b\n  ¶\np: c"
    );
}
