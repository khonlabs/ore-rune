use rune::SystemAccent;

use super::*;

#[test]
fn hex_values_decode_as_runes_parser_does() {
    for (value, text) in [(0xD2460F, "#D2460F"), (0xE85A28, "#E85A28"), (0x161616, "#161616")] {
        assert_eq!(srgb(value), rune::color::hex(text).unwrap());
    }
}

#[test]
fn popovers_close_on_escape_in_either_appearance() {
    let theme = Theme::ore();
    for contrast in [Contrast::Standard, Contrast::Increased] {
        assert!(theme.scheme(false, contrast).kit.popover_escape && theme.scheme(true, contrast).kit.popover_escape);
    }
}

#[test]
fn more_contrast_brings_muted_words_and_edges_closer_to_the_ink() {
    let theme = Theme::ore();
    for dark in [false, true] {
        let (standard, increased) = (theme.scheme(dark, Contrast::Standard), theme.scheme(dark, Contrast::Increased));
        assert_eq!((standard.contrast, increased.contrast), (Contrast::Standard, Contrast::Increased));
        let (c, more) = (&standard.kit.c, &increased.kit.c);
        assert_eq!(more.text_base, c.text_base, "the ink stays");
        assert_eq!(more.bg_base, c.bg_base, "and the page");
        assert_eq!(increased.signal, standard.signal, "and the signal");
        assert_ne!(more.text_muted, c.text_muted);
        assert_ne!(more.border_base, c.border_base);
    }
}

#[test]
fn ores_own_signal_is_vermilion() {
    let theme = Theme::ore();
    assert_eq!(theme.accent(), Accent::Ore);
    for contrast in [Contrast::Standard, Contrast::Increased] {
        assert_eq!(theme.scheme(false, contrast).signal, srgb(0xD2460F));
        assert_eq!(theme.scheme(true, contrast).signal, srgb(0xE85A28));
    }
}

#[test]
fn an_accent_the_person_chose_takes_vermilions_place_in_either_appearance() {
    let (light, dark) = (srgb(0x953D96), srgb(0xA550A7));
    let chosen = Accent::Chosen(SystemAccent::new(light, dark));
    let theme = Theme::new(chosen);
    assert_eq!(theme.accent(), chosen);
    for contrast in [Contrast::Standard, Contrast::Increased] {
        for (is_dark, color) in [(false, light), (true, dark)] {
            let scheme = theme.scheme(is_dark, contrast);
            assert_eq!(scheme.signal, color, "the signal, dark: {is_dark}, {contrast:?}");
            assert_eq!(scheme.kit.c.bg_accent, color, "and rune-kit's accent with it");
            assert_eq!(scheme.kit.c.text_accent, color);
        }
    }
    let ore = Theme::ore();
    assert_eq!(
        theme.scheme(false, Contrast::Standard).kit.c.bg_base,
        ore.scheme(false, Contrast::Standard).kit.c.bg_base
    );
    assert_eq!(
        theme.scheme(true, Contrast::Standard).wash,
        ore.scheme(true, Contrast::Standard).wash,
        "the page and wash stay"
    );
}

#[test]
fn messages_are_drawn_on_the_page_their_colours_were_chosen_for_in_either_appearance() {
    let theme = Theme::ore();
    for contrast in [Contrast::Standard, Contrast::Increased] {
        let light = theme.scheme(false, contrast);
        let dark = theme.scheme(true, contrast);
        for scheme in [light, dark] {
            assert_eq!(scheme.pages.light.c.page, srgb(0xFFFFFF), "{contrast:?}");
            assert_eq!(scheme.pages.light.c.text_base, light.kit.c.text_base);
            assert_eq!(scheme.pages.light.c.text_muted, light.kit.c.text_muted, "at the same contrast");
            assert_eq!(scheme.pages.light.c.border_base, light.kit.c.border_base);
            assert_eq!(scheme.pages.dark.c.page, srgb(0x161616), "{contrast:?}");
            assert_eq!(scheme.pages.dark.c.text_base, dark.kit.c.text_base);
            assert_eq!(scheme.pages.dark.c.text_muted, dark.kit.c.text_muted, "at the same contrast");
            assert!(!scheme.pages.light.dark && scheme.pages.dark.dark);
        }
    }
}
