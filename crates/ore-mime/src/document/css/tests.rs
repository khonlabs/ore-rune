use super::*;

#[test]
fn reads_what_hides_an_element() {
    for style in [
        "display:none",
        "DISPLAY: None !important",
        "visibility: hidden",
        "visibility:collapse",
        "opacity: 0",
        "mso-hide:all",
        "max-height:0px; overflow:hidden",
        "height: 0; overflow: hidden",
        "overflow:hidden;max-height:0",
    ] {
        assert!(Declared::read(style).hidden(), "{style}");
    }
    for style in ["display:block", "opacity:0.5", "max-height:0", "overflow:hidden", "font-size:0", "", "display"] {
        assert!(!Declared::read(style).hidden(), "{style}");
    }
}

#[test]
fn reads_emphasis() {
    assert_eq!(Declared::read("font-weight: bold").bold, Some(true));
    assert_eq!(Declared::read("font-weight:700").bold, Some(true));
    assert_eq!(Declared::read("font-weight: 400").bold, Some(false));
    assert_eq!(Declared::read("font-weight: normal").bold, Some(false));
    assert_eq!(Declared::read("font-style: italic").italic, Some(true));
    assert_eq!(Declared::read("font-style: oblique 10deg").italic, Some(true));
    let underlined = Declared::read("text-decoration: underline line-through");
    assert_eq!((underlined.underline, underlined.strike), (Some(true), Some(true)));
    let none = Declared::read("text-decoration:none");
    assert_eq!((none.underline, none.strike), (Some(false), Some(false)));
    assert_eq!(Declared::read("color: red").bold, None);
}

#[test]
fn reads_whitespace_kept_as_written_and_lines_kept_whole() {
    let read = |value: &str| Declared::read(&format!("white-space: {value}")).white_space;
    for value in ["pre-wrap", "pre-line", "break-spaces"] {
        assert_eq!(read(value), Some(WhiteSpace::KeptWrapping), "{value}");
    }
    assert_eq!(read("pre"), Some(WhiteSpace::Kept));
    assert_eq!(read("nowrap"), Some(WhiteSpace::Unbroken));
    assert_eq!(read("normal"), Some(WhiteSpace::Normal));
    assert_eq!(read("inherit"), None, "left as it is around it");
    assert!(WhiteSpace::Kept.keeps() && !WhiteSpace::Kept.wraps());
    assert!(!WhiteSpace::Unbroken.keeps() && !WhiteSpace::Unbroken.wraps());
    assert!(WhiteSpace::KeptWrapping.keeps() && WhiteSpace::KeptWrapping.wraps());
}

#[test]
fn reads_sizes_in_any_unit() {
    let image = Declared::read("width: 300px; height:150PX; min-height: 2em");
    assert_eq!((image.width, image.height), (Some(Dimension::Px(300.0)), Some(Dimension::Px(150.0))));
    assert_eq!(image.min_height, Some(Dimension::Em(2.0)));
    assert_eq!(Declared::read("width: 100%").width, Some(Dimension::Percent(100.0)));
    assert_eq!(Declared::read("width: 12pt").width, Some(Dimension::Px(16.0)));
    assert_eq!(Declared::read("max-width: 458px").max_width, Some(Dimension::Px(458.0)));
    assert_eq!(Declared::read("max-width: auto").max_width, None, "auto is no limit");
    assert_eq!(Declared::read("box-sizing: border-box").border_box, Some(true));
    assert_eq!(Declared::read("box-sizing: content-box").border_box, Some(false));
}

#[test]
fn reads_margins_padding_and_their_shorthands() {
    let centred = Declared::read("margin: 0 auto; padding: 0 8px 20px");
    assert_eq!(
        centred.margin,
        [Some(Dimension::Px(0.0)), Some(Dimension::Auto), Some(Dimension::Px(0.0)), Some(Dimension::Auto)]
    );
    assert_eq!(
        centred.padding,
        [Some(Dimension::Px(0.0)), Some(Dimension::Px(8.0)), Some(Dimension::Px(20.0)), Some(Dimension::Px(8.0))]
    );
    // A later side wins over the shorthand before it, as `margin: auto; margin-left: 0` does.
    let pushed = Declared::read("margin: auto; margin-left: 0");
    assert_eq!(
        pushed.margin,
        [Some(Dimension::Auto), Some(Dimension::Auto), Some(Dimension::Auto), Some(Dimension::Px(0.0))]
    );
}

#[test]
fn reads_frames_and_corners() {
    let card = Declared::read("border: 1px solid #dadce0; border-radius: 8px");
    let side =
        BorderSide { width: Some(Dimension::Px(1.0)), drawn: Some(true), color: Some(Color::rgb(218, 220, 224)) };
    assert_eq!(card.border, [side; 4]);
    assert_eq!(card.radius, [Some(Dimension::Px(8.0)); 4]);
    let circle = Declared::read("border-radius: 50%");
    assert_eq!(circle.radius, [Some(Dimension::Percent(50.0)); 4]);
    let underline = Declared::read("border-bottom: 2px dashed red");
    assert_eq!(underline.border[2].drawn, Some(true));
    assert_eq!(underline.border[0], BorderSide::default());
    assert_eq!(Declared::read("border: none").border[0].drawn, Some(false));
}

#[test]
fn reads_colours_and_pictures_behind() {
    let declared = Declared::read("color: #3c4043; background: #8ab4f8 url('https://x.example/a.png') no-repeat");
    assert_eq!(declared.color, Some(Color::rgb(60, 64, 67)));
    assert_eq!(declared.background, Some(Color::rgb(138, 180, 248)));
    assert_eq!(declared.backdrop.as_deref(), Some("https://x.example/a.png"), "an address keeps its case");
    let cover = Declared::read("background-image: url(https://x.example/B.png); background-size: cover");
    assert_eq!(cover.backdrop.as_deref(), Some("https://x.example/B.png"));
    assert_eq!(cover.backdrop_fit, Some(BackdropFit::Cover));
}

#[test]
fn reads_flexible_rows() {
    let row = Declared::read("display: flex; justify-content: space-between; align-items: center; gap: 8px");
    assert_eq!(row.display, Some(Display::Flex));
    assert_eq!(
        (row.justify, row.cross, row.gap),
        (Some(Justify::Between), Some(Cross::Center), Some(Dimension::Px(8.0)))
    );
    assert_eq!(Declared::read("flex: 1").grow, Some(1.0));
    assert_eq!(Declared::read("align-self: flex-end").cross_self, Some(Cross::End));
}

#[test]
fn reads_the_font_shorthand_its_weight_apart_from_its_size() {
    let label = Declared::read("font: 400 12px Roboto; line-height: 16px");
    assert_eq!((label.font_size, label.bold), (Some(FontSize::Px(12.0)), Some(false)));
    assert_eq!(label.line, Some(LineValue::Px(16.0)));
    let heading = Declared::read("font: italic bold 14px/20px 'Courier New', monospace");
    assert_eq!((heading.font_size, heading.line), (Some(FontSize::Px(14.0)), Some(LineValue::Px(20.0))));
    assert_eq!((heading.italic, heading.bold, heading.mono), (Some(true), Some(true), Some(true)));
    assert_eq!(Declared::read("font: 700 large Arial").font_size, Some(FontSize::Reading(18.0 / 16.0)));
    assert_eq!(Declared::read("font: 400 Roboto").font_size, None, "no size, no font");
}

#[test]
fn important_declarations_come_last() {
    assert_eq!(Declared::read("color: red !important; color: blue").color, Some(Color::rgb(255, 0, 0)));
    assert_eq!(Declared::read("color: red; color: blue").color, Some(Color::rgb(0, 0, 255)));
}

#[test]
fn a_data_url_does_not_confuse_the_declarations() {
    let declared = Declared::read("background:url(data:image/png;base64,display:none);font-weight:bold");
    assert!(declared.bold == Some(true));
    assert!(!declared.hidden());
}
