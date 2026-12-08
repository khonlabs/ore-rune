use rune::accesskit::Action;
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, ScrollSpec, col, text};

use super::*;
use crate::Theme;

/// The split's width, and beside it, at the window's edge, what it must not draw over.
const WIDTH: f32 = 1000.0;
const BESIDE: f32 = 100.0;
const HEIGHT: f32 = 400.0;
/// What is left for the two panes beside the divider's line.
const ROOM: f32 = WIDTH - LINE;
const ROW: f32 = 40.0;

/// A list beside, while one is open, the detail of one of its rows, and past them something else
/// in the window. A click on a row opens the detail, and another closes it.
struct Browser {
    theme: Theme,
    ratio: f32,
    open: bool,
}

fn view(s: &Browser, cx: &mut Cx<Browser>) -> El {
    let k = &s.theme.scheme(cx.system_dark(), crate::Contrast::of(cx)).kit;
    let rows = (0..40).map(|i| {
        let row = el().key(format!("row-{i}")).w_full().h(ROW).child(text(format!("Row {i}")));
        row.on_press(|s: &mut Browser| s.open = !s.open)
    });
    let list = col().key("list").scroll(ScrollSpec::default()).children(rows);
    let detail = s.open.then(|| el().key("detail"));
    let split = DetailSplit::new("browser", s.ratio, list, detail)
        .min_widths(200.0, 300.0)
        .label("Resize list")
        .on_change(|s: &mut Browser, ratio| s.ratio = ratio)
        .build(k);
    // Before the split in the tree, so that anything of the split drawn past its edge would lie over it.
    let beside = el().key("beside").w(BESIDE).pin(None, Some(0.0), Some(0.0), Some(0.0));
    el().w_full().h_full().child(beside).child(el().w(WIDTH).h_full().child(split))
}

fn window(open: bool) -> Runtime<Browser> {
    let browser = Browser { theme: Theme::ore(), ratio: 0.4, open };
    let mut rt = Runtime::new(browser, view, (WIDTH + BESIDE, HEIGHT), Env::default());
    rt.frame(0.0);
    // The split reads its width as it was last laid out.
    rt.frame(1.0 / 60.0);
    rt
}

/// Opens or closes the detail, as choosing a row or leaving it does, and lets it land.
fn set_open(rt: &mut Runtime<Browser>, open: bool) {
    rt.update(|s, _| s.open = open);
    rest(rt);
}

/// Clicks a row, as a person opens or closes the detail, and lets the motion that starts run a
/// few frames, short of landing.
fn click_row(rt: &mut Runtime<Browser>) {
    rt.click("row-1");
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

fn rest(rt: &mut Runtime<Browser>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Whether `a` and `b` are the same length once laid out, which places edges on a fine grid.
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

fn rect(rt: &Runtime<Browser>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn")).0
}

/// The divider's grip: where it is, and its middle.
fn grip(rt: &Runtime<Browser>) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, "browser-divider");
    (x + w / 2.0, y + h / 2.0)
}

/// Drags the divider `dx` points along, without letting go.
fn drag_by(rt: &mut Runtime<Browser>, dx: f32) {
    let (x, y) = grip(rt);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    for step in 1..=4 {
        rt.pointer_move(x + dx * step as f32 / 4.0, y);
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn alone_the_pane_takes_the_whole_width_and_nothing_divides_it() {
    let rt = window(false);

    assert_eq!(rect(&rt, "list")[2], WIDTH);
    assert!(rt.presented("browser-divider").is_none());
    assert_eq!(rect(&rt, "split-line")[2], 0.0);
    assert_eq!(rect(&rt, "split-detail")[2], 0.0);
}

#[test]
fn with_a_detail_the_two_share_the_width_at_the_ratio_beside_a_line() {
    let rt = window(true);

    let list = rect(&rt, "list");
    let line = rect(&rt, "split-line");
    let detail = rect(&rt, "detail");
    assert!(near(list[2], ROOM * 0.4), "{list:?}");
    assert!(near(line[0], list[2]) && near(line[2], LINE), "{line:?}");
    assert!(near(detail[0], list[2] + LINE) && near(detail[2], ROOM * 0.6), "{detail:?}");
    assert!(near(grip(&rt).0, line[0] + LINE / 2.0), "the grip centred on the line");
}

/// Asserts that the pane's edge, the line and the detail's slot are where each other end.
fn moves_as_one(rt: &Runtime<Browser>) {
    let (pane, line, slot) = (rect(rt, "split-pane"), rect(rt, "split-line"), rect(rt, "split-detail"));
    assert!(near(line[0], pane[0] + pane[2]), "{pane:?} {line:?}");
    assert!(near(slot[0], line[0] + line[2]), "{line:?} {slot:?}");
    assert!(near(slot[0] + slot[2], WIDTH), "{slot:?}");
}

#[test]
fn the_detail_comes_in_whole_on_the_edge_as_the_pane_narrows() {
    let mut rt = window(false);

    click_row(&mut rt);
    let edge = rect(&rt, "split-line")[0];
    assert!(edge > ROOM * 0.4 + 1.0 && edge < WIDTH - 1.0, "on its way: {edge}");
    moves_as_one(&rt);
    let (detail, opacity) = rt.presented("detail").expect("the detail is drawn");
    assert!(near(detail[0], edge + LINE), "carried in on the edge: {detail:?}");
    assert!(near(detail[2], ROOM * 0.6), "as wide as it will rest: {detail:?}");
    assert_eq!(opacity, 1.0, "whole, never fading in over the list");
    let past = rt.element_at(WIDTH + BESIDE / 2.0, HEIGHT / 2.0);
    assert_eq!(past.as_ref().and_then(|picked| picked.key()), Some("beside"), "nothing of it past the split");

    rest(&mut rt);
    moves_as_one(&rt);
    assert!(near(rect(&rt, "list")[2], ROOM * 0.4));
}

#[test]
fn the_detail_rides_the_edge_out_whole_as_the_pane_widens() {
    let mut rt = window(true);

    click_row(&mut rt);
    let edge = rect(&rt, "split-line")[0];
    assert!(edge > ROOM * 0.4 + 1.0 && edge < WIDTH - 1.0, "on its way: {edge}");
    moves_as_one(&rt);
    let slot = rect(&rt, "split-detail");
    let (detail, opacity) = rt.presented("detail").expect("still drawn, on its way out");
    assert!(near(detail[0], slot[0]), "carried out on the edge: {detail:?} {slot:?}");
    assert!(near(detail[2], ROOM * 0.6), "as wide as it was: {detail:?}");
    assert_eq!(opacity, 1.0, "whole, never fading over the list");

    rest(&mut rt);
    assert!(rt.presented("detail").is_none(), "gone once the edge has carried it out");
    assert_eq!(rect(&rt, "list")[2], WIDTH);
    assert_eq!(rect(&rt, "split-detail")[2], 0.0);
}

#[test]
fn the_pane_keeps_its_scroll_as_the_detail_comes_and_goes() {
    let mut rt = window(false);
    rt.wheel(WIDTH / 2.0, HEIGHT / 2.0, -10.0 * ROW);
    rest(&mut rt);
    let scrolled = rect(&rt, "row-12")[1];
    assert!(scrolled < 12.0 * ROW, "scrolled down: {scrolled}");

    set_open(&mut rt, true);
    assert_eq!(rect(&rt, "row-12")[1], scrolled, "where it was as the detail came in");
    set_open(&mut rt, false);
    assert_eq!(rect(&rt, "row-12")[1], scrolled, "and as it left");
}

#[test]
fn dragging_the_divider_shares_the_width_anew_no_narrower_than_either_may_be() {
    let mut rt = window(true);

    let before = rect(&rt, "list")[2];
    drag_by(&mut rt, 100.0);
    let (x, y) = grip(&rt);
    rt.pointer_up(x, y);
    rest(&mut rt);
    assert!(near(rect(&rt, "list")[2], before + 100.0), "as far as the pointer went");

    drag_by(&mut rt, -WIDTH);
    let (x, y) = grip(&rt);
    rt.pointer_up(x, y);
    rest(&mut rt);
    assert!(near(rect(&rt, "list")[2], 200.0), "the list no narrower than its least");

    drag_by(&mut rt, WIDTH);
    let (x, y) = grip(&rt);
    rt.pointer_up(x, y);
    rest(&mut rt);
    assert!(near(rect(&rt, "detail")[2], 300.0), "the detail no narrower than its least");
}

#[test]
fn escape_puts_back_the_divider_a_drag_moved() {
    let mut rt = window(true);

    drag_by(&mut rt, 120.0);
    assert!(rt.state.ratio > 0.4, "it follows the pointer");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rest(&mut rt);
    assert_eq!(rt.state.ratio, 0.4);
}

#[test]
fn assistive_technology_reads_the_divider_and_steps_it() {
    let mut rt = window(true);

    assert!(rt.accessibility_action("browser-divider", Action::Increment, None));
    rest(&mut rt);
    assert!((rt.state.ratio - (0.4 + STEP)).abs() < 1e-6, "{}", rt.state.ratio);

    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("Resize list"), "{tree}");
}

#[test]
fn a_ratio_outside_what_the_width_allows_is_drawn_within_it() {
    let mut rt = window(true);
    rt.update(|s, _| s.ratio = 0.05);
    rest(&mut rt);
    assert!(near(rect(&rt, "list")[2], 200.0));
}

#[test]
fn the_shares_keep_each_pane_its_least_and_split_the_room_between_them_when_it_cant_hold_both() {
    let share = |room| Share { room, min: [200.0, 300.0] };

    assert_eq!(share(Some(1000.0)).bounds(), (0.2, 0.7));
    assert_eq!(share(Some(400.0)).bounds(), (0.4, 0.4), "in proportion to their least");
    assert_eq!(share(None).bounds(), (0.0, 1.0), "anything, before the first layout");
    assert_eq!(share(Some(1000.0)).clamp(0.1), 0.2);
    assert_eq!(share(Some(1000.0)).clamp(f32::NAN), 0.2);
}
