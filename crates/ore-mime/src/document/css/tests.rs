use ore_core::document::{Axis, Clear, Color, Cross, Float, Justify, Length, Line, Marker, Overflow, Side};

use super::declared::{LayerPaint, LayerSizeValue, Stroke};
use super::*;

const fn px(px: f32) -> Option<Dimension> {
    Some(Dimension::px(px))
}

fn ink(r: u8, g: u8, b: u8) -> Option<Ink> {
    Some(Ink::Color(Color::rgb(r, g, b)))
}

#[test]
fn reads_what_hides_an_element() {
    for style in [
        "display:none",
        "DISPLAY: None !important",
        "visibility: hidden",
        "visibility:collapse",
        "opacity: 0",
        "max-height:0px; overflow:hidden",
        "height: 0; overflow: hidden",
        "overflow:hidden;max-height:0",
        "position:absolute; clip:rect(0, 0, 0, 0)",
    ] {
        assert!(Declared::read(style).hidden(), "{style}");
    }
    for style in [
        "display:block",
        "opacity:0.5",
        "mso-hide:all",
        "max-height:0",
        "overflow:hidden",
        "font-size:0",
        "",
        "display",
        // A box as tall as its padding, whose picture shows behind it.
        "height:0; padding-bottom:56%; overflow:hidden",
    ] {
        assert!(!Declared::read(style).hidden(), "{style}");
    }
}

#[test]
fn reads_emphasis() {
    for (weight, read) in [
        ("bold", WeightValue::BOLD),
        ("700", WeightValue::BOLD),
        ("400", WeightValue::Of(400)),
        ("normal", WeightValue::Of(400)),
        ("350", WeightValue::Of(350)),
        ("bolder", WeightValue::Bolder),
    ] {
        assert_eq!(Declared::read(&format!("font-weight: {weight}")).weight, Some(read), "{weight}");
    }
    assert_eq!(Declared::read("font-style: italic").italic, Some(true));
    assert_eq!(Declared::read("font-style: oblique 10deg").italic, Some(true));
    let underlined = Declared::read("text-decoration: underline line-through dotted red");
    assert_eq!((underlined.underline, underlined.strike), (Some(true), Some(true)));
    assert_eq!(underlined.rule, ink(255, 0, 0));
    let none = Declared::read("text-decoration:none");
    assert_eq!((none.underline, none.strike), (Some(false), Some(false)));
    assert_eq!(Declared::read("color: red").weight, None);
}

#[test]
fn reads_what_becomes_of_spaces_and_where_lines_break() {
    // Whether it keeps spaces, keeps line ends and wraps its lines.
    for (value, keeps) in [
        ("normal", [false, false, true]),
        ("nowrap", [false, false, false]),
        ("pre", [true, true, false]),
        ("pre-wrap", [true, true, true]),
        ("break-spaces", [true, true, true]),
        ("pre-line", [false, true, true]),
    ] {
        let read = Declared::read(&format!("white-space: {value}")).white_space;
        let read = read.map(|read| [read.keeps_spaces(), read.keeps_lines(), read.wraps()]);
        assert_eq!(read, Some(keeps), "{value}");
    }
    assert_eq!(Declared::read("white-space: inherit").white_space, None, "left as it is around it");
}

#[test]
fn reads_sizes_and_leaves_what_isnt_one() {
    let image = Declared::read("width: 300px; height:150PX; min-height: 2em; width: wide; height: -4px");
    assert_eq!((image.width, image.height, image.min_height), (px(300.0), px(150.0), Some(Dimension::em(2.0))));
    assert_eq!(Declared::read("width: 100%").width, Some(Dimension::percent(100.0)));
    assert_eq!(Declared::read("width: 600").width, None, "a bare number is no width");
    assert_eq!(Declared::read("max-width: 458px; max-width: none").max_width, None, "none is no limit");
    assert_eq!(Declared::read("box-sizing: border-box").border_box, Some(true));
    assert_eq!(Declared::read("box-sizing: content-box").border_box, Some(false));
}

#[test]
fn reads_margins_padding_and_their_shorthands() {
    let centred = Declared::read("margin: 0 auto; padding: 0 8px 20px");
    assert_eq!(centred.margin, [px(0.0), Some(Dimension::Auto), px(0.0), Some(Dimension::Auto)]);
    assert_eq!(centred.padding, [px(0.0), px(8.0), px(20.0), px(8.0)]);
    // A later side wins over the shorthand before it, as `margin: auto; margin-left: 0` does.
    let auto = Some(Dimension::Auto);
    assert_eq!(Declared::read("margin: auto; margin-left: 0").margin, [auto, auto, auto, px(0.0)]);
    let sides = Declared::read("margin-inline: auto; padding-block: 4px 6px; margin-top: -12px");
    assert_eq!((sides.margin, sides.padding), ([px(-12.0), auto, None, auto], [px(4.0), None, px(6.0), None]));
}

#[test]
fn reads_frames_and_corners() {
    let card = Declared::read("border: 1px solid #dadce0; border-radius: 8px");
    let side = BorderSide { width: px(1.0), stroke: Some(Stroke::Line(Line::Solid)), ink: ink(218, 220, 224) };
    assert_eq!((card.border, card.radius), ([side; 4], [px(8.0); 4]));
    let corners = Declared::read("border-radius: 50% 4px / 8px; border-bottom-left-radius: 0");
    assert_eq!(corners.radius, [Some(Dimension::percent(50.0)), px(4.0), Some(Dimension::percent(50.0)), px(0.0)]);
    let underline = Declared::read("border-bottom: 2px dashed red").border;
    assert_eq!(underline[2].drawn(), Some((Dimension::px(2.0), Line::Dashed)));
    assert_eq!(underline[0], BorderSide::default());
    assert_eq!(Declared::read("border: none").border[0].drawn(), None);
    assert_eq!(Declared::read("border-width: 2px").border[0].drawn(), None, "no line without a style");
    let parts = Declared::read("border-style: solid; border-width: 1px 0; border-color: red blue").border;
    assert_eq!((parts[0].width, parts[1].width, parts[1].ink), (px(1.0), px(0.0), ink(0, 0, 255)));
}

#[test]
fn reads_colours_and_what_is_painted_over_them() {
    let declared = Declared::read("color: #3c4043; background: #8ab4f8 url('https://x.example/a.png') no-repeat");
    assert_eq!((declared.color, declared.background), (ink(60, 64, 67), ink(138, 180, 248)));
    let picture = |address: &str| LayerPaint::Picture(address.to_owned());
    assert_eq!(declared.layers, [picture("https://x.example/a.png")]);
    assert_eq!(declared.layer_repeats, [[false; 2]]);
    let cover = Declared::read("background-image: url(https://x.example/B.png); background-size: cover");
    assert_eq!(cover.layers, [picture("https://x.example/B.png")], "an address keeps its case");
    assert_eq!(cover.layer_sizes, [LayerSizeValue::Cover]);
    let over = Declared::read("background: linear-gradient(#0008, #0008), url(cid:a) right 10px top / 50% auto, teal");
    assert!(matches!(over.layers.as_slice(), [LayerPaint::Blend(_), LayerPaint::Picture(_), LayerPaint::Nothing]));
    let at = over.layer_places[1].map(|place| place.length(Scale::ROOT));
    assert_eq!(at, [Some(Length::sum(100.0, -10.0)), Some(Length::ZERO)]);
    assert_eq!(over.background, ink(0, 128, 128));
    assert_eq!(Declared::read("background: red; background: lunch").background, ink(255, 0, 0));
    let shadows = Declared::read("box-shadow: 0 1px 2px rgba(0,0,0,.2), inset 0 0 0 1px #fff").shadows;
    assert_eq!((shadows.len(), shadows[1].inset), (2, true));
}

#[test]
fn reads_how_boxes_are_arranged() {
    let row = Declared::read("display: flex; justify-content: space-between; align-items: center; gap: 8px 4px");
    assert_eq!(
        (row.display, row.justify, row.cross),
        (Some(Display::Flex), Some(Justify::Between), Some(Cross::Center))
    );
    assert_eq!(row.gap, [px(8.0), px(4.0)]);
    let down = Declared::read("flex-flow: column-reverse wrap");
    assert_eq!((down.axis, down.wrap), (Some((Axis::Down, true)), Some(true)));
    let item = Declared::read("flex: 1; align-self: flex-end; order: -1");
    assert_eq!((item.grow, item.shrink, item.basis), (Some(1.0), Some(1.0), Some(Dimension::percent(0.0))));
    assert_eq!((item.cross_self, item.order), (Some(Cross::End), Some(-1)));
    let spelled = Declared::read("flex: 0 0 200px");
    assert_eq!((spelled.grow, spelled.shrink, spelled.basis), (Some(0.0), Some(0.0), px(200.0)));
}

#[test]
fn reads_where_a_box_stands() {
    let aside = Declared::read("float: left; clear: both; overflow: hidden");
    assert_eq!((aside.float, aside.clear), (Some(Some(Float::Left)), Some(Clear::Both)));
    assert_eq!(aside.overflow, Some(Overflow::Hidden));
    assert_eq!(Declared::read("float: left; float: none").float, Some(None));
    let placed = Declared::read("position: absolute; top: -8px; inset-inline-end: 0; z-index: 2");
    assert_eq!((placed.position, placed.layer), (Some(Placement::Around), Some(2)));
    assert_eq!(placed.inset, [px(-8.0), px(0.0), None, None]);
    assert_eq!(Declared::read("position: sticky").position, Some(Placement::Flow));
}

#[test]
fn reads_the_font_shorthand_its_weight_apart_from_its_size() {
    let size = |size: f32| Some(FontSize::Of(Dimension::px(size)));
    let label = Declared::read("font: 400 12px Roboto; line-height: 16px");
    assert_eq!((label.font_size, label.weight), (size(12.0), Some(WeightValue::Of(400))));
    assert_eq!(label.line, Some(LineValue::Of(Dimension::px(16.0))));
    let heading = Declared::read("font: italic bold 14px/20px 'Courier New', monospace");
    assert_eq!((heading.font_size, heading.line), (size(14.0), Some(LineValue::Of(Dimension::px(20.0)))));
    assert_eq!((heading.italic, heading.weight), (Some(true), Some(WeightValue::BOLD)));
    let family = heading.family.expect("its typefaces");
    assert_eq!((family.list.as_str(), family.mono), ("Courier New, monospace", true));
    assert_eq!(Declared::read("font: 700 large Arial").font_size, Some(FontSize::Reading(18.0 / 16.0)));
    assert_eq!(Declared::read("font: 400 Roboto").font_size, None, "no size, no font");
}

#[test]
fn reads_how_lines_and_lists_are_set() {
    let text = Declared::read("text-align: justify; letter-spacing: 1px; line-height: 150%; text-indent: 2em");
    assert_eq!(text.align.map(|align| (align.side, align.boxes)), Some((Side::Both, false)));
    assert_eq!((text.letters, text.indent), (px(1.0), Some(Dimension::em(2.0))));
    assert_eq!(text.line, Some(LineValue::Of(Dimension::percent(150.0))), "a share of its own size");
    assert_eq!(Declared::read("line-height: 1.5").line, Some(LineValue::Times(1.5)));
    let list = Declared::read("list-style: square inside");
    assert_eq!((list.marker, list.inside), (Some(Marker::Square), Some(true)));
    assert_eq!(Declared::read("list-style: none").marker, Some(Marker::Nothing));
}

#[test]
fn important_declarations_come_last() {
    assert_eq!(Declared::read("color: red !important; color: blue").color, ink(255, 0, 0));
    assert_eq!(Declared::read("color: red; color: blue").color, ink(0, 0, 255));
}

#[test]
fn a_data_url_does_not_confuse_the_declarations() {
    let declared = Declared::read("background:url(data:image/png;base64,display:none);font-weight:bold");
    assert_eq!(declared.weight, Some(WeightValue::BOLD));
    assert!(!declared.hidden());
}
