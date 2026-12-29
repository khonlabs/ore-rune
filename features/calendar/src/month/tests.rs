use jiff::civil::date;
use ore_calendar::calendar::CalendarId;
use ore_calendar::store::EventPage;

use ore_calendar::event::EventId;

use super::*;
use ore_calendar::time::EventTime;
use rune::Runtime;

use crate::tests::{
    Host, OWN, TEAM, at, carry, click, element, host, let_go, meeting, settle, shown, shows, texts, time_of,
    turn_wheel, window,
};

fn event(calendar: CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.to_owned(), instance: None }
}

/// The month of `host`'s December, with Thursday 17th crowded by `count` meetings.
fn crowded(count: usize) -> crate::tests::Host {
    let mut crowded = host(Kind::Month);
    let events = (0..count)
        .map(|n| {
            let start = format!("2026-12-17T{:02}:00:00Z", 8 + n);
            let end = format!("2026-12-17T{:02}:30:00Z", 8 + n);
            meeting(TEAM, &format!("Meeting {n}"), &start, &end)
        })
        .collect();
    crowded.store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    crowded
}

#[test]
fn the_month_fills_the_page_with_six_whole_weeks_under_the_days_of_the_week() {
    let rt = window(host(Kind::Month));
    let [_, top, _, tall] = element(&rt, WEEKS).rect;
    let week = |first: Date| element(&rt, &format!("week-{first}")).rect;
    let (first, last) = (week(date(2026, 11, 30)), week(date(2027, 1, 4)));
    assert_eq!((first[1], last[1] + last[3]), (top, top + tall + LINE), "the last one's line under the page's edge");
    assert!(first[3].fract() == 0.0 && first[1] > element(&rt, "month").rect[1], "{first:?}");
    for name in ["Mon", "Thu", "Sun", "1 Dec", "1 Jan", "30"] {
        assert!(shows(&rt, name), "{name}: {:?}", texts(&rt));
    }
}

#[test]
fn the_wheel_scrolls_on_week_by_week_and_the_page_is_of_the_month_in_the_middle() {
    let mut rt = window(host(Kind::Month));
    let page = |rt: &Runtime<Host>| (rt.state.half.browsing().page().title(), rt.state.half.browsing().page().first());
    // How dark the ground of a day is: none for one of the page's month.
    let ground = |rt: &Runtime<Host>, day: Date| element(rt, &format!("cell-{day}")).fill.a;
    assert!(ground(&rt, date(2027, 1, 1)) > ground(&rt, date(2026, 12, 31)));
    turn_wheel(&mut rt, WEEKS, 1);
    assert_eq!(page(&rt), ("December 2026".to_owned(), date(2026, 12, 7)));
    turn_wheel(&mut rt, WEEKS, 1);
    assert_eq!(page(&rt), ("January 2027".to_owned(), date(2026, 12, 14)));
    settle(&mut rt);
    assert!(ground(&rt, date(2027, 1, 1)) < ground(&rt, date(2026, 12, 31)), "January's days are the page's now");
    assert_eq!(rt.state.half.browsing().month(), date(2027, 1, 1), "and the sidebar's");
    let holiday = EventId { calendar: crate::tests::HOLIDAYS, ..event(OWN, "New Year’s Day") };
    assert!(shown(&rt, &when::event_key_on(&holiday, date(2027, 1, 1))));
    turn_wheel(&mut rt, WEEKS, -12);
    assert_eq!(page(&rt), ("October 2026".to_owned(), date(2026, 9, 21)));
}

#[test]
fn an_event_scrolled_out_of_sight_is_let_go_of_with_its_details_or_as_it_is_placed() {
    let mut rt = window(host(Kind::Month));
    let standup = event(OWN, "Standup");
    click(&mut rt, &when::event_key_on(&standup, date(2026, 12, 8)));
    assert!(shown(&rt, "calendar-details"));
    let hung = element(&rt, "calendar-details").rect;
    turn_wheel(&mut rt, WEEKS, 1);
    assert_eq!(rt.state.half.browsing().picked(), Some(&standup), "its week is the first in sight");
    assert!(shown(&rt, "calendar-details") && element(&rt, "calendar-details").rect[1] < hung[1], "along with it");
    turn_wheel(&mut rt, WEEKS, 1);
    assert_eq!(rt.state.half.browsing().picked(), None);
    assert!(!shown(&rt, "calendar-details"));

    let mut rt = window(host(Kind::Month));
    let (x, y) = room_of(&rt, date(2026, 12, 15));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    turn_wheel(&mut rt, WEEKS, 2);
    assert_eq!(quick(&rt), Some(EventTime::day(date(2026, 12, 15))));
    turn_wheel(&mut rt, WEEKS, 1);
    assert_eq!(quick(&rt), None);
}

#[test]
fn an_event_picked_on_the_day_listed_beside_the_month_stays_picked_as_the_month_is_scrolled() {
    let mut rt = window(host(Kind::Month));
    let standup = event(OWN, "Standup");
    rt.update(|host, _| {
        host.half.browsing_mut().list_day(date(2026, 12, 8));
        host.half.browsing_mut().pick(Some(event(OWN, "Standup")));
    });
    settle(&mut rt);
    turn_wheel(&mut rt, WEEKS, 6);
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.picked(), browsing.aside()), (Some(&standup), &crate::Aside::Day(date(2026, 12, 8))));
}

#[test]
fn an_event_carried_while_the_month_scrolls_lands_on_the_day_under_the_pointer() {
    let mut rt = window(host(Kind::Month));
    let standup = event(OWN, "Standup");
    let at_standup = grab(&rt, &standup, date(2026, 12, 8));
    let [day, week] = day_and_week(&rt);
    let by = [day, week];
    carry(&mut rt, at_standup, by);
    // Far past the weeks built when it was pressed.
    turn_wheel(&mut rt, WEEKS, 10);
    let to = rt.state.half.browsing().page().days()[2 * 7 + 2];
    assert_eq!(to, date(2027, 2, 24));
    assert!(shown(&rt, "lifted-2027-02-22"), "its ghost under the pointer still");
    let_go(&mut rt, at_standup, by);
    let landed = EventTime::timed(at("2027-02-24T09:00:00Z"), at("2027-02-24T09:15:00Z"), Some("UTC"));
    assert_eq!(time_of(&rt, &standup), landed);
}

#[test]
fn what_is_carried_to_the_weeks_edge_scrolls_them_on_and_a_press_there_does_not() {
    let mut rt = window(host(Kind::Month));
    let first = |rt: &Runtime<Host>| rt.state.half.browsing().page().first();
    let standup = event(OWN, "Standup");
    let from = grab(&rt, &standup, date(2026, 12, 8));
    let [_, top, _, tall] = element(&rt, WEEKS).rect;
    let edge = [0.0, top + tall - 6.0 - from.1];
    rt.pointer_move(from.0, from.1 + edge[1]);
    rt.pointer_down(from.0, from.1 + edge[1]);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(first(&rt), date(2026, 11, 30));
    rt.pointer_up(from.0, from.1 + edge[1]);
    settle(&mut rt);
    rt.update(|host, _| {
        host.half.editor.close_quick();
    });
    settle(&mut rt);

    carry(&mut rt, from, edge);
    // Held still there but for a tremble.
    rt.pointer_move(from.0, from.1 + edge[1] + 1.0);
    for _ in 0..240 {
        rt.frame(1.0 / 60.0);
    }
    assert!(first(&rt) > date(2026, 12, 21), "{}", first(&rt));
    let_go(&mut rt, from, edge);
    let landed = days_of(&time_of(&rt, &standup), &jiff::tz::TimeZone::UTC).0;
    assert_eq!(landed.weekday(), jiff::civil::Weekday::Tuesday);
    assert!((first(&rt)..=rt.state.half.browsing().page().last()).contains(&landed), "{landed}");
}

#[test]
fn events_over_days_run_as_bars_and_the_rest_as_lines_on_the_day_they_start() {
    let rt = window(host(Kind::Month));
    let offsite = element(&rt, &when::event_key_on(&event(TEAM, "Offsite"), date(2026, 12, 10))).rect;
    let (thursday, friday) = (element(&rt, "day-2026-12-10").rect, element(&rt, "day-2026-12-11").rect);
    assert!(offsite[0] <= thursday[0] && offsite[0] + offsite[2] > friday[0], "across Thursday and Friday");

    let standup = element(&rt, &when::event_key_on(&event(OWN, "Standup"), date(2026, 12, 8))).rect;
    let tuesday = element(&rt, "day-2026-12-08").rect;
    assert!(standup[0] >= tuesday[0] - 8.0 && standup[0] < tuesday[0] + tuesday[2], "in Tuesday's column");
    assert!(standup[1] > tuesday[1] + tuesday[3], "under the day's number");

    assert!(shown(&rt, &when::event_key_on(&event(OWN, "Late call"), date(2026, 12, 11))));
    assert!(
        !shown(&rt, &when::event_key_on(&event(OWN, "Late call"), date(2026, 12, 12))),
        "only on the day it starts"
    );
}

#[test]
fn a_crowded_day_shows_what_fits_and_folds_the_rest_into_a_count() {
    let mut rt = window(crowded(9));
    let rows = lanes_fitting(element(&rt, "week-2026-12-14").rect[3]);
    assert!(rows >= 3, "a week of an 800-point window has room for a few events: {rows}");
    let lines =
        (0..9).filter(|n| shown(&rt, &when::event_key_on(&event(TEAM, &format!("Meeting {n}")), date(2026, 12, 17))));
    assert_eq!(lines.count(), rows - 1, "the last row says how many more there are");
    let hidden = 9 - (rows - 1);
    assert!(shows(&rt, &format!("{hidden} more")), "{:?}", texts(&rt));
    assert_eq!(element(&rt, "more-2026-12-17").label.as_deref(), Some(format!("{hidden} more on Thu 17 Dec").as_str()));
    assert!(!shown(&rt, "more-2026-12-16"));

    click(&mut rt, "more-2026-12-17");
    assert_eq!(rt.state.half.browsing().aside(), &crate::Aside::Day(date(2026, 12, 17)));
    for n in 0..9 {
        assert!(shown(&rt, &format!("aside-{}", when::event_key(&event(TEAM, &format!("Meeting {n}"))))), "{n}");
    }
}

#[test]
fn a_press_on_a_days_number_shows_the_day_alone() {
    let mut rt = window(host(Kind::Month));
    click(&mut rt, "day-2026-12-11");
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.kind(), browsing.anchor()), (Kind::Day, date(2026, 12, 11)));
    assert_eq!(rt.state.kept, [Kind::Day]);
}

#[test]
fn a_press_on_an_event_picks_it_and_one_on_the_rest_of_the_day_lets_it_go() {
    let mut rt = window(host(Kind::Month));
    let standup = event(OWN, "Standup");
    click(&mut rt, &when::event_key_on(&standup, date(2026, 12, 8)));
    assert_eq!(rt.state.half.browsing().picked(), Some(&standup));
    let week = element(&rt, "week-2026-12-21").rect;
    rt.pointer_down(week[0] + 40.0, week[1] + week[3] - 8.0);
    rt.pointer_up(week[0] + 40.0, week[1] + week[3] - 8.0);
    crate::tests::settle(&mut rt);
    assert_eq!(rt.state.half.browsing().picked(), None);
}

#[test]
fn each_week_is_numbered_by_its_first_day_while_the_person_shows_numbers() {
    let rt = window(host(Kind::Month));
    assert!(!shows(&rt, "W50"));
    let mut numbered = host(Kind::Month);
    numbered.choices.week_numbers = true;
    let rt = window(numbered);
    assert!(shows(&rt, "W50") && shows(&rt, "W49") && shows(&rt, "W53"), "{:?}", texts(&rt));
}

#[test]
fn a_week_has_room_for_a_lane_of_events_for_each_lane_under_its_numbers() {
    assert_eq!(lanes_fitting(NUMBERED - 1.0), 0);
    assert_eq!(lanes_fitting(NUMBERED + LANE - 1.0), 0);
    assert_eq!(lanes_fitting(NUMBERED + 3.0 * LANE), 3);
}

/// Where the event drawn as `id` from `day` is, in the window: the middle of its start.
fn grab(rt: &Runtime<Host>, id: &EventId, day: Date) -> (f32, f32) {
    let [x, y, _, h] = element(rt, &when::event_key_on(id, day)).rect;
    (x + 12.0, y + h / 2.0)
}

/// How far a day across the month is, and a week down it, in points.
fn day_and_week(rt: &Runtime<Host>) -> [f32; 2] {
    let week = element(rt, "week-2026-12-07").rect;
    [week[2] / 7.0, week[3]]
}

#[test]
fn an_event_dragged_across_the_month_moves_to_the_day_it_is_let_go_on_at_its_own_time() {
    let mut rt = window(host(Kind::Month));
    let standup = event(OWN, "Standup");
    let at_standup = grab(&rt, &standup, date(2026, 12, 8));
    let [day, week] = day_and_week(&rt);
    let by = [day, week];
    carry(&mut rt, at_standup, by);
    assert!(shown(&rt, "lifted-2026-12-14"), "its ghost in the next week");
    assert!(!shown(&rt, "lifted-2026-12-07"));
    let_go(&mut rt, at_standup, by);
    let wednesday_after = EventTime::timed(at("2026-12-16T09:00:00Z"), at("2026-12-16T09:15:00Z"), Some("UTC"));
    assert_eq!(time_of(&rt, &standup), wednesday_after);
}

#[test]
fn an_event_lands_on_the_day_under_the_pointer_however_short_the_way() {
    let mut rt = window(host(Kind::Month));
    let standup = event(OWN, "Standup");
    let on =
        |day: &str| EventTime::timed(at(&format!("{day}T09:00:00Z")), at(&format!("{day}T09:15:00Z")), Some("UTC"));
    // Grabbed by its left end, most of the way across its own day and it is still there.
    let at_standup = grab(&rt, &standup, date(2026, 12, 8));
    let [day, week] = day_and_week(&rt);
    let across = [0.8 * day, 0.0];
    carry(&mut rt, at_standup, across);
    let_go(&mut rt, at_standup, across);
    assert_eq!(time_of(&rt, &standup), on("2026-12-08"));
    // A little way back, over the line, and it is the day before.
    let back = [-0.2 * day, 0.0];
    carry(&mut rt, at_standup, back);
    let_go(&mut rt, at_standup, back);
    assert_eq!(time_of(&rt, &standup), on("2026-12-07"));
    // Down into the first of the next week's room, less than half a week on.
    let at_standup = grab(&rt, &standup, date(2026, 12, 7));
    let cell = element(&rt, "cell-2026-12-07").rect;
    let down = [0.0, cell[1] + cell[3] - at_standup.1 + 4.0];
    assert!(down[1] < week);
    carry(&mut rt, at_standup, down);
    let_go(&mut rt, at_standup, down);
    assert_eq!(time_of(&rt, &standup), on("2026-12-14"));
}

#[test]
fn days_dragged_back_across_the_month_keep_their_length() {
    let mut rt = window(host(Kind::Month));
    let offsite = event(TEAM, "Offsite");
    let at_offsite = grab(&rt, &offsite, date(2026, 12, 10));
    let [day, _] = day_and_week(&rt);
    let by = [-2.0 * day, 0.0];
    carry(&mut rt, at_offsite, by);
    let_go(&mut rt, at_offsite, by);
    assert_eq!(time_of(&rt, &offsite), EventTime::AllDay { start: date(2026, 12, 8), end: date(2026, 12, 10) });
}

/// Low in the empty room of `day`'s cell, in the window.
fn room_of(rt: &Runtime<Host>, day: jiff::civil::Date) -> (f32, f32) {
    let [x, y, w, h] = element(rt, &format!("cell-{day}")).rect;
    (x + w / 2.0, y + h - 4.0)
}

/// The new event open in the quick editor, and when it is.
fn quick(rt: &Runtime<Host>) -> Option<EventTime> {
    rt.state.half.editor.is_quick().then(|| rt.state.half.editor.editor().unwrap().draft().event().time.clone())
}

#[test]
fn a_press_on_a_days_empty_room_places_a_new_event_of_that_whole_day() {
    let mut rt = window(host(Kind::Month));
    let tuesday = date(2026, 12, 15);
    let (x, y) = room_of(&rt, tuesday);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    crate::tests::settle(&mut rt);
    assert_eq!(quick(&rt), Some(EventTime::day(tuesday)));
    assert!(shown(&rt, "calendar-quick"), "hanging from it");
    assert!(shown(&rt, &format!("lifted-{}", date(2026, 12, 14))), "drawn on its week");
}

#[test]
fn a_drag_across_the_days_draws_a_new_event_over_every_day_it_crosses() {
    let mut rt = window(host(Kind::Month));
    let (tuesday, thursday) = (date(2026, 12, 15), date(2026, 12, 24));
    let from = room_of(&rt, tuesday);
    let to = room_of(&rt, thursday);
    let by = [to.0 - from.0, to.1 - from.1];
    carry(&mut rt, from, by);
    assert!(shown(&rt, &format!("lifted-{}", date(2026, 12, 21))), "on the next week too, so far");
    let_go(&mut rt, from, by);
    assert_eq!(quick(&rt), Some(EventTime::AllDay { start: tuesday, end: date(2026, 12, 25) }));

    // From the end of one day just into the next: both.
    let mut rt = window(host(Kind::Month));
    let [x, y, w, h] = element(&rt, &format!("cell-{tuesday}")).rect;
    let (from, by) = ((x + w - 5.0, y + h - 4.0), [10.0, 0.0]);
    carry(&mut rt, from, by);
    let_go(&mut rt, from, by);
    assert_eq!(quick(&rt), Some(EventTime::AllDay { start: tuesday, end: date(2026, 12, 17) }));
}

#[test]
fn a_day_too_narrow_for_a_start_and_a_title_keeps_to_the_title() {
    let standup = when::event_key_on(&event(OWN, "Standup"), date(2026, 12, 8));
    let words = |rt: &Runtime<Host>| {
        let [x, y, w, h] = element(rt, &standup).rect;
        let inside = |[left, top, _, tall]: [f32; 4]| left >= x && left < x + w && top >= y && top + tall <= y + h;
        let elements = rt.elements().into_iter().filter(|element| inside(element.rect));
        elements.filter_map(|element| element.text).collect::<Vec<_>>()
    };
    let mut rt = window(host(Kind::Month));
    assert_eq!(words(&rt), ["09:00", "Standup"]);
    rt.set_viewport((720.0, 600.0), 1.0);
    settle(&mut rt);
    settle(&mut rt);
    assert_eq!(words(&rt), ["Standup"]);
}
