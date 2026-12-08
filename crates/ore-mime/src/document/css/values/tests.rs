use super::*;

#[test]
fn reads_lengths_in_absolute_and_relative_units() {
    assert_eq!(dimension("12px"), Some(Dimension::Px(12.0)));
    assert_eq!(dimension("9pt"), Some(Dimension::Px(12.0)));
    assert_eq!(dimension("1in"), Some(Dimension::Px(96.0)));
    assert_eq!(dimension("1.5em"), Some(Dimension::Em(1.5)));
    assert_eq!(dimension("2rem"), Some(Dimension::Em(2.0)));
    assert_eq!(dimension("40%"), Some(Dimension::Percent(40.0)));
    assert_eq!(dimension("AUTO"), Some(Dimension::Auto));
    assert_eq!(dimension("600"), Some(Dimension::Px(600.0)), "a bare number is pixels");
    for value in ["10vw", "calc(100% - 8px)", "NaNpx", ""] {
        assert_eq!(dimension(value), None, "{value}");
    }
    assert_eq!(Dimension::Em(1.5).px(16.0), Some(24.0));
    assert_eq!(Dimension::Percent(50.0).px(16.0), None);
}

#[test]
fn reads_attribute_lengths() {
    assert_eq!(length("600"), Some(600.0));
    assert_eq!(length(" 600px "), Some(600.0));
    for value in ["2em", "50%", "auto", "-3px", "inf", ""] {
        assert_eq!(length(value), None, "{value}");
    }
}

#[test]
fn reads_colours_in_every_notation() {
    let blue = Color::rgb(66, 133, 244);
    for value in ["#4285f4", "#4285F4", "rgb(66, 133, 244)", "rgb(66 133 244)", "rgba(66,133,244,1)"] {
        assert_eq!(color(value), Some(blue), "{value}");
    }
    assert_eq!(color("#fff"), Some(Color::WHITE));
    assert_eq!(color("#0008"), Some(Color::rgba(0, 0, 0, 136)));
    assert_eq!(color("hsl(0, 100%, 50%)"), Some(Color::rgb(255, 0, 0)));
    assert_eq!(color("RebeccaPurple"), Some(Color::rgb(102, 51, 153)));
    assert_eq!(color("transparent"), Some(Color::rgba(0, 0, 0, 0)));
    for value in ["currentColor", "#12", "rgb(1, 2)", "nonsense", "url(x)"] {
        assert_eq!(color(value), None, "{value}");
    }
    assert_eq!(legacy_color("dadce0"), Some(Color::rgb(218, 220, 224)), "old mail leaves out the #");
    assert_eq!(color("dadce0"), None);
}
