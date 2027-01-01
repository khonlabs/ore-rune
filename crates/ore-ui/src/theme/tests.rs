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
        assert!(
            theme.scheme(false, contrast, PaneStyle::Separate).kit.popover_escape
                && theme.scheme(true, contrast, PaneStyle::Separate).kit.popover_escape
        );
    }
}

#[test]
fn more_contrast_brings_muted_words_and_edges_closer_to_the_ink() {
    let theme = Theme::ore();
    for dark in [false, true] {
        let (standard, increased) = (
            theme.scheme(dark, Contrast::Standard, PaneStyle::Separate),
            theme.scheme(dark, Contrast::Increased, PaneStyle::Separate),
        );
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
        let c = &Theme::ore().scheme(dark, Contrast::Standard, PaneStyle::Separate).kit.c.clone();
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
        let scheme = Theme::ore().scheme(dark, contrast, PaneStyle::Separate).clone();
        let (pane, drawer) = (&scheme.kit.c, &scheme.shell);
        assert_ne!(drawer.c.bg_deep, pane.bg_base, "dark: {dark}");
        assert_ne!(drawer.c.bg_deep, pane.bg_deep, "nor the window, as it is beside the panes");
        let edge = drawer.elevation.floating.iter().find(|layer| layer.blur == 0.0).expect("an edge");
        assert_eq!(edge.color, pane.border_base);
        let cast: Vec<_> = drawer.elevation.floating.iter().filter(|layer| layer.blur > 0.0).collect();
        assert_eq!(cast, [&crate::surface::lift(dark)], "and the one soft shadow of what floats");
    }
}

#[test]
fn ores_own_signal_is_ember() {
    let theme = Theme::ore();
    assert_eq!(theme.accent(), Accent::Ore);
    for contrast in [Contrast::Standard, Contrast::Increased] {
        assert_eq!(theme.scheme(false, contrast, PaneStyle::Separate).signal, srgb(0xE8501C));
        assert_eq!(theme.scheme(true, contrast, PaneStyle::Separate).signal, srgb(0xFF6B3D));
    }
}

#[test]
fn a_control_that_is_on_is_in_ink_so_that_ember_says_only_what_is_worth_noticing() {
    let theme = Theme::ore();
    for contrast in [Contrast::Standard, Contrast::Increased] {
        for dark in [false, true] {
            let scheme = theme.scheme(dark, contrast, PaneStyle::Separate);
            let c = &scheme.kit.c;
            assert_eq!(c.bg_accent, c.text_base, "dark: {dark}, {contrast:?}");
            assert_eq!(c.knob_on, c.bg_base, "what lies on it is the page's, and seen");
            assert_ne!(c.bg_accent, scheme.signal);
        }
    }
}

#[test]
fn a_switch_that_is_off_is_seen_and_never_as_bright_as_one_that_is_on() {
    for theme in [Theme::ore(), Theme::new(Accent::Chosen(SystemAccent::new(srgb(0x953D96), srgb(0xA550A7))))] {
        let light = theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit.c;
        assert_eq!(light.knob, Color::WHITE, "over a fill far lighter than ink");
        let dark = theme.scheme(true, Contrast::Standard, PaneStyle::Separate).kit.c;
        assert_eq!(dark.knob, dark.text_muted, "white would be as bright as the fill of one that is on");
        assert_ne!(dark.knob, dark.layer_04, "and it stands out from its own fill");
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
            let scheme = theme.scheme(is_dark, contrast, PaneStyle::Separate);
            assert_eq!(scheme.signal, color, "the signal, dark: {is_dark}, {contrast:?}");
            assert_eq!(scheme.kit.c.bg_accent, color, "and rune-kit's accent with it");
            assert_eq!(scheme.kit.c.text_accent, color);
            assert_eq!(scheme.kit.c.knob_on, Color::WHITE, "as every other app's switches have it");
        }
    }
    let ore = Theme::ore();
    assert_eq!(
        theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit.c.bg_base,
        ore.scheme(false, Contrast::Standard, PaneStyle::Separate).kit.c.bg_base
    );
    assert_eq!(
        theme.scheme(true, Contrast::Standard, PaneStyle::Separate).kit.c.bg_deep,
        ore.scheme(true, Contrast::Standard, PaneStyle::Separate).kit.c.bg_deep,
        "the page and the window stay"
    );
}

#[test]
fn messages_are_drawn_on_the_page_their_colours_were_chosen_for_in_either_appearance() {
    let theme = Theme::ore();
    for contrast in [Contrast::Standard, Contrast::Increased] {
        let light = theme.scheme(false, contrast, PaneStyle::Separate);
        let dark = theme.scheme(true, contrast, PaneStyle::Separate);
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
fn a_control_has_a_controls_corner_a_glyphs_button_a_badges_and_a_field_a_cards() {
    let theme = Theme::ore();
    let kit = &theme.scheme(true, Contrast::Standard, PaneStyle::Separate).kit;
    let (metrics, r) = (&kit.metrics, kit.radius);
    let (buttons, icons) = (metrics.button.expect("set"), metrics.icon_button.expect("set"));
    for size in
        [ControlSize::Mini, ControlSize::Small, ControlSize::Regular, ControlSize::Large, ControlSize::ExtraLarge]
    {
        let (button, glyph) = (buttons.get(size), icons.get(size));
        assert_eq!(button.radius, r.sm.min(button.height / 2.0), "{size:?}");
        assert_eq!(glyph.radius, r.xs.min(glyph.size / 2.0), "{size:?}");
    }
    assert_eq!(metrics.field.expect("set").radius, r.md);
    assert_eq!(metrics.tab_strip.expect("set").radius, r.sm);
    let segmented = metrics.segmented.expect("set");
    assert_eq!(segmented.radius - segmented.inset, r.sm - SEGMENT_INSET, "the chosen segment a step in");
    assert!((8.0..=10.0).contains(&r.sm) && r.xs == 6.0 && (12.0..=16.0).contains(&r.md));
}

#[test]
fn states_and_edges_are_a_faint_wash_and_one_thin_line_of_the_ink() {
    let theme = Theme::ore();
    for dark in [false, true] {
        let kit = &theme.scheme(dark, Contrast::Standard, PaneStyle::Separate).kit;
        let c = &kit.c;
        assert_eq!(c.hover, kit.alpha(c.text_base, HOVER), "dark: {dark}");
        assert_eq!(c.pressed, kit.alpha(c.text_base, PRESSED));
        assert_eq!(c.border_muted, kit.alpha(c.text_base, EDGE_MUTED));
        assert_eq!(c.border_base, kit.alpha(c.text_base, EDGE));
        assert_eq!(c.border_focus, c.text_muted, "focus is a light outline, not a colour");
        let cast = [&kit.elevation.floating, &kit.elevation.overlay, &kit.elevation.raised, &kit.elevation.md];
        for layer in cast.into_iter().flatten().filter(|layer| layer.blur > 0.0 && !layer.inset) {
            assert_eq!(*layer, crate::surface::lift(dark), "no shadow but the soft one");
        }
    }
}

#[test]
fn a_name_takes_the_same_tint_however_it_is_cased_and_names_spread_over_the_tints() {
    let theme = Theme::ore();
    let scheme = theme.scheme(true, Contrast::Standard, PaneStyle::Separate);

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
fn files_of_a_kind_people_know_by_a_colour_take_one_tint_whichever_program_made_them() {
    let theme = Theme::ore();
    let scheme = theme.scheme(true, Contrast::Standard, PaneStyle::Separate);
    for alike in [&["xlsx", "XLS", "csv", "numbers"][..], &["jpg", "png", "heic"], &["docx", "pages"], &["zip", "gz"]] {
        for extension in alike {
            assert_eq!(scheme.tint_of_kind(extension), scheme.tint_of_kind(alike[0]), "{extension}");
        }
    }
    let apart = ["pdf", "pptx", "xlsx", "docx", "zip", "png", "mp4"];
    for (n, one) in apart.iter().enumerate() {
        for other in &apart[n + 1..] {
            assert_ne!(scheme.tint_of_kind(one), scheme.tint_of_kind(other), "{one} beside {other}");
        }
    }
    assert_eq!(scheme.tint_of_kind("PSD"), scheme.tint_of("psd"), "any other is told apart as a name is");
}

#[test]
fn a_solid_button_is_one_flat_colour_from_its_head_to_its_foot() {
    let theme = Theme::ore();
    for dark in [false, true] {
        let kit = &theme.scheme(dark, Contrast::Standard, PaneStyle::Separate).kit;
        let skin = rune_kit::ButtonSkin::for_variant(kit, rune_kit::ButtonVariant::Submit);
        assert!(skin.sheen.is_none_or(|stops| stops.iter().all(|stop| stop.a == 0.0)), "dark: {dark}");
    }
}

#[test]
fn a_tab_is_one_solid_piece_on_the_window_the_open_one_lighter_than_it() {
    let theme = Theme::ore();
    for (dark, contrast) in
        [false, true].into_iter().flat_map(|dark| [(dark, Contrast::Standard), (dark, Contrast::Increased)])
    {
        let scheme = theme.scheme(dark, contrast, PaneStyle::Separate);
        let (tabs, c) = (&scheme.tabs.c, &scheme.kit.c);
        assert_eq!(tabs.hover, rune_kit::over(c.hover, c.bg_deep), "dark: {dark}, {contrast:?}");
        for solid in [tabs.hover, tabs.pressed] {
            assert_eq!(solid.a, 1.0, "nothing shows through it, dark: {dark}, {contrast:?}");
        }
        assert!(tabs.pressed.luminance() > c.bg_deep.luminance(), "the open tab is lighter than the window");
        assert_ne!(tabs.hover, tabs.pressed, "the open tab stands out from one under the pointer");
    }
}

#[test]
fn joined_panes_keep_every_colour_and_lie_on_the_page_parted_by_a_hairline() {
    let theme = Theme::ore();
    let every = [false, true].map(|dark| [Contrast::Standard, Contrast::Increased].map(|contrast| (dark, contrast)));
    for (dark, contrast) in every.into_iter().flatten() {
        let separate = theme.scheme(dark, contrast, PaneStyle::Separate);
        let joined = theme.scheme(dark, contrast, PaneStyle::Joined);
        assert_eq!((separate.panes, joined.panes), (PaneStyle::Separate, PaneStyle::Joined));
        let colours = |scheme: &Scheme| {
            let c = &scheme.kit.c;
            [c.bg_deep, c.bg_base, c.layer_01, c.layer_02, c.text_base, c.text_muted, c.border_muted, c.bg_accent]
        };
        assert_eq!(colours(separate), colours(joined), "the same colours either way: dark {dark}, {contrast:?}");
        assert_eq!(separate.signal, joined.signal);
        assert_eq!(separate.ground(), separate.kit.c.bg_deep, "set apart, the window shows round the panes");
        assert_eq!(joined.ground(), joined.kit.c.bg_base, "joined, the window is the page they are made of");
        assert_eq!(separate.shell.c.border_muted, Color::TRANSPARENT, "panes set apart bring their own edge");
        assert_eq!(joined.shell.c.border_muted, crate::surface::hairline(&joined.kit), "one line where two meet");
        assert_eq!(joined.shell.c.bg_deep, separate.shell.c.bg_deep, "the sidebar comes in over them alike");
        for scheme in [separate, joined] {
            let tabs = &scheme.tabs.c;
            assert_ne!(tabs.pressed, scheme.ground(), "the open tab stands off the window: dark {dark}, {contrast:?}");
            assert_eq!(tabs.hover, rune_kit::over(scheme.kit.c.hover, scheme.ground()));
        }
    }
}
