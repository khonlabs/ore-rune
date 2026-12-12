use rune::accesskit::Action;
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, ScrollSpec, col, text};

use super::*;

/// The split's width, and beside it, at the window's edge, what it must not draw over.
const WIDTH: f32 = 1000.0;
const BESIDE: f32 = 100.0;
const HEIGHT: f32 = 400.0;
const ROW: f32 = 40.0;

/// A list beside the detail of what is chosen in it, and past them something else in the window.
struct Browser {
    ratio: f32,
    /// Whether the list stands without its detail.
    alone: bool,
}

fn view(s: &Browser, _: &mut Cx<Browser>) -> El {
    let rows = (0..40).map(|i| el().key(format!("row-{i}")).w_full().h(ROW).child(text(format!("Row {i}"))));
    let list = col().key("list").scroll(ScrollSpec::default()).children(rows);
    let split = if s.alone {
        DetailSplit::alone("browser", list)
    } else {
        DetailSplit::new("browser", s.ratio, list, el().key("detail"))
            .min_widths(200.0, 300.0)
            .label("Resize list")
            .on_change(|s: &mut Browser, ratio| s.ratio = ratio)
            .build()
    };
    // Before the split in the tree, so that anything of the split drawn past its edge would lie over it.
    let beside = el().key("beside").w(BESIDE).pin(None, Some(0.0), Some(0.0), Some(0.0));
    el().w_full().h_full().child(beside).child(el().w(WIDTH).h_full().child(split))
}

fn window() -> Runtime<Browser> {
    let mut rt = Runtime::new(Browser { ratio: 0.4, alone: false }, view, (WIDTH + BESIDE, HEIGHT), Env::default());
    rt.frame(0.0);
    // The split reads its width as it was last laid out.
    rt.frame(1.0 / 60.0);
    rt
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
fn the_two_share_the_width_at_the_ratio_and_meet_under_the_grip() {
    let rt = window();

    let list = rect(&rt, "list");
    let detail = rect(&rt, "detail");
    assert!(near(list[2], WIDTH * 0.4), "{list:?}");
    assert!(near(detail[0], list[2]) && near(detail[2], WIDTH * 0.6), "{detail:?}");
    assert!(near(grip(&rt).0, list[2]), "the grip centred where they meet");
    let past = rt.element_at(WIDTH + BESIDE / 2.0, HEIGHT / 2.0);
    assert_eq!(past.as_ref().and_then(|picked| picked.key()), Some("beside"), "nothing of it past the split");
}

#[test]
fn dragging_the_divider_shares_the_width_anew_no_narrower_than_either_may_be() {
    let mut rt = window();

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
    let mut rt = window();

    drag_by(&mut rt, 120.0);
    assert!(rt.state.ratio > 0.4, "it follows the pointer");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rest(&mut rt);
    assert_eq!(rt.state.ratio, 0.4);
}

#[test]
fn assistive_technology_reads_the_divider_and_steps_it() {
    let mut rt = window();

    assert!(rt.accessibility_action("browser-divider", Action::Increment, None));
    rest(&mut rt);
    assert!((rt.state.ratio - (0.4 + STEP)).abs() < 1e-6, "{}", rt.state.ratio);

    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("Resize list"), "{tree}");
}

#[test]
fn the_pane_alone_has_the_whole_width_and_stays_where_it_was_scrolled_to() {
    let mut rt = window();
    rt.wheel(WIDTH * 0.2, HEIGHT / 2.0, 3.0 * ROW);
    rest(&mut rt);
    let scrolled = rect(&rt, "row-5")[1];

    rt.update(|s, _| s.alone = true);
    rest(&mut rt);
    assert!(near(rect(&rt, "list")[2], WIDTH), "{:?}", rect(&rt, "list"));
    assert!(rt.presented("detail").is_none() && rt.presented("browser-divider").is_none());
    assert!(near(rect(&rt, "row-5")[1], scrolled), "the list as it was scrolled");

    rt.update(|s, _| s.alone = false);
    rest(&mut rt);
    assert!(near(rect(&rt, "list")[2], WIDTH * 0.4) && near(rect(&rt, "row-5")[1], scrolled));
}

#[test]
fn a_ratio_outside_what_the_width_allows_is_drawn_within_it() {
    let mut rt = window();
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
