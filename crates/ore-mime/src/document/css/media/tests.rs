use super::*;

/// Where `list` holds: in a light reading, then in a dark one.
fn holds(list: &str) -> (bool, bool) {
    let media = Media::of(list);
    (media.holds(ColorScheme::Light), media.holds(ColorScheme::Dark))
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
fn a_query_asking_what_a_page_read_for_any_width_doesnt_know_never_holds() {
    for list in [
        // A phone's layout, an older mail program's, or a printout.
        "only screen and (max-width: 600px)",
        "screen and (min-width:480px)",
        "(width >= 600px)",
        "(prefers-color-scheme: dark) and (max-width: 600px)",
        "screen and (-webkit-min-device-pixel-ratio: 2)",
        "print",
        "not screen",
        // Unknown stays unknown when turned round.
        "not all and (max-width: 600px)",
        "not (max-width: 600px)",
        // What can't be read.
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
    assert_eq!(holds("(max-width: 600px) or (prefers-color-scheme: dark)"), DARK);
    assert_eq!(holds("(max-width: 600px), (prefers-color-scheme: dark)"), DARK);
    assert_eq!(holds("(max-width: 600px) and (prefers-color-scheme: dark)"), NEVER);
    // False beside unknown in an `and` is false, and turned round holds.
    assert_eq!(holds("not ((max-width: 600px) and (prefers-color-scheme: dark))"), LIGHT);
}

#[test]
fn nested_media_hold_where_both_do() {
    let dark = Media::of("(prefers-color-scheme: dark)");
    assert_eq!(Media::of("screen").within(dark), dark);
    assert!(Media::of("(prefers-color-scheme: light)").within(dark).never());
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
