use rune::{Cx, Env, Runtime};
use rune_kit::SegmentedControl;

use super::*;
use crate::{Contrast, Theme};

const LABELS: [&str; 3] = ["Day", "Week", "Schedule"];

/// Tabs named [`LABELS`], as wide as [`segments_width`] says.
fn tabs(theme: &Theme, cx: &mut Cx<Theme>) -> El {
    let k = &theme.scheme(cx.system_dark(), Contrast::Standard).kit;
    row().child(SegmentedControl::new(&LABELS, Some(0)).width(Some(segments_width(k, &LABELS))).build(k).key("tabs"))
}

#[test]
fn tabs_as_wide_as_their_labels_need_show_each_label_whole_each_tab_as_wide_as_its_own() {
    let mut rt = Runtime::new(Theme::ore(), tabs, (600.0, 100.0), Env::default());
    rt.frame(0.0);
    let theme = Theme::ore();
    let k = &theme.scheme(false, Contrast::Standard).kit;
    let padding = segmented(k).padding_x;

    for (i, label) in LABELS.iter().enumerate() {
        let (rect, _) = rt.presented(&format!("tabs/segment{i}")).expect("each tab is drawn");
        let needs = rune::text::measure(label, &[], k.ty.ui, None).0 + 2.0 * padding;
        assert!((rect[2] - needs).abs() < 0.5, "{label}: {} wide, needs {needs}", rect[2]);
    }
    let (tabs, _) = rt.presented("tabs").expect("the tabs are drawn");
    assert!((tabs[2] - segments_width(k, &LABELS)).abs() < 0.5);
}

/// An [`ellipsis_toggle`] keyed "more", shown or not as the state says; pressing it turns it.
fn more(shown: &bool, cx: &mut Cx<bool>) -> El {
    let theme = Theme::ore();
    let k = &theme.scheme(cx.system_dark(), Contrast::Standard).kit;
    row().child(ellipsis_toggle(k, "more", "Trimmed Content", *shown, |shown: &mut bool| *shown = !*shown))
}

#[test]
fn an_ellipsis_toggle_shows_and_hides_what_was_left_out_and_says_which_it_does() {
    let mut rt = Runtime::new(false, more, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    let found = |rt: &Runtime<bool>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("more")).unwrap();
    assert_eq!(found(&rt).role, "button");
    assert_eq!(found(&rt).label.as_deref(), Some("Show Trimmed Content"));
    assert_eq!(found(&rt).expanded, Some(false));

    rt.click("more");
    rt.frame(1.0);
    assert!(rt.state);
    assert_eq!(found(&rt).label.as_deref(), Some("Hide Trimmed Content"));
    assert_eq!(found(&rt).expanded, Some(true));
}

/// A [`working_button`] keyed "refresh", working while the state says so.
fn refresh(working: &bool, cx: &mut Cx<bool>) -> El {
    let theme = Theme::ore();
    let k = &theme.scheme(cx.system_dark(), Contrast::Standard).kit;
    row().child(working_button(k, &icons::REFRESH, *working).label("Refresh").build(k).key("refresh"))
}

/// How opaque the part of the button keyed `part` is drawn: 0 while it isn't.
fn opacity(rt: &Runtime<bool>, part: &str) -> f32 {
    rt.presented(&format!("refresh/{part}")).map_or(0.0, |(_, opacity)| opacity)
}

/// Runs the clock `seconds` on, a frame at a time, `each` frame looked at as it is drawn.
fn run(rt: &mut Runtime<bool>, seconds: f32, mut each: impl FnMut(&Runtime<bool>)) {
    for _ in 0..(seconds * 60.0).round() as usize {
        rt.frame(1.0 / 60.0);
        each(rt);
    }
}

#[test]
fn a_working_buttons_loader_takes_its_glyphs_place_once_the_work_has_gone_on_a_while() {
    let mut rt = Runtime::new(false, refresh, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    assert_eq!((opacity(&rt, "glyph"), opacity(&rt, "loader")), (1.0, 0.0), "at rest, the glyph");

    rt.update(|working, _| *working = true);
    run(&mut rt, CHECK_SHOWS_AFTER - 0.1, |rt| {
        assert_eq!((opacity(rt, "glyph"), opacity(rt, "loader")), (1.0, 0.0), "the glyph holds its place a while");
    });
    run(&mut rt, 1.0, |_| {});
    assert!(opacity(&rt, "loader") > 0.99, "then the loader takes it: {}", opacity(&rt, "loader"));
    assert_eq!(opacity(&rt, "glyph"), 0.0);

    rt.update(|working, _| *working = false);
    run(&mut rt, 1.0, |_| {});
    assert!(opacity(&rt, "glyph") > 0.99, "the glyph is back as the work ends: {}", opacity(&rt, "glyph"));
    assert_eq!(opacity(&rt, "loader"), 0.0);
}

#[test]
fn work_that_ends_soon_never_takes_a_working_buttons_glyph_away() {
    let mut rt = Runtime::new(false, refresh, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    let as_at_rest = |rt: &Runtime<bool>| {
        assert_eq!((opacity(rt, "glyph"), opacity(rt, "loader")), (1.0, 0.0), "no flash");
    };

    rt.update(|working, _| *working = true);
    run(&mut rt, CHECK_SHOWS_AFTER / 2.0, as_at_rest);
    rt.update(|working, _| *working = false);
    run(&mut rt, 2.0 * CHECK_SHOWS_AFTER, as_at_rest);
}

/// Two places keyed "here" and "there", the first the one the window shows, the second with
/// `waiting` counted at its corner and marked when `waiting` is more than a hundred.
fn places(waiting: &usize, cx: &mut Cx<usize>) -> El {
    let theme = Theme::ore();
    let scheme = theme.scheme(cx.system_dark(), Contrast::Standard);
    let k = &scheme.kit;
    let here = place(&crate::icons::INBOX, "Here", true).build(k).key("here");
    let there =
        place(&crate::icons::FLAG, "There", false).on_press(|waiting: &mut usize| *waiting = 0).build(k).key("there");
    row()
        .padding(space::MD)
        .gap(space::MD)
        .child(here)
        .child(counted(k, scheme.signal, there, *waiting).key("counted"))
        .child(marked(k, el().key("quiet").size(space::LG, space::LG), *waiting > 100).key("marked"))
}

fn says(rt: &Runtime<usize>) -> Vec<String> {
    rt.elements().into_iter().filter(|element| !element.exiting).filter_map(|element| element.text).collect()
}

#[test]
fn the_place_the_window_shows_is_the_one_in_ink_and_each_is_named() {
    let mut rt = Runtime::new(0, places, (300.0, 100.0), Env::default());
    rt.frame(0.0);
    let find = |key: &str| rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key)).unwrap();

    let (here, there) = (find("here"), find("there"));
    assert!(here.fill.a > 0.5 && there.fill.a < 0.5, "one filled, the other a bare glyph");
    assert_eq!((here.label.as_deref(), there.label.as_deref()), (Some("Here"), Some("There")));
    assert_eq!(here.rect[2], here.rect[3], "round");
    assert!(here.rect[2] <= crate::surface::DOCK - 2.0 * space::XS, "a dock holds it with glass to spare");
}

#[test]
fn a_count_stands_at_a_controls_corner_only_while_something_waits_and_tops_out() {
    let mut rt = Runtime::new(0, places, (300.0, 100.0), Env::default());
    rt.frame(0.0);
    assert!(says(&rt).is_empty(), "nothing waits, nothing is counted");

    rt.update(|waiting, _| *waiting = 7);
    rt.frame(1.0 / 60.0);
    assert_eq!(says(&rt), ["7"]);
    let (there, _) = rt.presented("there").expect("the place");
    let count = rt.elements().into_iter().find(|element| element.text.as_deref() == Some("7")).unwrap().rect;
    assert!(count[0] > there[0] + there[2] / 2.0 && count[1] < there[1] + there[3] / 2.0, "at its top corner");

    rt.update(|waiting, _| *waiting = 250);
    rt.frame(1.0 / 60.0);
    assert_eq!(says(&rt), ["99+"]);
}

#[test]
fn a_counted_control_still_takes_its_press_and_a_mark_shows_only_while_asked() {
    let mut rt = Runtime::new(250, places, (300.0, 100.0), Env::default());
    rt.frame(0.0);
    let children = |rt: &Runtime<usize>, key: &str| {
        let elements = rt.elements();
        let holder = elements.iter().position(|element| element.key.as_deref() == Some(key)).unwrap();
        elements.iter().filter(|element| element.parent == Some(holder) && !element.exiting).count()
    };
    assert_eq!(children(&rt, "marked"), 2, "the control and its dot");

    rt.click("there");
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);

    assert_eq!(rt.state, 0, "the count never covers the press");
    assert_eq!(children(&rt, "marked"), 1, "the control alone");
}
