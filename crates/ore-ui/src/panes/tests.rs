use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, row};

use super::*;

const WIDTH: f32 = 1000.0;
const HEIGHT: f32 = 300.0;

/// A row of panes and what the person did to it.
struct Desk {
    /// Whose panes they are.
    set: &'static str,
    /// Whether what comes next comes beside the panes there are.
    joined: bool,
    /// What lies between every two.
    seam: Seam,
    panes: Vec<(&'static str, f32)>,
    carry: Carry,
    /// Whether a dialog lies over the row, as Settings does over the window.
    covered: bool,
}

fn view(s: &Desk, _: &mut Cx<Desk>) -> El {
    let specs = s.panes.iter().map(|(key, share)| Spec {
        key: (*key).to_owned(),
        share: *share,
        least: 200.0,
        joined: s.joined,
    });
    let panes = Panes::new("desk", s.set, specs.collect(), s.seam);
    let contents = s.panes.iter().enumerate().map(|(index, (key, _))| {
        let handle = el().key(format!("grip-{key}")).size(20.0, 20.0);
        let grip = panes.grip(
            index,
            handle,
            |s: &mut Desk| &mut s.carry,
            |s: &mut Desk, from, to| {
                let moved = s.panes.remove(from);
                s.panes.insert(to, moved);
            },
        );
        row().key(format!("content-{key}")).child(grip)
    });
    let contents = contents.collect();
    let row = panes.build(s.carry, contents, rune::Color::WHITE, |s: &mut Desk, shares| {
        s.panes.iter_mut().zip(shares).for_each(|((_, kept), share)| *kept = *share);
    });
    if !s.covered {
        return row;
    }
    let dialog = el()
        .key("dialog")
        .fill(rune::Color::WHITE)
        .on_drag(|_: &mut Desk, _: &mut Drag, tx: &mut Tx| tx.live_only())
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    el().w_full().h_full().child(row).child(dialog)
}

fn window(panes: &[(&'static str, f32)]) -> Runtime<Desk> {
    window_with(Seam::Gap, panes)
}

fn window_with(seam: Seam, panes: &[(&'static str, f32)]) -> Runtime<Desk> {
    let desk =
        Desk { set: "panes", joined: true, seam, panes: panes.to_vec(), carry: Carry::default(), covered: false };
    let mut rt = Runtime::new(desk, view, (WIDTH, HEIGHT), Env::default());
    rt.frame(0.0);
    // The row reads its width as it was last laid out.
    rest(&mut rt);
    rt
}

fn rest(rt: &mut Runtime<Desk>) {
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn rect(rt: &Runtime<Desk>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn")).0
}

/// Whether `a` and `b` are the same length once laid out, which places edges on a fine grid.
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

fn press_and_drag(rt: &mut Runtime<Desk>, key: &str, dx: f32) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, key);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    for step in 1..=4 {
        rt.pointer_move(x + dx * step as f32 / 4.0, y);
        rt.frame(1.0 / 60.0);
    }
    (x + dx, y)
}

fn drag(rt: &mut Runtime<Desk>, key: &str, dx: f32) {
    let (x, y) = press_and_drag(rt, key, dx);
    rt.pointer_up(x, y);
    rest(rt);
}

fn order(rt: &Runtime<Desk>) -> Vec<&'static str> {
    rt.state.panes.iter().map(|(key, _)| *key).collect()
}

#[test]
fn panes_of_one_surface_share_the_width_with_a_line_between_that_drags_as_a_gap_does() {
    let mut rt = window_with(Seam::Line(rune::Color::WHITE), &[("list", 1.0), ("page", 1.0)]);

    let (list, page) = (rect(&rt, "list"), rect(&rt, "page"));
    assert!(near(list[2], (WIDTH - LINE) / 2.0) && near(page[0], list[2] + LINE), "{list:?} then {page:?}");
    let seam = rect(&rt, "desk-divider-0");
    assert!(near(seam[2], GRAB) && near(seam[0] + seam[2] / 2.0, list[2] + LINE / 2.0), "over the line: {seam:?}");

    drag(&mut rt, "desk-divider-0", 60.0);
    let (list, page) = (rect(&rt, "list"), rect(&rt, "page"));
    assert!(near(list[2], (WIDTH - LINE) / 2.0 + 60.0) && near(page[0], list[2] + LINE), "{list:?} then {page:?}");
}

#[test]
fn a_line_between_panes_lies_under_a_dialog_over_the_row() {
    let mut rt = window_with(Seam::Line(rune::Color::WHITE), &[("list", 1.0), ("page", 1.0)]);
    rt.update(|desk, _| desk.covered = true);
    rest(&mut rt);
    let before = rect(&rt, "list")[2];

    drag(&mut rt, "desk-divider-0", 60.0);

    assert!(near(rect(&rt, "list")[2], before), "the dialog takes the pointer, not the line under it");
}

#[test]
fn panes_share_the_width_with_a_gap_between_every_two() {
    let rt = window(&[("list", 1.0), ("page", 2.0), ("chat", 1.0)]);

    let room = WIDTH - 2.0 * GAP;
    let (list, page, chat) = (rect(&rt, "list"), rect(&rt, "page"), rect(&rt, "chat"));
    assert!(near(list[2], room / 4.0) && near(page[2], room / 2.0) && near(chat[2], room / 4.0));
    assert!(near(page[0], list[2] + GAP) && near(chat[0] + chat[2], WIDTH));
}

#[test]
fn a_pane_alone_fills_the_row() {
    let rt = window(&[("page", 0.3)]);

    assert!(near(rect(&rt, "page")[2], WIDTH));
    assert!(rt.presented("desk-divider-0").is_none(), "nothing to share it with");
}

#[test]
fn a_pane_asking_less_than_its_least_gets_it_from_the_others() {
    let rt = window(&[("list", 0.02), ("page", 0.49), ("chat", 0.49)]);

    assert!(near(rect(&rt, "list")[2], 200.0));
    assert!(near(rect(&rt, "page")[2], rect(&rt, "chat")[2]), "which share the rest as they asked to");
}

#[test]
fn dragging_a_gap_moves_width_between_the_two_panes_it_parts_alone() {
    let mut rt = window(&[("list", 1.0), ("page", 1.0), ("chat", 1.0)]);
    let before = ["list", "page", "chat"].map(|key| rect(&rt, key)[2]);

    drag(&mut rt, "desk-divider-0", 60.0);

    let after = ["list", "page", "chat"].map(|key| rect(&rt, key)[2]);
    assert!(near(after[0], before[0] + 60.0), "{before:?} {after:?}");
    assert!(near(after[1], before[1] - 60.0) && near(after[2], before[2]));

    drag(&mut rt, "desk-divider-0", WIDTH);
    assert!(near(rect(&rt, "page")[2], 200.0), "no narrower than it may be");
}

#[test]
fn escape_puts_back_the_gap_a_drag_moved() {
    let mut rt = window(&[("list", 0.5), ("page", 0.5)]);
    let before = rect(&rt, "list")[2];

    press_and_drag(&mut rt, "desk-divider-0", 80.0);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rest(&mut rt);

    assert!(near(rect(&rt, "list")[2], before));
}

#[test]
fn a_pane_carried_past_a_neighbours_middle_takes_its_place() {
    let mut rt = window(&[("list", 1.0), ("page", 1.0), ("chat", 1.0)]);

    press_and_drag(&mut rt, "grip-list", 100.0);
    assert_eq!(rt.state.carry, Carry::Carried { from: 0, by: 100.0, over: 0 }, "not far enough to pass it");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rest(&mut rt);
    assert_eq!((order(&rt), rt.state.carry), (vec!["list", "page", "chat"], Carry::Resting));

    drag(&mut rt, "grip-list", 360.0);
    assert_eq!(order(&rt), ["page", "list", "chat"]);
    assert_eq!(rt.state.carry, Carry::Resting);

    drag(&mut rt, "grip-chat", -WIDTH);
    assert_eq!(order(&rt), ["chat", "page", "list"]);
}

#[test]
fn a_pane_carried_back_over_where_it_lay_stays() {
    let lane = Lane::new(
        &["a", "b"].map(|key| Spec { key: key.to_owned(), share: 1.0, least: 0.0, joined: false }),
        Some(400.0),
        GAP,
    );

    assert_eq!((lane.over(0, 0.0), lane.over(0, 209.0), lane.over(1, -209.0)), (0, 1, 0));
    assert_eq!((lane.over(1, 80.0), lane.over(0, -80.0)), (1, 0), "nothing lies past the row's ends");
}

#[test]
fn a_row_too_narrow_for_every_least_is_shared_in_proportion_to_them() {
    let specs = [("a", 300.0), ("b", 100.0)];
    let specs = specs.map(|(key, least)| Spec { key: key.to_owned(), share: 1.0, least, joined: false });
    let lane = Lane::new(&specs, Some(200.0), GAP);

    assert_eq!(lane.shares, [0.75, 0.25]);
    assert_eq!(lane.bounds(0), (0.75, 0.75), "nothing to drag");
}

/// Every frame from a change until the row rests: where each of `keys` is drawn, left and right.
fn until_rest(rt: &mut Runtime<Desk>, keys: &[&str], mut each: impl FnMut(&[Option<(f32, f32)>])) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
        let drawn = keys.iter().map(|key| rt.presented(key).map(|([x, _, w, _], _)| (x, x + w)));
        each(&drawn.collect::<Vec<_>>());
    }
}

#[test]
fn a_pane_added_at_the_end_comes_in_with_its_neighbours_edge() {
    let mut rt = window(&[("a", 0.5), ("b", 0.5)]);
    rt.update(|desk, tx| {
        tx.animated();
        desk.panes.push(("c", 0.5));
    });
    let mut moving = 0;
    until_rest(&mut rt, &["b", "c"], |drawn| {
        let [Some((_, before)), Some((after, _))] = drawn else { panic!("both are drawn: {drawn:?}") };
        assert!(after - before > -0.5 && after - before < GAP + 0.5, "they move as one: {before} then {after}");
        moving += u32::from((WIDTH - before).abs() > 1.0 && after - before < GAP - 0.5);
    });
    assert!(moving > 3, "it comes in over several frames: {moving}");
    let [x, _, w, _] = rect(&rt, "c");
    assert!(near(x + w, WIDTH), "it rests at the row's end: {x} {w}");
}

#[test]
fn the_line_between_panes_comes_and_goes_with_the_pane_it_leads() {
    let mut rt = window_with(Seam::Line(rune::Color::WHITE), &[("list", 1.0)]);
    assert!(rt.find("list-line").is_none(), "one alone has none");
    let meets = |rt: &mut Runtime<Desk>| {
        let mut moving = 0;
        until_rest(rt, &["page-line", "page"], |drawn| {
            if let [Some((_, line)), Some((page, _))] = drawn {
                assert!(near(*line, *page), "the line ends where the page begins: {line} then {page}");
                moving += u32::from(page + 1.0 < WIDTH && *page > WIDTH / 2.0 + 1.0);
            }
        });
        assert!(moving > 3, "over several frames: {moving}");
    };

    rt.update(|desk, tx| {
        tx.animated();
        desk.panes.push(("page", 1.0));
    });
    meets(&mut rt);
    rt.update(|desk, tx| {
        tx.animated();
        desk.panes.pop();
    });
    meets(&mut rt);
    assert!(rt.presented("page-line").is_none());
}

#[test]
fn a_pane_closed_at_the_end_never_lies_over_its_neighbour() {
    let mut rt = window(&[("a", 0.5), ("b", 0.5)]);
    rt.update(|desk, tx| {
        tx.animated();
        desk.panes.pop();
    });
    until_rest(&mut rt, &["a", "b"], |drawn| {
        if let [Some((_, before)), Some((after, _))] = drawn {
            assert!(before - after < 0.5, "{before} lies over {after}");
        }
    });
    assert!(near(rect(&rt, "a")[2], WIDTH) && rt.presented("b").is_none());
}

#[test]
fn the_panes_of_another_set_are_there_at_once() {
    let mut rt = window(&[("a", 0.5), ("b", 0.5)]);
    rt.update(|desk, tx| {
        tx.animated();
        (desk.set, desk.joined) = ("another", false);
        desk.panes = vec![("c", 0.5), ("d", 0.5)];
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("a").is_none_or(|(_, opacity)| opacity < 0.01), "the last set is gone");
    let (at, opacity) = rt.presented("d").expect("the new one is there");
    assert!(near(at[0] + at[2], WIDTH) && opacity > 0.99, "{at:?} {opacity}");
}

#[test]
fn the_panes_a_carried_one_passes_step_aside_rather_than_jump() {
    let mut rt = window(&[("a", 0.5), ("b", 0.5)]);
    let before = rect(&rt, "b")[0];
    press_and_drag(&mut rt, "grip-a", 600.0);
    let aside = rt.presented("b").expect("the one passed is drawn").0[0];
    assert!(aside > 1.0 && aside <= before, "it is on its way: {before} to {aside}");
    rest(&mut rt);
    assert!(near(rt.presented("b").expect("it is drawn").0[0], 0.0), "it lies where the carried one did");
}
