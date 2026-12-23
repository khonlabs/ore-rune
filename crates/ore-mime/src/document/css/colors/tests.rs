use super::*;

#[test]
fn reads_colours_in_every_notation() {
    let blue = Color::rgb(66, 133, 244);
    for value in ["#4285f4", "#4285F4", "rgb(66, 133, 244)", "rgb(66 133 244)", "rgba(66,133,244,1)"] {
        assert_eq!(color(value), Some(blue), "{value}");
    }
    assert_eq!(color("#fff"), Some(Color::WHITE));
    assert_eq!(color("#0008"), Some(Color::rgba(0, 0, 0, 136)));
    assert_eq!(color("rgb(0 0 0 / 50%)"), Some(Color::rgba(0, 0, 0, 128)));
    assert_eq!(color("hsl(0, 100%, 50%)"), Some(Color::rgb(255, 0, 0)));
    assert_eq!(color("hsl(120deg 100% 25% / 1)"), Some(Color::rgb(0, 128, 0)));
    assert_eq!(color("hwb(0 0% 0%)"), Some(Color::rgb(255, 0, 0)));
    assert_eq!(color("color(srgb 1 0 0)"), Some(Color::rgb(255, 0, 0)));
    assert_eq!(color("RebeccaPurple"), Some(Color::rgb(102, 51, 153)));
    assert_eq!(color("transparent"), Some(Color::CLEAR));
    for value in ["currentColor", "#12", "rgb(1, 2)", "nonsense", "url(x)"] {
        assert_eq!(color(value), None, "{value}");
    }
    assert_eq!(legacy_color("dadce0"), Some(Color::rgb(218, 220, 224)), "old mail leaves out the #");
    assert_eq!(color("dadce0"), None);
    // What an attribute writes is a colour whatever it is, as browsers make one of it.
    for (value, read) in [
        ("#fff", Color::WHITE),
        ("fff", Color::rgb(15, 15, 15)),
        ("#ffffff;", Color::rgb(0xff, 0xff, 0)),
        ("Gray", Color::rgb(128, 128, 128)),
        ("chucknorris", Color::rgb(0xc0, 0, 0)),
        ("#1a73e8ff", Color::rgb(0x1a, 0x3e, 0xff)),
    ] {
        assert_eq!(legacy_color(value), Some(read), "{value}");
    }
    assert_eq!((legacy_color(""), legacy_color("transparent")), (None, None));
}

#[test]
fn colours_that_measure_what_the_eye_sees_come_out_near_what_a_browser_shows() {
    let near = |value: &str, (r, g, b): (u8, u8, u8)| {
        let read = color(value).unwrap_or_else(|| panic!("{value} is a colour"));
        let apart = [read.r.abs_diff(r), read.g.abs_diff(g), read.b.abs_diff(b)];
        assert!(apart.into_iter().all(|apart| apart <= 2), "{value}: {read:?}");
    };
    near("oklch(62.8% 0.2577 29.23)", (255, 0, 0));
    near("oklab(0.52 -0.14 0.107)", (0, 128, 0));
    near("lab(54.29% 80.81 69.89)", (255, 0, 0));
    near("lch(29.57% 131.21 301.36)", (0, 0, 255));
}

#[test]
fn a_colour_of_the_text_or_of_a_scheme_waits_for_them() {
    let ink = Color::rgb(1, 2, 3);
    let used = |value: &str, scheme| Ink::parse(value).and_then(|read| read.used(scheme, Some(ink)));
    assert_eq!(used("currentcolor", ColorScheme::Light), Some(ink));
    let both = "light-dark(#fff, black)";
    assert_eq!(
        (used(both, ColorScheme::Light), used(both, ColorScheme::Dark)),
        (Some(Color::WHITE), Some(Color::BLACK))
    );
    assert_eq!(Ink::parse("light-dark(#fff)"), None);
}
