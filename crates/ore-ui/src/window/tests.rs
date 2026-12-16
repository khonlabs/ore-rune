use rune::{Cx, Env, Runtime};

use super::*;
use crate::Theme;

fn shown(theme: &Theme, cx: &mut Cx<Theme>) -> El {
    let scheme = theme.scheme(cx.system_dark(), Contrast::of(cx));
    let content = el().key("content").w_full().h_full();
    window(scheme, Backdrop::of(cx), content)
}

fn drawn(env: Env) -> Runtime<Theme> {
    let mut rt = Runtime::new(Theme::ore(), shown, (400.0, 300.0), env);
    rt.frame(0.0);
    rt
}

#[test]
fn over_a_blurred_desktop_both_fills_let_a_little_through_and_solid_neither_does() {
    let theme = Theme::ore();
    for dark in [false, true] {
        let scheme = theme.scheme(dark, Contrast::Standard);
        let (blurred, solid) = (scheme.ground(Backdrop::Blurred), scheme.ground(Backdrop::Solid));
        assert!((0.6..1.0).contains(&blurred.window.a), "mostly the window's own colour: {blurred:?}");
        assert!((0.6..1.0).contains(&blurred.pane.a));
        assert_eq!((solid.window, solid.pane), (scheme.kit.c.bg_deep, scheme.kit.c.bg_base));
    }
}

/// How far `ink` stands out from `on`, as WCAG counts it.
fn contrast(ink: Color, on: Color) -> f32 {
    let (ink, on) = (ink.luminance(), on.luminance());
    (ink.max(on) + 0.05) / (ink.min(on) + 0.05)
}

/// What `blur` may put behind a window, dark or light: its dimmest, its brightest, and each of those
/// in one channel and not the others, as a vivid desktop has it.
fn behind(blur: Blur, dark: bool) -> impl Iterator<Item = Color> {
    let [dimmest, brightest] = blur.span[usize::from(dark)].map(srgb_decode);
    let either = move |bright: bool| if bright { brightest } else { dimmest };
    (0..8).map(move |mix| Color { r: either(mix & 1 != 0), g: either(mix & 2 != 0), b: either(mix & 4 != 0), a: 1.0 })
}

#[test]
fn words_keep_their_contrast_whatever_lies_behind_the_window() {
    let theme = Theme::ore();
    for (blur, dark) in [MAC, BARE].into_iter().flat_map(|blur| [(blur, false), (blur, true)]) {
        let c = &theme.scheme(dark, Contrast::Standard).kit.c;
        let ground = blur.ground(c.bg_deep, c.bg_base, dark);
        for behind in behind(blur, dark) {
            let window = rune_kit::over(ground.window, behind);
            let pane = rune_kit::over(ground.pane, window);
            // The sidebar, the top bar and a pane alone lie on the window itself.
            for (surface, on, [base, muted, faint]) in
                [("window", window, [7.0, 4.5, 3.0]), ("pane", pane, [7.0, 4.5, 4.2])]
            {
                for (ink, color, least) in
                    [("base", c.text_base, base), ("muted", c.text_muted, muted), ("faint", c.text_faint, faint)]
                {
                    let reads = contrast(color, on);
                    assert!(reads >= least, "{ink} on the {surface}, dark: {dark}, {blur:?} at {behind:?}: {reads}");
                }
            }
        }
    }
}

#[test]
fn over_a_macs_material_the_window_and_its_panes_come_to_their_own_colours() {
    let theme = Theme::ore();
    for dark in [false, true] {
        let c = &theme.scheme(dark, Contrast::Standard).kit.c;
        let ground = MAC.ground(c.bg_deep, c.bg_base, dark);
        let window = rune_kit::over(ground.window, MAC.middle(dark));
        let pane = rune_kit::over(ground.pane, window);
        let off = |shown: Color, meant: Color| (srgb_encode(shown.g) - srgb_encode(meant.g)).abs() * 255.0;
        assert!(off(window, c.bg_deep) <= 4.0, "dark: {dark}: {}", off(window, c.bg_deep));
        assert!(off(pane, c.bg_base) <= 5.0, "dark: {dark}: {}", off(pane, c.bg_base));
        assert!(off(pane, window) >= 8.0, "a pane lifts off the window, dark: {dark}: {}", off(pane, window));
    }
}

#[test]
fn the_window_lies_under_its_content_and_takes_no_presses_from_it() {
    let rt = drawn(Env::default());

    assert_eq!(rt.element_at(200.0, 150.0).and_then(|at| at.key().map(str::to_owned)).as_deref(), Some("content"));
    assert_eq!(rt.presented("window-ground").expect("drawn").0, [0.0, 0.0, 400.0, 300.0]);
}

#[cfg(target_os = "macos")]
#[test]
fn a_person_who_asked_for_less_transparency_gets_a_solid_window() {
    let mut rt = drawn(Env::default());
    assert!(rt.presented("window-material").is_some());

    rt.set_system_reduced_transparency(true);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("window-material").is_none());
}
