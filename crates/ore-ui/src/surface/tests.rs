use rune::{Cx, Env, Runtime, col, el};

use super::*;
use crate::{Contrast, Theme};

const BAR: f32 = 5.0 * space::GRID;

fn surfaces(theme: &Theme, cx: &mut Cx<Theme>) -> El {
    let k = &theme.scheme(cx.system_dark(), Contrast::of(cx)).kit;
    col().padding(space::MD).gap(space::MD).child(card(k, el().size(120.0, 80.0)).key("card")).child(
        glass(k, el().w(120.0).child(el().key("button").size(40.0, BAR).on_press(|_: &mut Theme| {})), BAR)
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
        let c = &theme.scheme(dark, Contrast::Standard).kit.c;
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
fn the_window_is_as_deep_as_a_well_in_the_light_and_in_the_dark() {
    fn stood(theme: &Theme, cx: &mut Cx<Theme>) -> El {
        let k = &theme.scheme(cx.system_dark(), Contrast::of(cx)).kit;
        window(k, col().key("window").size(100.0, 100.0)).child(well(k, el().key("well").size(40.0, 40.0)))
    }
    for system_dark in [true, false] {
        let mut rt = Runtime::new(Theme::ore(), stood, (200.0, 200.0), Env { system_dark, scale: 1.0 });
        rt.frame(0.0);
        let fill = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap().fill;
        let deep = Theme::ore().scheme(system_dark, Contrast::Standard).kit.c.bg_deep;
        assert_eq!((fill("window"), fill("well")), (deep, deep), "dark: {system_dark}");
    }
}

#[test]
fn a_wells_corners_follow_the_pages_a_step_inside_them() {
    let theme = Theme::ore();
    let k = &theme.scheme(true, Contrast::Standard).kit;

    // Concentric: the page's radius less how far in the well lies is the next radius down.
    assert_eq!(k.radius.lg - WELL_INSET, k.radius.md);
    assert_eq!(WELL_INSET % space::GRID, 0.0);
}

#[test]
fn a_dock_is_a_capsule_as_wide_as_its_places_need_and_as_tall_as_they_stand() {
    fn docked(theme: &Theme, cx: &mut Cx<Theme>) -> El {
        let k = &theme.scheme(cx.system_dark(), Contrast::of(cx)).kit;
        let place = |key: &'static str| el().key(key).size(36.0, 36.0);
        col().padding(space::MD).child(dock(k, col().child(place("first")).child(place("second"))).key("dock"))
    }
    let mut rt = Runtime::new(Theme::ore(), docked, (200.0, 300.0), Env::default());
    rt.frame(0.0);

    let (rect, _) = rt.presented("dock").expect("the dock is drawn");
    assert_eq!(rect[2], DOCK);
    assert_eq!(rect[3], 2.0 * 36.0 + space::XS + 2.0 * space::XS, "its places, the gap between them, its ends");
    let (first, _) = rt.presented("first").expect("its first place");
    assert!((first[0] + first[2] / 2.0 - (rect[0] + rect[2] / 2.0)).abs() < 0.5, "in its middle");
    assert_eq!(DOCK % space::GRID, 0.0);
}
