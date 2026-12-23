use rune::{Cx, Env, Runtime};
use rune_kit::SegmentedControl;

use super::*;
use crate::{Contrast, PaneStyle, Theme};

const LABELS: [&str; 3] = ["Day", "Week", "Schedule"];

/// Tabs named [`LABELS`], as wide as [`segments_width`] says.
fn tabs(theme: &Theme, cx: &mut Cx<Theme>) -> El {
    let k = &theme.scheme(cx.system_dark(), Contrast::Standard, PaneStyle::Separate).kit;
    row().child(SegmentedControl::new(&LABELS, Some(0)).width(Some(segments_width(k, &LABELS))).build(k).key("tabs"))
}

#[test]
fn tabs_as_wide_as_their_labels_need_show_each_label_whole_each_tab_as_wide_as_its_own() {
    let mut rt = Runtime::new(Theme::ore(), tabs, (600.0, 100.0), Env::default());
    rt.frame(0.0);
    let theme = Theme::ore();
    let k = &theme.scheme(false, Contrast::Standard, PaneStyle::Separate).kit;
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
    let k = &theme.scheme(cx.system_dark(), Contrast::Standard, PaneStyle::Separate).kit;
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
    let k = &theme.scheme(cx.system_dark(), Contrast::Standard, PaneStyle::Separate).kit;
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

#[test]
fn what_a_dialog_says_wraps_within_it() {
    const WIDTH: f32 = 300.0;
    fn dialog(theme: &Theme, cx: &mut Cx<Theme>) -> El {
        let k = &theme.scheme(cx.system_dark(), Contrast::Standard, PaneStyle::Separate).kit;
        let says = "“Last chance: 11.11 sale ends tonight” will be gone for good. This can’t be undone.";
        row().child(col().w(WIDTH).child(dialog_text(k, says).key("says")))
    }
    let mut rt = Runtime::new(Theme::ore(), dialog, (600.0, 400.0), Env::default());
    rt.frame(0.0);
    let ([_, _, width, height], _) = rt.presented("says").expect("it is drawn");
    assert!(width <= WIDTH, "{width} wide");
    assert!(height > 40.0, "on more lines than one: {height} tall");
}

#[test]
fn a_dialogs_title_may_break_within_a_word_too_long_for_a_line_and_nowhere_else() {
    for title in ["Remove “Holidays in Thailand”?", "Remove “ปฏิทินวันหยุดของทีมออกแบบและทีมวิศวกรรม”?", ""]
    {
        assert_eq!(dialog_title(title), title);
    }
    let address = "https://calendar.example/holidays/basic.ics";
    let title = dialog_title(&format!("Remove “{address}”?"));
    assert_eq!(title.replace(BREAK, ""), format!("Remove “{address}”?"), "the same words");
    assert!(title.starts_with("Remove “h\u{200b}t\u{200b}t"), "{title:?}");
}
