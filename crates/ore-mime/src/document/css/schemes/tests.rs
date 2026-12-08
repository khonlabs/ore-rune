use super::*;

const LIGHT: ColorScheme = ColorScheme::Light;
const DARK: ColorScheme = ColorScheme::Dark;

/// The scheme a light window reads a page saying `value` in, then a dark one.
fn read_in(value: &str) -> (Option<ColorScheme>, Option<ColorScheme>) {
    let schemes = ColorSchemes::parse(value).unwrap_or_else(|| panic!("{value} is a color-scheme"));
    (schemes.used(LIGHT), schemes.used(DARK))
}

#[test]
fn a_page_reading_in_both_schemes_reads_in_the_windows() {
    for value in ["light dark", "dark light", "Light Dark", "only light dark", "light dark only", "light brand dark"] {
        assert_eq!(read_in(value), (Some(LIGHT), Some(DARK)), "{value}");
    }
}

#[test]
fn a_page_reading_in_one_scheme_reads_in_it_in_any_window() {
    for value in ["light", "only light", "light only", "light sepia"] {
        assert_eq!(read_in(value), (Some(LIGHT), Some(LIGHT)), "{value}");
    }
    for value in ["dark", "only dark"] {
        assert_eq!(read_in(value), (Some(DARK), Some(DARK)), "{value}");
    }
}

#[test]
fn a_page_naming_no_scheme_ore_reads_in_says_nothing() {
    for value in ["normal", "NORMAL", "sepia", "inherit", "initial"] {
        assert_eq!(read_in(value), (None, None), "{value}");
        assert!(ColorSchemes::parse(value).is_some_and(ColorSchemes::is_normal), "{value}");
    }
}

#[test]
fn what_isnt_a_color_scheme_is_no_value() {
    for value in
        ["", "  ", "only", "only only", "light only dark", "normal light", "light, dark", "light 2x", "only only light"]
    {
        assert_eq!(ColorSchemes::parse(value), None, "{value}");
    }
}
