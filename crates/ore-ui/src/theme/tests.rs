use rune::SystemAccent;
use rune_kit::ControlSize;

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
fn the_quietest_words_still_read_on_every_surface() {
    let reads = |ink: Color, on: Color| {
        let (ink, on) = (ink.luminance() + 0.05, on.luminance() + 0.05);
        ink.max(on) / ink.min(on)
    };
    for dark in [false, true] {
        let c = &Theme::ore().scheme(dark, Contrast::Standard).kit.c.clone();
        for (surface, on) in
            [("window", c.bg_deep), ("page", c.bg_base), ("card", c.layer_01), ("chosen row", c.layer_02)]
        {
            for (ink, words) in [("faint", c.text_faint), ("muted", c.text_muted)] {
                let contrast = reads(words, on);
                assert!(contrast >= 4.5, "{ink} on the {surface}, dark: {dark}: {contrast:.2}");
            }
            assert!(reads(c.text_muted, on) > reads(c.text_faint, on) + 1.0, "and the two are told apart");
        }
    }
}

#[test]
fn the_sidebar_over_the_panes_is_a_step_off_them_with_an_edge_of_its_own() {
    for (dark, contrast) in [
        (false, Contrast::Standard),
        (false, Contrast::Increased),
        (true, Contrast::Standard),
        (true, Contrast::Increased),
    ] {
        let scheme = Theme::ore().scheme(dark, contrast).clone();
        let (pane, drawer) = (&scheme.kit.c, &scheme.shell);
        assert_ne!(drawer.c.bg_deep, pane.bg_base, "dark: {dark}");
        assert_ne!(drawer.c.bg_deep, pane.bg_deep, "nor the window, as it is beside the panes");
        let edge = drawer.elevation.floating.iter().find(|layer| layer.blur == 0.0).expect("an edge");
        assert_eq!(edge.color, pane.border_base);
        assert!(drawer.elevation.floating.iter().any(|layer| layer.blur >= DRAWER_SHADOW), "and a shadow");
    }
}

#[test]
fn ores_own_signal_is_ember() {
    let theme = Theme::ore();
    assert_eq!(theme.accent(), Accent::Ore);
    for contrast in [Contrast::Standard, Contrast::Increased] {
        assert_eq!(theme.scheme(false, contrast).signal, srgb(0xE8501C));
        assert_eq!(theme.scheme(true, contrast).signal, srgb(0xFF6B3D));
    }
}

#[test]
fn a_control_that_is_on_is_in_ink_so_that_ember_says_only_what_is_worth_noticing() {
    let theme = Theme::ore();
    for contrast in [Contrast::Standard, Contrast::Increased] {
        for dark in [false, true] {
            let scheme = theme.scheme(dark, contrast);
            let c = &scheme.kit.c;
            assert_eq!(c.bg_accent, c.text_base, "dark: {dark}, {contrast:?}");
            assert_eq!(c.knob_on, c.bg_base, "what lies on it is the page's, and seen");
            assert_ne!(c.bg_accent, scheme.signal);
        }
    }
}

#[test]
fn an_accent_the_person_chose_takes_embers_place_in_either_appearance() {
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
            assert_eq!(scheme.kit.c.knob_on, Color::WHITE, "as every other app's switches have it");
        }
    }
    let ore = Theme::ore();
    assert_eq!(
        theme.scheme(false, Contrast::Standard).kit.c.bg_base,
        ore.scheme(false, Contrast::Standard).kit.c.bg_base
    );
    assert_eq!(
        theme.scheme(true, Contrast::Standard).kit.c.bg_deep,
        ore.scheme(true, Contrast::Standard).kit.c.bg_deep,
        "the page and the window stay"
    );
}

#[test]
fn messages_are_drawn_on_the_page_their_colours_were_chosen_for_in_either_appearance() {
    let theme = Theme::ore();
    for contrast in [Contrast::Standard, Contrast::Increased] {
        let light = theme.scheme(false, contrast);
        let dark = theme.scheme(true, contrast);
        for scheme in [light, dark] {
            assert_eq!(scheme.pages.light.c.page, srgb(PAGE[0]), "{contrast:?}");
            assert_eq!(scheme.pages.light.c.text_base, light.kit.c.text_base);
            assert_eq!(scheme.pages.light.c.text_muted, light.kit.c.text_muted, "at the same contrast");
            assert_eq!(scheme.pages.light.c.border_base, light.kit.c.border_base);
            assert_eq!(scheme.pages.dark.c.page, srgb(PAGE[1]), "{contrast:?}");
            assert_eq!(scheme.pages.dark.c.text_base, dark.kit.c.text_base);
            assert_eq!(scheme.pages.dark.c.text_muted, dark.kit.c.text_muted, "at the same contrast");
            assert!(!scheme.pages.light.dark && scheme.pages.dark.dark);
        }
    }
}

#[test]
fn every_control_is_a_capsule_and_a_glyphs_button_a_circle() {
    let theme = Theme::ore();
    let metrics = &theme.scheme(true, Contrast::Standard).kit.metrics;
    let (buttons, icons) = (metrics.button.expect("set"), metrics.icon_button.expect("set"));
    for size in
        [ControlSize::Mini, ControlSize::Small, ControlSize::Regular, ControlSize::Large, ControlSize::ExtraLarge]
    {
        assert_eq!(buttons.get(size).radius, buttons.get(size).height / 2.0);
        assert_eq!(icons.get(size).radius, icons.get(size).size / 2.0);
    }
    let segmented = metrics.segmented.expect("set");
    assert_eq!(segmented.radius, segmented.height / 2.0);
}

#[test]
fn a_name_takes_the_same_tint_however_it_is_cased_and_names_spread_over_the_tints() {
    let theme = Theme::ore();
    let scheme = theme.scheme(true, Contrast::Standard);

    assert_eq!(scheme.tint_of(" Nok@Ore.Example "), scheme.tint_of("nok@ore.example"));
    let senders =
        ["nok@ore.example", "ploy@ore.example", "anan@ore.example", "mika@ore.example", "billing@ore.example"];
    let mut taken: Vec<usize> = senders
        .iter()
        .filter_map(|email| scheme.tints.iter().position(|tint| *tint == scheme.tint_of(email)))
        .collect();
    assert_eq!(taken.len(), senders.len(), "each takes one of the scheme's own");
    taken.sort_unstable();
    taken.dedup();
    assert!(taken.len() >= 3, "five senders take at least three colours: {taken:?}");
}

#[test]
fn a_solid_button_is_one_flat_colour_from_its_head_to_its_foot() {
    let theme = Theme::ore();
    for dark in [false, true] {
        let kit = &theme.scheme(dark, Contrast::Standard).kit;
        let skin = rune_kit::ButtonSkin::for_variant(kit, rune_kit::ButtonVariant::Submit);
        assert!(skin.sheen.is_none_or(|stops| stops.iter().all(|stop| stop.a == 0.0)), "dark: {dark}");
    }
}

#[test]
fn a_tab_is_one_solid_piece_on_the_window_in_the_colour_its_wash_makes_there() {
    let theme = Theme::ore();
    for (dark, contrast) in
        [false, true].into_iter().flat_map(|dark| [(dark, Contrast::Standard), (dark, Contrast::Increased)])
    {
        let scheme = theme.scheme(dark, contrast);
        let (tabs, c) = (&scheme.tabs.c, &scheme.kit.c);
        for (solid, wash) in [(tabs.hover, c.hover), (tabs.pressed, c.pressed)] {
            assert_eq!(solid.a, 1.0, "nothing shows through it, dark: {dark}, {contrast:?}");
            assert_eq!(solid, rune_kit::over(wash, c.bg_deep));
        }
        assert_ne!(tabs.hover, tabs.pressed, "the open tab stands out from one under the pointer");
    }
}
