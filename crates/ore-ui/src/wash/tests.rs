use rune::{Env, Pick, Runtime};

use super::*;
use crate::Theme;

const WIDTH: f32 = 400.0;

/// A surface with a button at its top and the wash laid over it, along its top edge.
fn surface(theme: &Theme, cx: &mut Cx<Theme>) -> El {
    let scheme = theme.scheme(cx.system_dark(), Contrast::of(cx));
    el().key("surface")
        .size(WIDTH, 300.0)
        .child(el().key("button").size(80.0, 32.0).on_press(|_: &mut Theme| {}))
        .children(view(scheme, cx).map(|wash| wash.pin(Some(0.0), Some(0.0), Some(0.0), None)))
}

fn window(settings: impl FnOnce(&mut Runtime<Theme>)) -> Runtime<Theme> {
    let mut rt = Runtime::new(Theme::ore(), surface, (WIDTH, 300.0), Env::default());
    settings(&mut rt);
    rt.frame(0.0);
    rt
}

#[test]
fn the_wash_lies_along_the_top_of_the_surface_as_wide_as_it_and_as_deep_as_the_wash_reaches() {
    let rt = window(|_| {});

    let (rect, _) = rt.presented("wash").expect("the wash is drawn");
    assert_eq!(rect, [0.0, 0.0, WIDTH, DEPTH]);
    assert_eq!(DEPTH, 160.0, "on the 8 pt grid, as deep as the original's");
}

#[test]
fn what_lies_under_the_wash_still_takes_presses() {
    let rt = window(|_| {});

    let under = rt.element_at_with(40.0, 16.0, Pick::new().interactive(true)).expect("something takes the press");
    assert_eq!(under.key(), Some("button"));
}

#[test]
fn under_reduce_transparency_the_surface_is_plain() {
    let rt = window(|rt| rt.set_system_reduced_transparency(true));

    assert!(rt.presented("wash").is_none());
}

#[test]
fn under_increase_contrast_the_surface_is_plain() {
    let rt = window(|rt| rt.set_system_increased_contrast(true));

    assert!(rt.presented("wash").is_none());
}

#[test]
fn the_wash_is_warm_at_the_left_and_cool_at_the_right_and_lets_the_page_show_through_in_either_appearance() {
    let theme = Theme::ore();
    for dark in [false, true] {
        let [left, right] = theme.scheme(dark, Contrast::Standard).wash;
        assert!(left.r > left.b && right.b > right.r, "dark: {dark}");
        assert!(left.a < 1.0 && right.a < 1.0, "dark: {dark}");
    }
}
