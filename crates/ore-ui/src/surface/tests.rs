use rune::{Color, Cx, Env, Runtime, col, el};

use super::*;
use crate::{Contrast, Theme};

const BAR: f32 = 5.0 * space::GRID;

fn surfaces(theme: &Theme, cx: &mut Cx<Theme>) -> El {
    let k = &theme.scheme(cx.system_dark(), Contrast::of(cx), PaneStyle::Separate).kit;
    col().padding(space::MD).gap(space::MD).child(card(k, el().size(120.0, 80.0)).key("card")).child(
        glass(
            k,
            el().w(120.0).child(el().key("button").size(40.0, BAR).on_press(|_: &mut Theme| {})),
            BAR,
            k.radius.md,
        )
        .key("glass"),
    )
}

#[test]
fn glass_is_as_tall_as_asked_and_what_is_on_it_takes_presses() {
    let mut rt = Runtime::new(Theme::ore(), surfaces, (200.0, 300.0), Env::default());
    rt.frame(0.0);

    let (rect, _) = rt.presented("glass").expect("the glass is drawn");
    assert_eq!(rect[3], BAR);
    let (button, _) = rt.presented("button").expect("its button is drawn");
    let at = rt.element_at(button[0] + 4.0, button[1] + 4.0).expect("something is there");
    assert_eq!(at.key(), Some("button"));
}

#[test]
fn each_surface_is_a_step_lighter_than_the_page_in_the_dark_and_a_step_darker_in_the_light() {
    let theme = Theme::ore();
    for dark in [true, false] {
        let c = &theme.scheme(dark, Contrast::Standard, PaneStyle::Separate).kit.c;
        let steps = [c.bg_deep, c.bg_base, c.layer_01, c.layer_02, c.layer_03].map(|color| color.luminance());
        if dark {
            assert!(steps.is_sorted_by(|a, b| a < b), "window, page, card, control, raised: {steps:?}");
        } else {
            assert!(steps[1..].is_sorted_by(|a, b| a > b), "page, card, control, raised: {steps:?}");
            assert!(steps[0] < steps[1], "the page stands lighter than the window around it");
        }
    }
}

#[test]
fn a_field_a_page_is_for_is_the_lightest_thing_on_it() {
    fn both(theme: &Theme, cx: &mut Cx<Theme>) -> El {
        let k = &theme.scheme(cx.system_dark(), Contrast::Standard, PaneStyle::Separate).kit;
        let sized = || el().size(120.0, 80.0);
        col().gap(space::MD).child(card(k, sized().key("card"))).child(raised(k, sized().key("raised")))
    }
    for system_dark in [true, false] {
        let mut rt = Runtime::new(Theme::ore(), both, (200.0, 300.0), Env { system_dark, scale: 1.0 });
        rt.frame(0.0);
        let fill = |key: &str| {
            let element = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key));
            element.and_then(|element| element.effective_fill).expect("it is filled").luminance()
        };
        assert!(fill("raised") > fill("card"), "dark: {system_dark}");
    }
}

#[test]
fn words_on_glass_read_over_anything_it_floats_over() {
    let contrast = |ink: Color, on: Color| {
        let [darker, lighter] = {
            let mut both = [ink.luminance(), on.luminance()];
            both.sort_by(f32::total_cmp);
            both
        };
        (lighter + 0.05) / (darker + 0.05)
    };
    for dark in [true, false] {
        let c = &Theme::ore().scheme(dark, Contrast::Standard, PaneStyle::Separate).kit.c.clone();
        for behind in [Color::WHITE, Color::BLACK] {
            let glass = rune_kit::over(c.layer_02.alpha(GLASS_FILL), behind);
            let reads = contrast(c.text_muted, glass);
            assert!(reads >= 4.5, "dark: {dark}, over {behind:?}: {reads}");
        }
    }
}

#[test]
fn a_card_stands_off_its_page_as_far_in_the_light_as_in_the_dark() {
    let step = |dark: bool| {
        let c = &Theme::ore().scheme(dark, Contrast::Standard, PaneStyle::Separate).kit.c.clone();
        let (card, page) = (c.layer_01.luminance() + 0.05, c.bg_base.luminance() + 0.05);
        (card / page).max(page / card)
    };
    assert!(step(true) > 1.08 && step(false) > 1.08, "dark {}, light {}", step(true), step(false));
}

#[test]
fn what_lies_in_a_pane_or_a_dialog_shares_its_centre_of_rounding() {
    let kit = &Theme::ore().scheme(true, Contrast::Standard, PaneStyle::Separate).kit.clone();
    let dialog = kit.metrics.dialog.expect("Ore sets its own");
    assert_eq!(kit.radius.lg - space::SM, kit.radius.md, "a card in a pane");
    assert_eq!(dialog.radius - dialog.padding, kit.radius.md, "a card in a dialog");
}

#[test]
fn a_pane_is_filled_with_the_opaque_page_colour() {
    fn built(theme: &Theme, cx: &mut Cx<Theme>) -> El {
        let k = &theme.scheme(cx.system_dark(), Contrast::Standard, PaneStyle::Separate).kit;
        pane(k, el().size(120.0, 80.0)).key("pane")
    }
    let theme = Theme::ore();
    for system_dark in [true, false] {
        let k = &theme.scheme(system_dark, Contrast::Standard, PaneStyle::Separate).kit;
        let mut rt = Runtime::new(Theme::ore(), built, (200.0, 200.0), Env { system_dark, scale: 1.0 });
        rt.frame(0.0);
        let fill = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("pane"))
            .and_then(|element| element.effective_fill)
            .expect("the pane is filled");
        assert_eq!(fill, k.c.bg_base, "dark: {system_dark}");
        assert_eq!(fill.a, 1.0, "dark: {system_dark}");
    }
}

#[test]
fn a_pane_style_reads_back_by_its_name_and_by_nothing_else() {
    for style in PaneStyle::ALL {
        assert_eq!(PaneStyle::named(style.name()), Some(style));
    }
    assert_eq!(PaneStyle::named("Joined"), None);
    assert_eq!(PaneStyle::named("flat"), None);
    assert_eq!(PaneStyle::default(), PaneStyle::Separate);
}

#[test]
fn joined_panes_meet_at_a_hairline_with_nothing_of_the_window_round_them() {
    let k = &Theme::ore().scheme(true, Contrast::Standard, PaneStyle::Joined).kit.clone();
    for style in PaneStyle::ALL {
        assert_eq!(style.gap(), style.seam(k).width(), "{style:?}: the room spared is the seam drawn");
    }
    assert_eq!(PaneStyle::Joined.seam(k), Seam::Line(hairline(k)));
    assert_eq!((PaneStyle::Joined.gap(), PaneStyle::Joined.margin()), (LINE, 0.0));
    assert_eq!(PaneStyle::Separate.seam(k), Seam::Gap);
    assert_eq!(PaneStyle::Separate.margin(), space::SM, "set apart, the window shows round them as between them");
}
