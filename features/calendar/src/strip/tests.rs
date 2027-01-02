use jiff::civil::{Date, Weekday, date};
use rune::{GesturePhase, Runtime, WheelEvent};

use super::*;
use crate::header::{go_to_today, show_day, turn_page};
use crate::tests::{Host, element, host, notch, painted, settle, window};
use crate::{Browsing, Kind, Weeks};

/// A frame, as a screen that shows sixty a second draws them.
const FRAME: f64 = 1.0 / 60.0;

fn show_month(rt: &mut Runtime<Host>) {
    rt.update(|host, _| {
        host.half.browsing_mut().show(Kind::Month);
    });
}

/// The month, opened from the week as the person opens it.
fn month() -> Runtime<Host> {
    let mut rt = window(host(Kind::Week));
    show_month(&mut rt);
    settle(&mut rt);
    rt
}

/// The week at the top of the month, by its number, and how far it is scrolled past.
fn at(rt: &Runtime<Host>) -> f32 {
    rt.state.half.seen.top_week.at()
}

fn page(rt: &Runtime<Host>) -> (String, Date) {
    let page = rt.state.half.browsing().page();
    (page.title(), page.first())
}

/// How far below the top of the weeks the one of `monday` is drawn.
fn below_top(rt: &Runtime<Host>, monday: Date) -> f32 {
    element(rt, &format!("week-{monday}")).rect[1] - element(rt, "month-weeks").rect[1]
}

/// How tall a week is.
fn height(rt: &Runtime<Host>) -> f32 {
    let (_, first) = page(rt);
    element(rt, &format!("week-{first}")).rect[3]
}

/// Two fingers moving over the weeks on a trackpad, `points` on.
fn pan(points: f32) -> WheelEvent {
    let mut pan = WheelEvent::new(0.0, -points);
    (pan.x, pan.y, pan.precise) = (700.0, 400.0, true);
    pan
}

/// Turns a mouse's wheel over the weeks `ticks`, positive moving them down.
fn turn(rt: &mut Runtime<Host>, ticks: f32) {
    rt.wheel_event(notch(700.0, 400.0, ticks));
}

/// Where the weeks are after each of `frames` frames.
fn play(rt: &mut Runtime<Host>, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|_| {
            rt.frame(FRAME);
            at(rt)
        })
        .collect()
}

/// Whether `ats` goes one way, never back, and never more than `most` rows in a frame.
fn goes_on(ats: &[f32], most: f32) -> bool {
    let down = ats[ats.len() - 1] >= ats[0];
    ats.windows(2).all(|pair| {
        let step = if down { pair[1] - pair[0] } else { pair[0] - pair[1] };
        (-0.001..=most).contains(&step)
    })
}

#[test]
fn the_rows_open_on_the_page_in_the_first_frame() {
    let mut rt = window(host(Kind::Week));
    show_month(&mut rt);
    rt.frame(FRAME);
    assert_eq!(below_top(&rt, date(2026, 11, 30)), 0.0);
    assert_eq!(page(&rt), ("December 2026".to_owned(), date(2026, 11, 30)));
}

#[test]
fn a_notch_of_the_wheel_eases_to_the_next_row_and_rests_on_it() {
    let mut rt = month();
    let from = at(&rt);
    for (notch, to) in [(-1.0, from + 1.0), (-1.0, from + 2.0), (1.0, from + 1.0)] {
        turn(&mut rt, notch);
        let ats = play(&mut rt, 30);
        assert!(goes_on(&ats, 0.25), "in small steps: {ats:?}");
        assert_eq!(ats[29], to);
    }
    assert_eq!(below_top(&rt, date(2026, 12, 7)), 0.0);
}

#[test]
fn turns_of_the_wheel_add_up_to_the_next_row_past_them_and_one_from_rest_is_a_row_however_little() {
    let still = Mover::default();
    let (little, to) = still.turned(10.0, 0.05);
    assert_eq!((little, to), (Mover::Wheel { aim: 10.05, down: true }, 11));
    let (more, to) = little.turned(10.3, 0.5);
    assert_eq!((more, to), (Mover::Wheel { aim: 10.55, down: true }, 11), "on its way there already");
    let (_, to) = more.turned(10.6, 2.0);
    assert_eq!(to, 13);
    // The other way: from the row it was going to.
    assert_eq!(more.turned(10.6, -0.05).1, 10);
    assert_eq!(still.turned(10.0, -1.0), (Mover::Wheel { aim: 9.0, down: false }, 9), "as far as it was turned");
    assert_eq!(Mover::Page.turned(10.4, 0.1).1, 11, "in place of the page's glide, from where that got");
}

#[test]
fn notches_one_after_another_scroll_on_without_a_stop() {
    let mut rt = month();
    let from = at(&rt);
    let mut ats = vec![from];
    for _ in 0..8 {
        turn(&mut rt, -1.0);
        ats.extend(play(&mut rt, 4));
    }
    ats.extend(play(&mut rt, 30));
    assert!(goes_on(&ats, 1.0), "{ats:?}");
    let turned = (8.0 * 100.0 / height(&rt)).ceil();
    assert_eq!(ats[ats.len() - 1], from + turned, "as far as the wheel was turned, to a whole row");
}

#[test]
fn a_trackpad_moves_the_rows_with_the_fingers_and_they_rest_on_a_whole_one() {
    let mut rt = month();
    let from = at(&rt);
    rt.wheel_began();
    let mut pan = pan(0.35 * height(&rt));
    pan.phase = GesturePhase::Began;
    rt.wheel_event(pan);
    pan.phase = GesturePhase::Moved;
    for n in 1..=4 {
        rt.frame(FRAME);
        assert!((at(&rt) - from - 0.35 * n as f32).abs() < 0.01, "with the fingers: {}", at(&rt));
        rt.wheel_event(pan);
    }
    rt.wheel_ended();
    let ats = play(&mut rt, 90);
    assert!(goes_on(&ats, 0.36), "{ats:?}");
    assert_eq!(ats[89].fract(), 0.0);
}

#[test]
fn rows_built_already_scroll_as_they_are_drawn() {
    for kind in [Kind::Month, Kind::Year] {
        let mut rt = window(host(Kind::Week));
        rt.update(|host, _| _ = host.half.browsing_mut().show(kind));
        settle(&mut rt);
        rt.wheel_event(pan(2.0));
        rt.frame(FRAME);
        let before = painted(&rt);
        for _ in 0..5 {
            rt.wheel_event(pan(2.0));
            rt.frame(FRAME);
        }
        assert_eq!(painted(&rt), before, "the {kind:?} was drawn again only to move");
    }
}

#[test]
fn a_page_of_the_same_name_follows_the_rows_without_being_built_again() {
    for (kind, key) in [(Kind::Month, "week-2026-12-07"), (Kind::Year, "year-row-2026-05")] {
        let mut rt = window(host(Kind::Week));
        rt.update(|host, _| _ = host.half.browsing_mut().show(kind));
        settle(&mut rt);
        let row = element(&rt, key).rect[3];
        let (opened, _) = page(&rt);
        // Rune builds the window again all the same where it was still for a while, and says what in
        // it was not as it had been.
        for _ in 0..8 {
            rt.wheel_event(pan(row / 2.0));
            rt.frame(0.3);
        }
        assert_ne!(page(&rt).0, opened);
        assert_eq!(rt.live_only_warnings(), [""; 0]);
        rt.check_live_only(false);
        for _ in 0..8 {
            rt.wheel_event(pan(-row / 2.0));
            rt.frame(FRAME);
        }
        settle(&mut rt);
        let (before, was_at) = (rt.stats.rebuilds, rt.state.half.browsing().page().scrolled());
        rt.wheel_event(pan(0.6 * row));
        rt.frame(FRAME);
        assert_eq!((page(&rt).0, rt.stats.rebuilds), (opened, before), "the {kind:?}");
        assert!(rt.state.half.browsing().page().scrolled() > was_at, "the {kind:?} is a row on");
    }
}

#[test]
fn the_rows_go_on_past_those_laid_out_either_way_without_a_jump() {
    let mut rt = month();
    let height = height(&rt);
    let mut before = at(&rt);
    rt.wheel_began();
    for way in [1.0_f32, -1.0] {
        // Four rows a frame, on past two changes of the rows laid out.
        for _ in 0..150 {
            rt.wheel_event(pan(4.0 * way * height));
            rt.frame(FRAME);
            assert!((at(&rt) - before - 4.0 * way).abs() < 0.01, "{before} to {}", at(&rt));
            before = at(&rt);
        }
        // The page is of the week drawn at the top.
        let (_, top) = page(&rt);
        assert!(below_top(&rt, top).abs() < 0.1, "{top}: {}", below_top(&rt, top));
    }
    assert_eq!(page(&rt), ("December 2026".to_owned(), date(2026, 11, 30)), "back where it began");
}

#[test]
fn the_page_glides_in_from_the_side_it_is_on_however_far() {
    let mut rt = month();
    let mut glides = |to: &str, go: &dyn Fn(&mut Host, &mut Tx), down: bool| {
        rt.update(|host, tx| go(host, tx));
        let (title, first) = page(&rt);
        assert_eq!(title, to);
        let ats = play(&mut rt, 60);
        let to = ats[59];
        assert!(goes_on(&ats, 2.0) && (ats[0] < to) == down, "{title}: {ats:?}");
        assert_eq!(page(&rt), (title, first), "the page stays the one gone to");
        assert_eq!(below_top(&rt, first), 0.0);
    };
    let step =
        |steps: i32| move |host: &mut Host, tx: &mut Tx| turn_page(host, |page: &mut Browsing| page.step(steps), tx);
    let show = |day: Date| move |host: &mut Host, tx: &mut Tx| show_day(host, day, tx);
    glides("January 2027", &step(1), true);
    glides("November 2026", &step(-2), false);
    // Past the rows laid out, and back to where others are.
    glides("March 2041", &show(date(2041, 3, 3)), true);
    glides("December 2026", &|host, tx| go_to_today(host, tx), false);
    glides("July 1999", &show(date(1999, 7, 4)), false);
    // The last month of a block, and the first of the next.
    glides("May 2029", &show(date(2029, 5, 20)), true);
    glides("June 2029", &step(1), true);
    glides("May 2029", &step(-1), false);
}

#[test]
fn the_page_glides_to_any_week_however_few_of_them_are_built_yet() {
    for weeks in 1..=14 {
        let mut rt = month();
        let from = at(&rt);
        rt.update(move |host, tx| {
            let (top, middle) = (date(2026, 11, 30), date(2026, 12, 21));
            let on = |day: Date| day.checked_add(jiff::Span::new().weeks(weeks)).unwrap();
            turn_page(host, |page: &mut Browsing| page.scroll_to(on(top), on(middle)), tx);
        });
        let there = page(&rt);
        assert_eq!(play(&mut rt, 60)[59], from + weeks as f32);
        assert_eq!((page(&rt), below_top(&rt, there.1)), (there.clone(), 0.0));
    }
}

#[test]
fn the_wheel_goes_on_past_the_rows_laid_out_without_a_jump_or_a_turn_lost() {
    // A few weeks short of where others are laid out.
    let mut rt = month();
    assert_ne!(laid_out(at(&rt) as i32), laid_out(at(&rt) as i32 + 5));
    for (way, frames) in [(-1.0, 3), (1.0, 3), (-1.0, 40), (1.0, 40)] {
        let (from, height) = (at(&rt), height(&rt));
        let mut ats = vec![from];
        for _ in 0..10 {
            turn(&mut rt, way);
            ats.extend(play(&mut rt, frames));
        }
        ats.extend(play(&mut rt, 40));
        assert!(goes_on(&ats, 1.0), "{way}, {frames}: {ats:?}");
        // One after another they add up; each from rest goes on a row.
        let rows = if frames == 3 { (10.0 * 100.0 / height).ceil() } else { 10.0 };
        assert_eq!(ats[ats.len() - 1], from - way * rows);
    }
}

#[test]
fn a_glide_takes_over_from_a_scroll_and_a_scroll_from_a_glide() {
    let mut rt = month();
    turn(&mut rt, -3.0);
    play(&mut rt, 3);
    rt.update(|host, tx| turn_page(host, |page: &mut Browsing| page.step(1), tx));
    play(&mut rt, 4);
    let (_, first) = page(&rt);
    turn(&mut rt, 1.0);
    let ats = play(&mut rt, 60);
    let rests = page(&rt).1;
    assert!(rests < first, "the wheel took over: {rests}, {ats:?}");
    assert_eq!((ats[59].fract(), below_top(&rt, rests)), (0.0, 0.0));
}

#[test]
fn the_row_at_the_top_stays_there_as_the_window_is_resized() {
    let mut rt = month();
    for _ in 0..3 {
        turn(&mut rt, -1.0);
        play(&mut rt, 30);
    }
    let here = page(&rt);
    for size in [(1440.0, 1000.0), (900.0, 560.0), (1280.0, 800.0)] {
        rt.set_viewport(size, 1.0);
        settle(&mut rt);
        assert_eq!((page(&rt), below_top(&rt, here.1)), (here.clone(), 0.0), "{size:?}");
    }
}

#[test]
fn rows_made_otherwise_open_where_the_page_was() {
    let mut rt = month();
    turn(&mut rt, -1.0);
    play(&mut rt, 30);
    for (first, there) in [(Weekday::Sunday, date(2026, 12, 6)), (Weekday::Sunday, date(2026, 12, 6))] {
        let weeks = Weeks { first, weekends: rt.state.half.browsing().weeks().first != first };
        rt.update(move |host, _| host.half.browsing_mut().set_weeks(weeks));
        rt.frame(FRAME);
        assert_eq!((page(&rt), below_top(&rt, there)), (("December 2026".to_owned(), there), 0.0), "{weeks:?}");
    }
}
