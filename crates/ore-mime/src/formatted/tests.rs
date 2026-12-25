use ore_core::formatting::Marked;

use super::*;

fn marked(range: Range<usize>, mark: Mark) -> Marked {
    Marked { range, mark }
}

#[test]
fn lines_go_as_gmail_writes_them_a_div_apiece() {
    let formatting = Formatting { marks: vec![marked(0..2, Mark::Bold)], lines: Vec::new() };
    assert_eq!(
        html("Hi Nok,\n\nSee you.\n\n", &formatting),
        "<div><b>Hi</b> Nok,</div><div><br></div><div>See you.</div>"
    );
}

#[test]
fn marks_nest_a_link_outermost_and_close_where_they_end() {
    let text = "Read the plan today";
    let formatting = Formatting {
        marks: vec![
            marked(5..13, Mark::Link("https://ore.example/plan?a=1&b=2".to_owned())),
            marked(9..19, Mark::Color("#d93025".to_owned())),
            marked(9..13, Mark::Italic),
            marked(0..4, Mark::Underline),
            marked(14..19, Mark::Strike),
        ],
        lines: Vec::new(),
    };
    assert_eq!(
        html(text, &formatting),
        "<div><u>Read</u> <a href=\"https://ore.example/plan?a=1&amp;b=2\">the </a>\
         <a href=\"https://ore.example/plan?a=1&amp;b=2\"><font color=\"#d93025\"><i>plan</i></font></a>\
         <font color=\"#d93025\"> </font><font color=\"#d93025\"><s>today</s></font></div>"
    );
}

#[test]
fn lists_nest_and_quotes_are_set_apart() {
    let text = "Agenda\nDesign\nColours\nType\nShip\nAs Ploy said\nship it\nThanks";
    let lines = vec![
        Line::Paragraph,
        Line::Numbered(0),
        Line::Bullet(1),
        Line::Bullet(1),
        Line::Numbered(0),
        Line::Quote,
        Line::Quote,
    ];
    let formatting = Formatting { marks: Vec::new(), lines };
    assert_eq!(
        html(text, &formatting),
        format!(
            "<div>Agenda</div><ol><li>Design</li><ul><li>Colours</li><li>Type</li></ul><li>Ship</li></ol>\
             <blockquote style=\"{QUOTE_STYLE}\"><div>As Ploy said</div><div>ship it</div></blockquote>\
             <div>Thanks</div>"
        )
    );
}

#[test]
fn a_list_of_another_kind_at_the_same_level_starts_its_own() {
    let formatting = Formatting { marks: Vec::new(), lines: vec![Line::Bullet(0), Line::Numbered(0)] };
    assert_eq!(html("Tea\nCoffee", &formatting), "<ul><li>Tea</li></ul><ol><li>Coffee</li></ol>");
}

#[test]
fn web_addresses_typed_outside_a_link_are_links_and_text_is_escaped() {
    let formatting = Formatting { marks: vec![marked(0..1, Mark::Bold)], lines: Vec::new() };
    assert_eq!(
        html("a <b> https://ore.example", &formatting),
        "<div><b>a</b> &lt;b&gt; <a href=\"https://ore.example\">https://ore.example</a></div>"
    );
}

#[test]
fn a_picture_goes_as_an_image_of_its_content_id_in_place_of_its_name() {
    let text = "See [image: cat & dog.png] here";
    let formatting = Formatting {
        marks: vec![marked(4..26, Mark::Picture { id: "ore_1_d1".to_owned(), width: None }), marked(0..12, Mark::Bold)],
        lines: Vec::new(),
    };
    assert_eq!(
        html(text, &formatting),
        "<div><b>See </b><img src=\"cid:ore_1_d1\" alt=\"cat &amp; dog.png\" style=\"max-width:100%\"> here</div>"
    );
}

#[test]
fn a_picture_goes_as_wide_as_the_person_made_it() {
    let mark = Mark::Picture { id: "ore_1_d1".to_owned(), width: Some(320) };
    let formatting = Formatting { marks: vec![marked(0..16, mark)], lines: Vec::new() };
    assert_eq!(
        html("[image: cat.png]", &formatting),
        "<div><img src=\"cid:ore_1_d1\" alt=\"cat.png\" width=\"320\" style=\"max-width:100%\"></div>"
    );
}

#[test]
fn a_picture_under_a_link_opens_it() {
    let text = "[image: logo.png] Ore";
    let link = Mark::Link("https://ore.example/?a=1&b=2".to_owned());
    let formatting = Formatting {
        marks: vec![marked(0..17, Mark::Picture { id: "ore_1_d1".to_owned(), width: None }), marked(0..21, link)],
        lines: Vec::new(),
    };
    assert_eq!(
        html(text, &formatting),
        "<div><a href=\"https://ore.example/?a=1&amp;b=2\">\
         <img src=\"cid:ore_1_d1\" alt=\"logo.png\" style=\"max-width:100%\"></a>\
         <a href=\"https://ore.example/?a=1&amp;b=2\"> Ore</a></div>"
    );
}

#[test]
fn spaces_stay_as_typed_across_what_is_formatted_and_a_line_of_them_alone_stays_a_line() {
    let formatting = Formatting { marks: vec![marked(4..6, Mark::Bold)], lines: Vec::new() };
    assert_eq!(
        html("  a  b\n  \nc", &formatting),
        "<div>&nbsp; a&nbsp;<b> b</b></div><div>&nbsp;&nbsp;</div><div>c</div>"
    );
}

#[test]
fn an_address_formatted_in_part_links_whole_to_where_it_reads() {
    let text = "See https://ore.example/plan now";
    let formatting = Formatting { marks: vec![marked(24..28, Mark::Bold)], lines: Vec::new() };
    assert_eq!(
        html(text, &formatting),
        "<div>See <a href=\"https://ore.example/plan\">https://ore.example/</a>\
         <a href=\"https://ore.example/plan\"><b>plan</b></a> now</div>"
    );
}

#[test]
fn a_line_break_in_an_item_stays_in_it() {
    let lines = vec![Line::Bullet(0), Line::Continued, Line::Continued, Line::Bullet(0), Line::Continued];
    let formatting = Formatting { marks: vec![marked(7..13, Mark::Bold)], lines };
    assert_eq!(
        html("Design\nof the page\n\nType\n", &formatting),
        "<ul><li>Design<br><b>of the</b> page<br><br></li><li>Type<br><br></li></ul>"
    );
    let blank_first = Formatting { marks: Vec::new(), lines: vec![Line::Bullet(0), Line::Continued] };
    assert_eq!(html("\nType", &blank_first), "<ul><li><br>Type</li></ul>", "two lines, as it was written");
    let stray = Formatting { marks: Vec::new(), lines: vec![Line::Continued] };
    assert_eq!(html("Hi", &stray), "<div>Hi</div>", "with no item before it, it is a line of its own");
}
