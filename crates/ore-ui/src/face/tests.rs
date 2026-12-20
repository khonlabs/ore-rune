use rune::{Cx, Env, Runtime, col};

use super::*;
use crate::{Contrast, PaneStyle, Theme};

fn faces(theme: &Theme, cx: &mut Cx<Theme>) -> El {
    let scheme = theme.scheme(cx.system_dark(), Contrast::of(cx), PaneStyle::Separate);
    col()
        .padding(space::MD)
        .gap(space::MD)
        .child(Face::new("NC").build(scheme).key("quiet"))
        .child(Face::new("NC").tint(scheme.tints[3]).build(scheme).key("tinted"))
        .child(Face::new("NC").tint(scheme.tints[3]).ringed(true).build(scheme).key("ringed"))
        .child(Face::new("NC").size(LARGE).build(scheme).key("large"))
        .child(
            stack(
                ["first", "second", "third"].map(|key| Face::new("NC").size(SMALL).build(scheme).key(key)),
                SMALL,
                scheme.kit.c.bg_deep,
            )
            .key("stack"),
        )
}

fn window() -> Runtime<Theme> {
    let mut rt = Runtime::new(Theme::ore(), faces, (200.0, 400.0), Env::default());
    rt.frame(0.0);
    rt
}

#[test]
fn a_face_is_a_disc_of_its_size_whatever_it_shows() {
    let rt = window();
    let size = |key: &str| rt.presented(key).map(|(rect, _)| [rect[2], rect[3]]);

    assert_eq!(size("quiet"), Some([SIZE, SIZE]));
    assert_eq!(size("tinted"), Some([SIZE, SIZE]));
    assert_eq!(size("ringed"), Some([SIZE, SIZE]), "a ring stands round the disc without moving what is beside it");
    assert_eq!(size("large"), Some([LARGE, LARGE]));
}

#[test]
fn faces_in_a_stack_each_cover_the_edge_of_the_one_before() {
    let rt = window();
    let rect = |key: &str| rt.presented(key).map(|(rect, _)| rect).unwrap_or_else(|| panic!("{key} shows"));
    let [first, second, third] = ["first", "second", "third"].map(rect);

    assert_eq!([first[2], second[2], third[2]], [SMALL; 3], "each its own size");
    assert_eq!([first[1], second[1]], [second[1], third[1]], "on one line");
    // The next one's edge reaches COVERED of the way into the one before.
    let step = SMALL * (1.0 - COVERED) + EDGE;
    assert!((second[0] - first[0] - step).abs() < 0.01, "{first:?} {second:?}");
    assert!((third[0] - second[0] - step).abs() < 0.01, "{second:?} {third:?}");
    // The edge that sets them apart stands round each: the stack is that much taller than a face.
    let stack = rect("stack");
    assert_eq!(stack[3], SMALL + 2.0 * EDGE);
    assert_eq!(first[0] - stack[0], EDGE, "and starts that far before the first");
}

#[test]
fn faces_sit_on_the_grid() {
    for size in [SMALL, SIZE, LARGE] {
        assert_eq!(size % space::GRID, 0.0);
    }
}

#[test]
fn the_tints_are_told_apart_and_carry_white_initials() {
    let theme = Theme::ore();
    let scheme = theme.scheme(true, Contrast::Standard, PaneStyle::Separate);

    for (i, tint) in scheme.tints.iter().enumerate() {
        assert!(scheme.tints[i + 1..].iter().all(|other| other != tint), "tint {i} is its own");
        // White on the disc reads as large text does (3:1).
        let (ink, ground) = (tint.ink.luminance(), tint.fill.luminance());
        assert!((ink + 0.05) / (ground + 0.05) >= 3.0, "tint {i}");
    }
}
