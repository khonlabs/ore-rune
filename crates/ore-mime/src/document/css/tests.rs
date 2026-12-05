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
        assert!(Declared::read(style).hidden, "{style}");
    }
    for style in ["display:block", "opacity:0.5", "max-height:0", "overflow:hidden", "font-size:0", "", "display"] {
        assert!(!Declared::read(style).hidden, "{style}");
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
fn reads_whitespace_kept_as_written() {
    for value in ["pre", "pre-wrap", "pre-line", "break-spaces"] {
        assert_eq!(Declared::read(&format!("white-space: {value}")).keeps_whitespace, Some(true), "{value}");
    }
    assert_eq!(Declared::read("white-space: nowrap").keeps_whitespace, Some(false));
}

#[test]
fn reads_sizes_and_margins() {
    let image = Declared::read("width: 300px; height:150PX");
    assert_eq!((image.width, image.height), (Some(300.0), Some(150.0)));
    assert_eq!(Declared::read("width: 100%").width, None);
    assert_eq!(Declared::read("width: 12pt").width, Some(16.0));
    for style in ["margin:0", "margin: 0px 0 0 0", "margin:0 auto", "margin-top:0;margin-bottom:0", "margin: 0 1em 0"] {
        assert!(Declared::read(style).no_vertical_margin, "{style}");
    }
    for style in ["margin: 0 0 1em", "margin-top: 0", "margin: 1em 0", ""] {
        assert!(!Declared::read(style).no_vertical_margin, "{style}");
    }
}

#[test]
fn reads_lengths() {
    assert_eq!(length("600"), Some(600.0));
    assert_eq!(length(" 600px "), Some(600.0));
    assert_eq!(length("0em"), Some(0.0));
    assert_eq!(length("0%"), Some(0.0));
    for value in ["2em", "50%", "auto", "-3px", "NaNpx", "inf", ""] {
        assert_eq!(length(value), None, "{value}");
    }
}

#[test]
fn a_data_url_does_not_confuse_the_declarations() {
    let declared = Declared::read("background:url(data:image/png;base64,display:none);font-weight:bold");
    assert!(declared.bold == Some(true));
}
