use super::*;

/// What a length comes to for text 20 pixels large in a window 500 wide.
fn read(value: &str) -> Option<Length> {
    dimension(value)?.length(Scale { font: 20.0, window: 500.0 })
}

#[test]
fn reads_lengths_in_absolute_and_relative_units() {
    for (value, px) in [
        ("12px", 12.0),
        ("9pt", 12.0),
        ("1in", 96.0),
        ("1pc", 16.0),
        ("2.54cm", 96.0),
        ("25.4mm", 96.0),
        ("1.5em", 30.0),
        ("2rem", 32.0),
        ("1ex", 10.0),
        ("10vw", 50.0),
        ("50vh", 400.0),
        ("-4px", -4.0),
        ("0", 0.0),
    ] {
        assert_eq!(read(value), Some(Length::px(px)), "{value}");
    }
    assert_eq!(read("40%"), Some(Length::percent(40.0)));
    assert_eq!(dimension("AUTO"), Some(Dimension::Auto));
    assert_eq!(dimension("max-content"), Some(Dimension::Most));
    for value in ["600", "NaNpx", "", "12 px", "1foo", "calc(1px", "calc(1 + 2px)"] {
        assert_eq!(dimension(value), None, "{value}");
    }
}

#[test]
fn sums_come_to_pixels_and_a_share() {
    assert_eq!(read("calc(100% - 20px)"), Some(Length::sum(100.0, -20.0)));
    assert_eq!(read("calc((100% - 1em) / 2)"), Some(Length::sum(50.0, -10.0)));
    assert_eq!(read("calc(2 * 8px + 4px)"), Some(Length::px(20.0)));
    assert_eq!(read("max(12px, 1em)"), Some(Length::px(20.0)));
    assert_eq!(read("clamp(10px, 5vw, 18px)"), Some(Length::px(18.0)));
}

#[test]
fn a_share_with_a_bound_is_both_until_what_holds_it_is_known() {
    let bounded = |value: &str| dimension(value).and_then(|size| size.bounded(Scale::ROOT));
    let (full, wide) = (Length::FULL, Length::px(600.0));
    assert_eq!(bounded("min(100%, 600px)"), Some((full, None, Some(wide))));
    assert_eq!(bounded("max(100%, 600px)"), Some((full, Some(wide), None)));
    assert_eq!(bounded("clamp(300px, 100%, 600px)"), Some((full, Some(Length::px(300.0)), Some(wide))));
    assert_eq!(read("min(5%, 24px)"), Some(Length::px(24.0)), "by a box as wide as mail is designed");
}

#[test]
fn reads_the_lengths_attributes_hold() {
    let read = |value: &str| attribute_dimension(value);
    for value in ["600", " 600px ", "600.0", "600pt"] {
        assert_eq!(read(value), Some(Dimension::px(600.0)), "{value}");
    }
    assert_eq!(read("50%"), Some(Dimension::percent(50.0)));
    for value in ["auto", "-3px", "inf", ""] {
        assert_eq!(read(value), None, "{value}");
    }
}

#[test]
fn a_hostile_sum_is_no_length() {
    let deep = format!("calc({}1px{})", "(".repeat(100_000), ")".repeat(100_000));
    assert_eq!(dimension(&deep), None);
}
