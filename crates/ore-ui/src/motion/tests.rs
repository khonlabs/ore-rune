use rune::{Cx, ElementInfo, Env, Runtime, el};

use super::*;

/// A frame stepping through numbered pages, the next coming in from `from`.
struct Pages {
    shown: u32,
    from: Option<Edge>,
}

fn view(pages: &Pages, _: &mut Cx<Pages>) -> El {
    let page = el().key(format!("page-{}", pages.shown)).w_full().h_full().transition(step_in(pages.from));
    stepping(el().key("frame").w(400.0).h(300.0)).child(page)
}

fn window() -> Runtime<Pages> {
    let mut rt = Runtime::new(Pages { shown: 1, from: Some(Edge::Top) }, view, (400.0, 300.0), Env::default());
    rt.frame(0.0);
    rt
}

/// Steps on to page 2, coming in from `from`, and draws the first frames of that.
fn step(rt: &mut Runtime<Pages>, from: Option<Edge>) {
    rt.update(|pages, _| *pages = Pages { shown: 2, from });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

/// Page `n`, while it is drawn and not on its way out.
fn page(rt: &Runtime<Pages>, n: u32) -> Option<ElementInfo> {
    let key = format!("page-{n}");
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key.as_str()) && !element.exiting)
}

#[test]
fn a_page_from_below_comes_up_a_step_and_fades_in_as_the_one_it_replaces_goes_at_once() {
    let mut rt = window();
    step(&mut rt, Some(Edge::Bottom));

    let next = page(&rt, 2).expect("the next page is drawn");
    let below = next.rect[1] - next.target[1];
    assert!(below > 0.0 && below < STEP, "it comes up from under where it rests: {below}");
    assert!(next.opacity < 1.0, "it fades in: {}", next.opacity);
    let gone = rt.elements().into_iter().all(|element| element.key.as_deref() != Some("page-1"));
    assert!(gone, "the page it replaces goes at once");

    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let rested = page(&rt, 2).expect("the next page rests");
    assert_eq!((rested.rect[1], rested.opacity), (rested.target[1], 1.0));
}

#[test]
fn a_page_from_above_comes_down() {
    let mut rt = window();
    step(&mut rt, Some(Edge::Top));

    let next = page(&rt, 2).expect("the next page is drawn");
    let above = next.target[1] - next.rect[1];
    assert!(above > 0.0 && above < STEP, "it comes down from over where it rests: {above}");
}

#[test]
fn a_page_in_place_shows_whole_at_once() {
    let mut rt = window();
    step(&mut rt, None);

    let next = page(&rt, 2).expect("the next page is drawn");
    assert_eq!((next.rect[1], next.opacity), (next.target[1], 1.0));
}

#[test]
fn under_reduce_motion_a_page_only_fades_in() {
    let mut rt = window();
    rt.set_system_reduced_motion(true);
    step(&mut rt, Some(Edge::Bottom));

    let next = page(&rt, 2).expect("the next page is drawn");
    assert_eq!(next.rect[1], next.target[1], "it doesn't move");
    assert!(next.opacity < 1.0, "it fades in: {}", next.opacity);
}

#[test]
fn what_the_pointer_comes_to_lights_softly_and_goes_out_softly() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        let shown = el().key("shown").size(20.0, 20.0).group_opacity(0.0, 1.0);
        hovering(el().w_full().h_full().child(el().key("row").size(100.0, 40.0).hover_group_pointer().child(shown)))
    }
    let mut rt = Runtime::new((), view, (400.0, 300.0), Env::default());
    rt.frame(0.0);
    let opacity = |rt: &Runtime<()>| rt.presented("shown").expect("it is laid out").1;
    let halfway = |rt: &mut Runtime<()>, to: (f32, f32), rests: f32| {
        rt.pointer_move(to.0, to.1);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        let on_its_way = opacity(rt);
        assert!(on_its_way > 0.0 && on_its_way < 1.0, "{on_its_way} on its way to {rests}");
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        assert!((opacity(rt) - rests).abs() < 0.01, "{} rests at {rests}", opacity(rt));
    };
    halfway(&mut rt, (50.0, 20.0), 1.0);
    halfway(&mut rt, (300.0, 200.0), 0.0);
}
