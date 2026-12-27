use super::super::conditions::MAX_DEPTH;
use super::*;

/// Where `list` holds: in a light window 700 pixels wide, then in a dark one.
fn holds(list: &str) -> (bool, bool) {
    let media = Media::of(list);
    let window = |scheme| Window { scheme, width: Px::new(700.0) };
    (media.holds(window(ColorScheme::Light)), media.holds(window(ColorScheme::Dark)))
}

/// Whether `list` holds in a light window `width` pixels wide.
fn holds_at(list: &str, width: f32) -> bool {
    Media::of(list).holds(Window { scheme: ColorScheme::Light, width: Px::new(width) })
}

const LIGHT: (bool, bool) = (true, false);
const DARK: (bool, bool) = (false, true);
const EITHER: (bool, bool) = (true, true);
const NEVER: (bool, bool) = (false, false);

#[test]
fn a_dark_theme_applies_to_the_dark_reading_alone() {
    for list in [
        "(prefers-color-scheme: dark)",
        "(PREFERS-COLOR-SCHEME:DARK)",
        "screen and (prefers-color-scheme: dark)",
        "only screen and (prefers-color-scheme : dark)",
        "all and (prefers-color-scheme: dark)",
        "not all and (prefers-color-scheme: light)",
        "(prefers-color-scheme: dark), print",
        "((prefers-color-scheme: dark))",
        "not (prefers-color-scheme: light)",
    ] {
        assert_eq!(holds(list), DARK, "{list}");
    }
    assert_eq!(holds("(prefers-color-scheme: light)"), LIGHT);
}

#[test]
fn the_medium_and_a_scheme_alone_hold_in_either() {
    for list in ["", "all", "screen", "only screen", "SCREEN", "(prefers-color-scheme)", "print, screen"] {
        assert_eq!(holds(list), EITHER, "{list}");
    }
    let either = "(prefers-color-scheme: light) or (prefers-color-scheme: dark)";
    assert_eq!(holds(either), EITHER);
}

#[test]
fn a_narrow_layout_applies_to_narrow_windows_alone() {
    for list in ["only screen and (max-width: 600px)", "(width <= 600px)", "(max-device-width:37.5em)"] {
        assert!(holds_at(list, 600.0) && !holds_at(list, 600.5), "{list}");
    }
    assert!(!holds_at("(width < 600px)", 600.0) && holds_at("(width < 600px)", 599.5));
    for list in ["screen and (min-width:480px)", "(480px <= width)", "not (max-width: 479.98px)"] {
        assert!(holds_at(list, 480.0) && !holds_at(list, 479.9), "{list}");
    }
    let between = "(min-width: 480px) and (max-width: 700px)";
    for list in [between, "(480px <= width <= 700px)"] {
        assert_eq!([400.0, 480.0, 700.0, 701.0].map(|width| holds_at(list, width)), [false, true, true, false]);
    }
    assert_eq!(holds("(prefers-color-scheme: dark) and (max-width: 700px)"), DARK);
    let widths: Vec<f32> = Media::of(between).widths().into_iter().map(Px::get).collect();
    assert_eq!(widths, [480.0, 700.0 + 1.0 / 64.0], "where windows are told apart");
}

#[test]
fn a_window_is_a_screen_with_a_mouse_and_a_sharp_still_display() {
    for list in
        ["(hover)", "(pointer: fine)", "(-webkit-min-device-pixel-ratio: 2)", "(prefers-reduced-motion: no-preference)"]
    {
        assert_eq!(holds(list), EITHER, "{list}");
    }
    for list in
        ["(hover: none)", "(pointer: coarse)", "(prefers-reduced-motion)", "print", "not screen", "(monochrome)"]
    {
        assert_eq!(holds(list), NEVER, "{list}");
    }
}

#[test]
fn a_query_that_cant_be_read_never_holds_turned_round_or_not() {
    for list in [
        "(aspect-lunch: 2)",
        "not (aspect-lunch: 2)",
        "not all and (aspect-lunch: 2)",
        "(max-width: 600)",
        "(prefers-color-scheme: dim)",
        "(prefers-color-scheme: dark",
        "screen and",
        "screen (prefers-color-scheme: dark)",
        "(prefers-color-scheme: dark) and (prefers-color-scheme: dark) or (hover)",
        "only (prefers-color-scheme: dark)",
        "and",
        "screen and (prefers-color-scheme: dark) or (prefers-color-scheme: light)",
    ] {
        assert_eq!(holds(list), NEVER, "{list}");
    }
}

#[test]
fn an_unknown_feature_beside_a_true_one_in_an_or_holds() {
    assert_eq!(holds("(aspect-lunch: 2) or (prefers-color-scheme: dark)"), DARK);
    assert_eq!(holds("(aspect-lunch: 2), (prefers-color-scheme: dark)"), DARK);
    assert_eq!(holds("(aspect-lunch: 2) and (prefers-color-scheme: dark)"), NEVER);
    // False beside unknown in an `and` is false, and turned round holds.
    assert_eq!(holds("not ((aspect-lunch: 2) and (prefers-color-scheme: dark))"), LIGHT);
}

#[test]
fn nested_media_hold_where_both_do() {
    let dark = Media::of("(prefers-color-scheme: dark)");
    let both = Media::of("(max-width: 600px)").within(&dark);
    let window = |scheme, width| Window { scheme, width: Px::new(width) };
    assert!(both.holds(window(ColorScheme::Dark, 400.0)));
    assert!(!both.holds(window(ColorScheme::Light, 400.0)) && !both.holds(window(ColorScheme::Dark, 800.0)));
    assert!(Media::of("(prefers-color-scheme: light)").within(&dark).never());
    assert!(!Media::ALL.never());
}

#[test]
fn brackets_deeper_than_any_query_needs_are_unknown() {
    let deep = format!("{}prefers-color-scheme: dark{}", "(".repeat(MAX_DEPTH + 2), ")".repeat(MAX_DEPTH + 2));
    assert_eq!(holds(&deep), NEVER);
    let within = format!("{}prefers-color-scheme: dark{}", "(".repeat(MAX_DEPTH), ")".repeat(MAX_DEPTH));
    assert_eq!(holds(&within), DARK);
    let crafted = "(".repeat(100_000);
    assert_eq!(holds(&crafted), NEVER);
}

#[test]
fn the_widths_it_holds_at_are_ranges() {
    let px = Px::new;
    let ranges = |query: &str| Media::of(query).ranges(ColorScheme::Light);
    assert_eq!(ranges("screen"), [(Px::ZERO, None)]);
    assert_eq!(ranges("print"), []);
    assert_eq!(ranges("(prefers-color-scheme: dark) and (min-width: 10px)"), []);
    assert_eq!(ranges("(min-width: 600px)"), [(px(600.0), None)]);
    assert_eq!(ranges("(min-width: 300px) and (max-width: 600px)"), [(px(300.0), Some(just_over(px(600.0))))]);
    assert_eq!(ranges("(max-width: 299px), (min-width: 600px)").len(), 2);
    assert_eq!(ranges("(width < 500px), (width >= 500px)"), [(Px::ZERO, None)], "side by side they are one");
}
