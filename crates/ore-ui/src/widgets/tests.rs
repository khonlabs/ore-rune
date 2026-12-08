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
